//! La table de correction automatique de la personne, dans ses données (`%APPDATA%\Cahier`) :
//! les entrées importées de son Word, les abréviations d'élève intégrées, et ses choix.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use cahier_core::AutoCorrect;
use serde::{Deserialize, Serialize};

const WORD_FILE: &str = "correction-word.json";
const OWN_FILE: &str = "correction.json";

/// Abréviations d'élève sans ambiguïté : ni mot, ni symbole ou sigle courant en cours.
pub const STUDENT: &[(&str, &str)] = &[
    ("ajd", "aujourd’hui"),
    ("auj", "aujourd’hui"),
    ("bcp", "beaucoup"),
    ("càd", "c’est-à-dire"),
    ("cmt", "comment"),
    ("dc", "donc"),
    ("ds", "dans"),
    ("dvpt", "développement"),
    ("gde", "grande"),
    ("jms", "jamais"),
    ("lgtps", "longtemps"),
    ("mtn", "maintenant"),
    ("mvt", "mouvement"),
    ("nbx", "nombreux"),
    ("pcq", "parce que"),
    ("pdnt", "pendant"),
    ("pk", "pourquoi"),
    ("pq", "pourquoi"),
    ("pr", "pour"),
    ("ptet", "peut-être"),
    ("qd", "quand"),
    ("qq", "quelques"),
    ("qqch", "quelque chose"),
    ("qqn", "quelqu’un"),
    ("qqun", "quelqu’un"),
    ("qqfois", "quelquefois"),
    ("tjr", "toujours"),
    ("tjrs", "toujours"),
    ("tjs", "toujours"),
    ("tlm", "tout le monde"),
    ("tps", "temps"),
    ("vmt", "vraiment"),
];

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Imported {
    entries: Vec<(String, String)>,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Own {
    /// Correction en cours de frappe.
    on: bool,
    /// Majuscule en début de phrase.
    capitals: bool,
    added: BTreeMap<String, String>,
    disabled: BTreeSet<String>,
}

impl Default for Own {
    fn default() -> Own {
        Own {
            on: true,
            capitals: true,
            added: BTreeMap::new(),
            disabled: BTreeSet::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Mine,
    Student,
    Word,
}

pub struct Row<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub source: Source,
    pub enabled: bool,
}

pub struct Table {
    dir: PathBuf,
    word: Vec<(String, String)>,
    own: Own,
    built: Arc<AutoCorrect>,
    importing: Option<Receiver<Result<usize, String>>>,
}

fn read<T: Default + serde::de::DeserializeOwned>(path: PathBuf) -> T {
    fs::read(path)
        .ok()
        .and_then(|d| serde_json::from_slice(&d).ok())
        .unwrap_or_default()
}

impl Table {
    pub fn load(dir: PathBuf) -> Table {
        let word: Imported = read(dir.join(WORD_FILE));
        let own = read(dir.join(OWN_FILE));
        let mut table = Table {
            dir,
            word: word.entries,
            own,
            built: Arc::default(),
            importing: None,
        };
        table.build();
        table
    }

    pub fn compiled(&self) -> Arc<AutoCorrect> {
        self.built.clone()
    }

    pub fn on(&self) -> bool {
        self.own.on
    }

    pub fn capitals(&self) -> bool {
        self.own.capitals
    }

    pub fn set_capitals(&mut self, on: bool) -> Result<(), String> {
        self.own.capitals = on;
        self.changed()
    }

    pub fn imported(&self) -> usize {
        self.word.len()
    }

    /// Toutes les entrées, les siennes l'emportant sur celles d'élève puis de Word.
    fn all(&self) -> BTreeMap<&str, (&str, Source)> {
        let mut all = BTreeMap::new();
        for (from, to) in &self.word {
            all.insert(from.as_str(), (to.as_str(), Source::Word));
        }
        for (from, to) in STUDENT {
            all.insert(*from, (*to, Source::Student));
        }
        for (from, to) in &self.own.added {
            all.insert(from.as_str(), (to.as_str(), Source::Mine));
        }
        all
    }

    /// Les entrées qui commencent par `filter` : les siennes, puis élève, puis Word.
    pub fn rows(&self, filter: &str) -> Vec<Row<'_>> {
        let filter = filter.to_lowercase();
        let mut rows: Vec<Row> = self
            .all()
            .into_iter()
            .filter(|(from, _)| from.to_lowercase().starts_with(&filter))
            .map(|(from, (to, source))| Row {
                from,
                to,
                source,
                enabled: !self.own.disabled.contains(from),
            })
            .collect();
        rows.sort_by_key(|r| match r.source {
            Source::Mine => 0,
            Source::Student => 1,
            Source::Word => 2,
        });
        rows
    }

    fn build(&mut self) {
        let mut built = AutoCorrect::default();
        if self.own.on {
            for (from, (to, source)) in self.all() {
                if !self.own.disabled.contains(from) {
                    built.add(from, to, source == Source::Student);
                }
            }
        }
        built.capitals = self.own.capitals;
        self.built = Arc::new(built);
    }

    fn changed(&mut self) -> Result<(), String> {
        self.build();
        fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let json = serde_json::to_vec_pretty(&self.own).map_err(|e| e.to_string())?;
        fs::write(self.dir.join(OWN_FILE), json).map_err(|e| e.to_string())
    }

    pub fn set_on(&mut self, on: bool) -> Result<(), String> {
        self.own.on = on;
        self.changed()
    }

    pub fn add(&mut self, from: &str, to: &str) -> Result<(), String> {
        let (from, to) = (from.trim(), to.trim());
        if from.is_empty() || to.is_empty() || from == to {
            return Err("Remplir « Remplacer » et « Par »".into());
        }
        self.own.disabled.remove(from);
        self.own.added.insert(from.into(), to.into());
        self.changed()
    }

    pub fn toggle(&mut self, from: &str) -> Result<(), String> {
        if !self.own.disabled.remove(from) {
            self.own.disabled.insert(from.into());
        }
        self.changed()
    }

    /// Une entrée à soi disparaît ; celle de Word ou d'élève est désactivée.
    pub fn delete(&mut self, from: &str) -> Result<(), String> {
        if self.own.added.remove(from).is_none() {
            self.own.disabled.insert(from.into());
        } else {
            self.own.disabled.remove(from);
        }
        self.changed()
    }

    pub fn importing(&self) -> bool {
        self.importing.is_some()
    }

    /// Relit les entrées du Word installé (instance invisible), sur un autre fil.
    pub fn import(&mut self) {
        if self.importing.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let dir = self.dir.clone();
        std::thread::spawn(move || {
            let _ = tx.send(import_from_word(&dir));
        });
        self.importing = Some(rx);
    }

    /// Le résultat de l'importation, quand elle est finie.
    pub fn poll(&mut self) -> Option<Result<usize, String>> {
        let done = match self.importing.as_ref()?.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return None,
            Err(_) => Err("importation interrompue".into()),
        };
        self.importing = None;
        if done.is_ok() {
            let word: Imported = read(self.dir.join(WORD_FILE));
            self.word = word.entries;
            self.build();
        }
        Some(done)
    }
}

#[cfg(windows)]
fn import_from_word(dir: &std::path::Path) -> Result<usize, String> {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let script = dir.join("importer-word.ps1");
    fs::write(&script, include_str!("../../assets/importer-word.ps1"))
        .map_err(|e| e.to_string())?;
    let out = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script)
        .env("CAHIER_SORTIE", dir.join(WORD_FILE))
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&script);
    if !out.status.success() {
        return Err("Word n’a pas répondu".into());
    }
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .map_err(|_| "réponse de Word illisible".into())
}

#[cfg(not(windows))]
fn import_from_word(_: &std::path::Path) -> Result<usize, String> {
    Err("Word n’est disponible que sous Windows".into())
}
