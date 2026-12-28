//! Vérificateur externe : un programme à part qui apporte orthographe et grammaire. Cahier s'en
//! sert s'il en trouve un (`cahier-verif` à côté de lui, ou le chemin de `CAHIER_VERIF`), et
//! revient au correcteur du système s'il est absent, plante ou ne répond pas.
//!
//! Protocole : un objet JSON par ligne, sur l'entrée et la sortie standard. Le programme s'arrête
//! quand son entrée se ferme. Chaque réponse reprend l'`id` de sa demande.
//!
//! ```text
//! → {"id":1,"op":"languages"}
//! ← {"id":1,"languages":["fr-FR","en-US"]}
//! → {"id":2,"op":"check","lang":"fr-FR","text":"Un paragraphe."}
//! ← {"id":2,"issues":[{"start":0,"len":2,"kind":"spelling"|"grammar","repeated":false,
//!                      "suggestions":["…"],"explanation":"…"}]}
//! → {"id":3,"op":"suggest","lang":"fr-FR","text":"mot"}
//! ← {"id":3,"suggestions":["…"]}
//! ← {"id":3,"error":"…"}          (demande impossible : le correcteur du système prend le relais)
//! ```
//!
//! `start` et `len` comptent en caractères Unicode du texte envoyé. Un objet du paragraphe
//! (équation, image) y figure comme U+FFFC.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};

use super::speller::{Factory, Issue, Speller, resolve};

pub const PROGRAM: &str = if cfg!(windows) {
    "cahier-verif.exe"
} else {
    "cahier-verif"
};
pub const VARIABLE: &str = "CAHIER_VERIF";
/// Au-delà, le programme est tenu pour bloqué.
const TIMEOUT: Duration = Duration::from_secs(8);
/// Échecs de suite après lesquels on ne le relance plus.
const FAILURES: u32 = 3;

/// Le programme à employer, s'il y en a un.
pub fn locate() -> Option<PathBuf> {
    let path = match std::env::var_os(VARIABLE) {
        Some(p) => PathBuf::from(p),
        None => std::env::current_exe().ok()?.parent()?.join(PROGRAM),
    };
    path.is_file().then_some(path)
}

#[derive(Deserialize)]
struct Found {
    start: usize,
    len: usize,
    kind: String,
    #[serde(default)]
    repeated: bool,
    #[serde(default)]
    suggestions: Vec<String>,
    #[serde(default)]
    explanation: String,
}

struct Process {
    child: Child,
    lines: Sender<String>,
    replies: Receiver<String>,
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn(command: &[OsString]) -> Option<Process> {
    let (program, args) = command.split_first()?;
    let mut start = Command::new(program);
    start
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        start.creation_flags(NO_WINDOW);
    }
    let mut child = start.spawn().ok()?;
    let (mut input, output) = (child.stdin.take()?, child.stdout.take()?);
    // Un fil par sens : un programme bloqué ne retient ni l'écriture ni la lecture.
    let (lines, to_write) = channel::<String>();
    std::thread::spawn(move || {
        for line in to_write {
            if writeln!(input, "{line}")
                .and_then(|()| input.flush())
                .is_err()
            {
                return;
            }
        }
    });
    let (read, replies) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines() {
            let Ok(line) = line else { return };
            if read.send(line).is_err() {
                return;
            }
        }
    });
    Some(Process {
        child,
        lines,
        replies,
    })
}

struct External {
    command: Vec<OsString>,
    timeout: Duration,
    process: Option<Process>,
    failures: u32,
    id: u64,
    languages: Vec<String>,
    /// Le correcteur du système.
    fallback: Option<Box<dyn Speller>>,
}

impl External {
    /// Une demande et sa réponse ; `None` : à confier au correcteur du système.
    fn ask(&mut self, mut request: Value) -> Option<Value> {
        if self.failures >= FAILURES {
            return None;
        }
        if self.process.is_none() {
            self.process = spawn(&self.command);
        }
        self.id += 1;
        request["id"] = self.id.into();
        let reply = self.process.as_ref().and_then(|p| {
            p.lines.send(request.to_string()).ok()?;
            let end = Instant::now() + self.timeout;
            loop {
                let line = p
                    .replies
                    .recv_timeout(end.saturating_duration_since(Instant::now()))
                    .ok()?;
                // Tout ce qui n'est pas la réponse attendue est ignoré.
                if let Ok(v) = serde_json::from_str::<Value>(&line)
                    && v["id"] == self.id
                {
                    return Some(v);
                }
            }
        });
        match reply {
            Some(v) => {
                self.failures = 0;
                v.get("error").is_none().then_some(v)
            }
            None => {
                self.process = None;
                self.failures += 1;
                None
            }
        }
    }

    /// La langue telle que le programme la nomme, s'il la connaît.
    fn knows(&self, lang: &str) -> Option<String> {
        resolve(&self.languages, lang).map(str::to_string)
    }
}

impl Speller for External {
    fn languages(&mut self) -> Vec<String> {
        let mut all = self.languages.clone();
        for l in self.fallback.as_mut().map_or(Vec::new(), |f| f.languages()) {
            if !all.iter().any(|x| x.eq_ignore_ascii_case(&l)) {
                all.push(l);
            }
        }
        all
    }

    fn check(&mut self, lang: &str, text: &str) -> Vec<Issue> {
        let reply = self
            .knows(lang)
            .and_then(|l| self.ask(json!({"op": "check", "lang": l, "text": text})));
        let found = reply.and_then(|mut r| Vec::<Found>::deserialize(r["issues"].take()).ok());
        if let Some(found) = found {
            let n = text.chars().count();
            return found
                .into_iter()
                .filter(|f| f.len > 0 && f.start.saturating_add(f.len) <= n)
                .map(|f| Issue {
                    start: f.start,
                    len: f.len,
                    repeated: f.repeated,
                    grammar: f.kind == "grammar",
                    replacement: None,
                    suggestions: f.suggestions,
                    explanation: f.explanation,
                })
                .collect();
        }
        match &mut self.fallback {
            Some(f) => f.check(lang, text),
            None => Vec::new(),
        }
    }

    fn suggest(&mut self, lang: &str, word: &str) -> Vec<String> {
        let reply = self
            .knows(lang)
            .and_then(|l| self.ask(json!({"op": "suggest", "lang": l, "text": word})));
        let list = reply.and_then(|mut r| Vec::<String>::deserialize(r["suggestions"].take()).ok());
        match (list, &mut self.fallback) {
            (Some(list), _) => list,
            (None, Some(f)) => f.suggest(lang, word),
            (None, None) => Vec::new(),
        }
    }
}

/// Le programme `command` (avec ses arguments), doublé de `fallback`. Sans programme, ou s'il ne
/// démarre pas, `fallback` seul.
pub fn factory_with(command: Vec<OsString>, timeout: Duration, fallback: Factory) -> Factory {
    Box::new(move || {
        let fallback = fallback();
        if command.is_empty() {
            return fallback;
        }
        let mut external = External {
            command,
            timeout,
            process: None,
            failures: 0,
            id: 0,
            languages: Vec::new(),
            fallback: None,
        };
        let languages = external
            .ask(json!({"op": "languages"}))
            .and_then(|mut r| Vec::<String>::deserialize(r["languages"].take()).ok());
        match languages {
            Some(l) if !l.is_empty() => {
                external.languages = l;
                external.fallback = fallback;
                Some(Box::new(external))
            }
            _ => fallback,
        }
    })
}

pub fn factory(fallback: Factory) -> Factory {
    let command = locate()
        .map(|p| vec![p.into_os_string()])
        .unwrap_or_default();
    factory_with(command, TIMEOUT, fallback)
}
