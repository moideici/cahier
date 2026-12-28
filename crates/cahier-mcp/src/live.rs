//! Le canal local entre le serveur et une application ouverte : un tube nommé (Windows) ou une
//! socket Unix (Linux) par processus, une requête JSON par connexion. Ni port ni réseau.
//!
//! L'application appelle [`serve`], reçoit des [`Job`] sur son fil d'événements et les confie à
//! [`Session::handle`] : un lot s'applique donc toujours entre deux frappes.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cahier_core::{Editor, format};
use serde_json::{Value, json};

use crate::{Error, Result, ops};

/// Journal, verrous et annuaire des applications ouvertes.
pub fn data_dir() -> PathBuf {
    std::env::var_os("CAHIER_DATA_DIR")
        .map(PathBuf::from)
        .or_else(user_data_dir)
        .unwrap_or_else(|| std::env::temp_dir().join("Cahier"))
}

#[cfg(windows)]
fn user_data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Cahier"))
}

/// `$XDG_DATA_HOME/cahier`, sinon `~/.local/share/cahier`.
#[cfg(not(windows))]
fn user_data_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|d| d.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .map(|d| d.join("cahier"))
}

fn apps_dir() -> PathBuf {
    data_dir().join("apps")
}

#[cfg(windows)]
fn pipe_name(pid: u32) -> String {
    format!(r"\\.\pipe\cahier-mcp-{pid}")
}

#[cfg(not(windows))]
fn pipe_name(pid: u32) -> String {
    apps_dir()
        .join(format!("{pid}.sock"))
        .to_string_lossy()
        .into_owned()
}

/// Une requête en attente sur le fil de l'application.
pub struct Job {
    request: Value,
    reply: Sender<Value>,
    /// Le serveur n'attend plus : ne rien faire.
    cancelled: Arc<Mutex<bool>>,
}

impl Job {
    pub fn run(self, f: impl FnOnce(&Value) -> Value) {
        let cancelled = self.cancelled.lock().unwrap_or_else(|e| e.into_inner());
        if !*cancelled {
            let _ = self.reply.send(f(&self.request));
        }
    }
}

/// Écoute le tube de ce processus. `deliver` poste le travail sur le fil de l'application.
pub fn serve(deliver: impl Fn(Job) + Send + 'static) -> std::io::Result<()> {
    let pid = std::process::id();
    fs::create_dir_all(apps_dir())?;
    // Verrouillé tant que le processus vit : un marqueur libre est un reste à effacer.
    let marker = File::create(apps_dir().join(pid.to_string()))?;
    marker.try_lock().map_err(std::io::Error::other)?;
    let mut listener = pipe::Listener::new(&pipe_name(pid))?;
    std::thread::Builder::new()
        .name("mcp".into())
        .spawn(move || {
            let _marker = marker;
            while let Ok(client) = listener.accept() {
                if let Some(client) = client {
                    let _ = answer(client, &deliver);
                }
            }
        })?;
    Ok(())
}

fn answer(mut client: pipe::Stream, deliver: &impl Fn(Job)) -> std::io::Result<()> {
    let mut line = String::new();
    BufReader::new(&mut client).read_line(&mut line)?;
    let request: Value = serde_json::from_str(&line)?;
    let (reply, wait) = mpsc::channel();
    let cancelled = Arc::new(Mutex::new(false));
    deliver(Job {
        request,
        reply,
        cancelled: cancelled.clone(),
    });
    let response = wait.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| {
        // Si l'application est en train d'appliquer, on attend qu'elle ait fini.
        *cancelled.lock().unwrap_or_else(|e| e.into_inner()) = true;
        wait.try_recv().unwrap_or_else(|_| {
            json!({"error": {"code": "busy", "message": "Cahier ne répond pas (boîte de dialogue ouverte ?)"}})
        })
    });
    client.write_all(format!("{response}\n").as_bytes())?;
    pipe::finish(client)
}

/// Les tubes des applications en cours d'exécution.
pub fn apps() -> Vec<String> {
    let mut out = Vec::new();
    for entry in fs::read_dir(apps_dir()).into_iter().flatten().flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let alive = File::options()
            .write(true)
            .open(entry.path())
            .is_ok_and(|f| f.try_lock().is_err());
        if alive {
            out.push(pipe_name(pid));
        } else {
            let _ = fs::remove_file(entry.path());
            #[cfg(not(windows))]
            let _ = fs::remove_file(pipe_name(pid));
        }
    }
    out
}

/// Envoie une requête à une application et attend sa réponse.
pub fn request(pipe: &str, request: &Value) -> Result<Value> {
    let fail = |e: std::io::Error| Error::new("busy", format!("Cahier injoignable : {e}"));
    let name = pipe.to_string();
    let line = format!("{request}\n");
    let (send, wait) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send((|| {
            let mut stream = pipe::open(&name)?;
            stream.write_all(line.as_bytes())?;
            let mut answer = String::new();
            BufReader::new(stream).read_line(&mut answer)?;
            Ok::<_, std::io::Error>(answer)
        })());
    });
    let answer = wait
        .recv_timeout(Duration::from_secs(20))
        .map_err(|_| Error::new("busy", "Cahier ne répond pas"))?
        .map_err(fail)?;
    let value: Value = serde_json::from_str(&answer).map_err(|e| fail(std::io::Error::other(e)))?;
    match value.get("error") {
        Some(e) => Err(Error(e.clone())),
        None => Ok(value),
    }
}

struct Batch {
    id: String,
    label: String,
    at: String,
    results: Vec<Value>,
    /// Révision de l'éditeur juste après le lot : condition pour l'annuler.
    revision: u64,
    undone: bool,
}

/// Côté application : les lots reçus depuis son lancement.
#[derive(Default)]
pub struct Session {
    batches: Vec<Batch>,
}

impl Session {
    /// `protected` : blocs où la personne est en train d'écrire.
    pub fn handle(
        &mut self,
        editor: &mut Editor,
        path: Option<&Path>,
        protected: &[String],
        request: &Value,
    ) -> Value {
        self.run(editor, path, protected, request)
            .unwrap_or_else(|e| json!({"error": e.0}))
    }

    fn run(
        &mut self,
        editor: &mut Editor,
        path: Option<&Path>,
        protected: &[String],
        request: &Value,
    ) -> Result<Value> {
        let cmd = request["cmd"].as_str().unwrap_or("");
        let info = |editor: &Editor| {
            json!({
                "doc": editor.doc.manifest.id,
                "title": editor.doc.manifest.title,
                "modified": editor.doc.manifest.modified,
                "path": path,
                "revision": editor.revision(),
                "selection": editor.selection(),
            })
        };
        if cmd == "info" {
            return Ok(info(editor));
        }
        // La personne a pu changer de document entre-temps.
        if request["doc"].as_str() != Some(editor.doc.manifest.id.as_str()) {
            return Err(Error::new("conflict", "ce document n’est plus à l’écran"));
        }
        match cmd {
            "get" => {
                let bytes = format::write(&editor.doc)
                    .map_err(|e| Error::new("invalid_op", e.to_string()))?;
                let mut v = info(editor);
                v["dpr"] = cahier_core::base64::encode(&bytes).into();
                Ok(v)
            }
            "apply" => {
                let id = request["batch_id"].as_str().unwrap_or("");
                if let Some(b) = self.batches.iter().find(|b| b.id == id && !b.undone) {
                    return Ok(
                        json!({"applied": false, "replayed": true, "batch_id": id, "results": b.results}),
                    );
                }
                let list = request["ops"].as_array().cloned().unwrap_or_default();
                let latex = request["syntax"] == "latex";
                let results = ops::apply(editor, &list, latex, protected)?;
                self.batches.push(Batch {
                    id: id.into(),
                    label: request["label"].as_str().unwrap_or("").into(),
                    at: format::now_iso(),
                    results: results.clone(),
                    revision: editor.revision(),
                    undone: false,
                });
                Ok(json!({"applied": true, "batch_id": id, "results": results, "live": true}))
            }
            "history" => {
                let action = request["action"].as_str().unwrap_or("list");
                if action == "list" {
                    let entries: Vec<Value> = self
                        .batches
                        .iter()
                        .map(|b| {
                            json!({"batch_id": b.id, "label": b.label, "at": b.at, "undone": b.undone,
                                "undoable": !b.undone && b.revision == editor.revision()})
                        })
                        .collect();
                    return Ok(json!({"entries": entries, "live": true}));
                }
                if action != "undo" {
                    return Err(
                        "document ouvert : seuls list et undo ; sinon Ctrl+Y dans Cahier".into(),
                    );
                }
                let wanted = request["batch_id"].as_str();
                let batch = self
                    .batches
                    .iter_mut()
                    .rev()
                    .find(|b| !b.undone && wanted.is_none_or(|w| w == b.id))
                    .ok_or_else(|| Error::new("not_found", "aucun lot à annuler"))?;
                if batch.revision != editor.revision() {
                    return Err(Error::new(
                        "conflict",
                        "le document a changé depuis ce lot : Ctrl+Z dans Cahier",
                    ));
                }
                editor.undo();
                batch.undone = true;
                let id = batch.id.clone();
                // Le lot précédent redevient annulable.
                if let Some(previous) = self.batches.iter_mut().rev().find(|b| !b.undone) {
                    previous.revision = editor.revision();
                }
                Ok(json!({"undone": id}))
            }
            c => Err(format!("requête inconnue : {c}").into()),
        }
    }
}

#[cfg(windows)]
mod pipe {
    use std::ffi::c_void;
    use std::fs::File;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, RawHandle};
    use std::time::Duration;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateNamedPipeW(
            name: *const u16,
            open_mode: u32,
            pipe_mode: u32,
            max_instances: u32,
            out_buffer: u32,
            in_buffer: u32,
            timeout: u32,
            security: *const c_void,
        ) -> RawHandle;
        fn ConnectNamedPipe(pipe: RawHandle, overlapped: *mut c_void) -> i32;
    }

    const DUPLEX: u32 = 3;
    const FIRST_INSTANCE: u32 = 0x0008_0000;
    /// Aucun client venu du réseau.
    const REJECT_REMOTE: u32 = 8;
    const ALREADY_CONNECTED: i32 = 535;
    const BUSY: i32 = 231;

    /// La sécurité par défaut ne laisse écrire que ce compte, les administrateurs et le système.
    fn create(name: &str, first: bool) -> io::Result<File> {
        let wide: Vec<u16> = std::ffi::OsStr::new(name)
            .encode_wide()
            .chain([0])
            .collect();
        let mode = DUPLEX | if first { FIRST_INSTANCE } else { 0 };
        // SAFETY: `wide` est terminé par zéro et vit pendant l'appel ; pas de sécurité donnée.
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                mode,
                REJECT_REMOTE,
                255,
                65_536,
                65_536,
                0,
                std::ptr::null(),
            )
        };
        if handle as isize == -1 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: poignée valide, rendue à un seul propriétaire.
        Ok(unsafe { File::from_raw_handle(handle) })
    }

    fn connect(pipe: &File) -> io::Result<()> {
        // SAFETY: poignée de tube ouverte, sans opération recouverte.
        if unsafe { ConnectNamedPipe(pipe.as_raw_handle(), std::ptr::null_mut()) } != 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        match e.raw_os_error() {
            Some(ALREADY_CONNECTED) => Ok(()),
            _ => Err(e),
        }
    }

    pub type Stream = File;

    pub struct Listener {
        name: String,
        next: File,
    }

    impl Listener {
        pub fn new(name: &str) -> io::Result<Listener> {
            Ok(Listener {
                name: name.to_string(),
                next: create(name, true)?,
            })
        }

        /// `Ok(None)` : connexion manquée, on continue d'écouter.
        pub fn accept(&mut self) -> io::Result<Option<File>> {
            let connected = connect(&self.next);
            // L'instance suivante avant de répondre : aucun client ne trouve porte close.
            let fresh = create(&self.name, false)?;
            let client = std::mem::replace(&mut self.next, fresh);
            Ok(connected.is_ok().then_some(client))
        }
    }

    /// Ne ferme qu'une fois la réponse lue.
    pub fn finish(client: File) -> io::Result<()> {
        client.sync_all()
    }

    pub fn open(name: &str) -> io::Result<File> {
        let mut tries = 0;
        loop {
            // SECURITY_IDENTIFICATION : le serveur ne peut pas agir à notre place.
            match File::options()
                .read(true)
                .write(true)
                .security_qos_flags(0x0001_0000)
                .open(name)
            {
                Err(e) if e.raw_os_error() == Some(BUSY) && tries < 50 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(100));
                }
                other => return other,
            }
        }
    }
}

#[cfg(not(windows))]
mod pipe {
    use std::fs;
    use std::io;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::Path;
    use std::time::Duration;

    pub type Stream = UnixStream;

    pub struct Listener(UnixListener);

    impl Listener {
        pub fn new(name: &str) -> io::Result<Listener> {
            let path = Path::new(name);
            // Seul ce compte entre dans le dossier, donc seul lui atteint la socket.
            if let Some(dir) = path.parent() {
                fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
            }
            // Un reste d'un ancien processus du même numéro.
            let _ = fs::remove_file(path);
            Ok(Listener(UnixListener::bind(path)?))
        }

        /// `Ok(None)` : connexion manquée, on continue d'écouter.
        pub fn accept(&mut self) -> io::Result<Option<UnixStream>> {
            match self.0.accept() {
                Ok((client, _)) => {
                    // Un client muet ne bloque pas les suivants.
                    client.set_read_timeout(Some(Duration::from_secs(5)))?;
                    Ok(Some(client))
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(100));
                    Ok(None)
                }
            }
        }
    }

    pub fn finish(_: UnixStream) -> io::Result<()> {
        Ok(())
    }

    pub fn open(name: &str) -> io::Result<UnixStream> {
        UnixStream::connect(name)
    }
}
