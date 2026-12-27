//! Fichiers : dossiers autorisés, recherche des documents, verrou, journal, application ouverte.

use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

use cahier_core::model::Document;
use cahier_core::{Editor, format, id, template};
use cahier_mcp::{Error, Result, live, ops};
use serde_json::{Value, json};

const MAX_FILES: usize = 3000;
const MAX_DEPTH: usize = 6;
const KEPT_BATCHES: usize = 50;

pub struct Backend {
    /// Dossiers autorisés, sous leur forme canonique.
    pub folders: Vec<PathBuf>,
    /// `doc` et titre déjà lus, par chemin.
    seen: HashMap<PathBuf, (SystemTime, String, String)>,
}

/// Un document désigné : sur le disque, dans une application ouverte, ou les deux.
pub struct Target {
    pub path: Option<PathBuf>,
    pub doc: String,
    /// Tube de l'application qui l'a à l'écran.
    pub app: Option<String>,
}

pub struct Loaded {
    pub doc: Document,
    pub selection: Option<Value>,
}

fn io(e: impl std::fmt::Display) -> Error {
    Error::new("invalid_op", format!("fichier : {e}"))
}

fn forbidden(path: &Path) -> Error {
    Error::new(
        "forbidden",
        format!("hors des dossiers autorisés : {}", path.display()),
    )
}

/// Un nom de fichier sûr tiré d'un titre.
pub fn file_name(title: &str) -> String {
    let s: String = title
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '-'
            } else {
                c
            }
        })
        .take(80)
        .collect();
    match s.trim().trim_end_matches('.') {
        "" => "Sans titre".into(),
        s => s.into(),
    }
}

/// Forme canonique (liens et jonctions résolus), sans le préfixe `\\?\` de Windows : le chemin
/// rendu à l'assistant doit pouvoir être redonné. Un partage réseau le garde, et reste refusé.
fn canonical(path: impl AsRef<Path>) -> std::io::Result<PathBuf> {
    let full = fs::canonicalize(path)?;
    let text = full.to_string_lossy();
    Ok(match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => full,
    })
}

pub fn templates_dir() -> PathBuf {
    live::data_dir().join("templates")
}

impl Backend {
    pub fn new(folders: Vec<PathBuf>) -> Backend {
        let folders = folders.iter().filter_map(|f| canonical(f).ok()).collect();
        Backend {
            folders,
            seen: HashMap::new(),
        }
    }

    /// Chemin canonique, refusé hors des dossiers autorisés. Le fichier peut ne pas exister :
    /// son dossier, lui, doit exister.
    pub fn allow(&self, path: &str, extensions: &[&str]) -> Result<PathBuf> {
        let raw = Path::new(path);
        if path.starts_with(r"\\") || path.starts_with("//") {
            return Err(Error::new("forbidden", "chemin réseau refusé"));
        }
        // Un nom relatif est pris dans le premier dossier autorisé.
        let full = if raw.is_absolute() {
            raw.to_path_buf()
        } else {
            self.folders
                .first()
                .ok_or_else(|| forbidden(raw))?
                .join(raw)
        };
        if full.components().any(|c| c == Component::ParentDir) {
            return Err(Error::new("forbidden", "« .. » refusé"));
        }
        let name = full.file_name().ok_or_else(|| forbidden(raw))?;
        // `:` désignerait un flux caché du fichier.
        if name.to_string_lossy().contains(':') {
            return Err(forbidden(raw));
        }
        let canonical = match canonical(&full) {
            Ok(p) => p,
            Err(_) => canonical(full.parent().ok_or_else(|| forbidden(raw))?)
                .map_err(|_| Error::new("not_found", format!("dossier absent : {path}")))?
                .join(name),
        };
        if !self.folders.iter().any(|f| canonical.starts_with(f)) {
            return Err(forbidden(raw));
        }
        let ext = canonical
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !extensions.contains(&ext.as_str()) {
            return Err(Error::new(
                "forbidden",
                format!("extension attendue : {}", extensions.join(", ")),
            ));
        }
        Ok(canonical)
    }

    fn files(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut stack: Vec<(PathBuf, usize)> =
            self.folders.iter().map(|f| (f.clone(), 0)).collect();
        while let Some((dir, depth)) = stack.pop() {
            for e in fs::read_dir(dir).into_iter().flatten().flatten() {
                let Ok(kind) = e.file_type() else { continue };
                let path = e.path();
                // Les jonctions et liens ne sont pas suivis.
                if kind.is_dir() && depth < MAX_DEPTH {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if !name.starts_with('.') && name != "target" && name != "node_modules" {
                        stack.push((path, depth + 1));
                    }
                } else if kind.is_file()
                    && path
                        .extension()
                        .is_some_and(|x| x.eq_ignore_ascii_case("dpr"))
                {
                    out.push(path);
                    if out.len() >= MAX_FILES {
                        return out;
                    }
                }
            }
        }
        out.sort();
        out
    }

    /// Tous les `.dpr` des dossiers autorisés : `(chemin, doc, titre, modifié)`.
    pub fn index(&mut self) -> Vec<(PathBuf, String, String, SystemTime)> {
        let mut out = Vec::new();
        for path in self.files() {
            let Ok(modified) = fs::metadata(&path).and_then(|m| m.modified()) else {
                continue;
            };
            if self.seen.get(&path).is_none_or(|s| s.0 != modified) {
                // Les autres `.dpr` (projets Delphi) n'ont pas la signature.
                let Ok(doc) = format::open(&path) else {
                    continue;
                };
                let entry = (modified, doc.manifest.id, doc.manifest.title);
                self.seen.insert(path.clone(), entry);
            }
            let (_, doc, title) = &self.seen[&path];
            out.push((path, doc.clone(), title.clone(), modified));
        }
        out
    }

    /// Ce que les applications ouvertes ont à l'écran, et que ce serveur a le droit de voir.
    pub fn open_in_apps(&self) -> Vec<(String, Value)> {
        live::apps()
            .into_iter()
            .filter_map(|pipe| {
                let info = live::request(&pipe, &json!({"cmd": "info"})).ok()?;
                if let Some(p) = info["path"].as_str() {
                    self.allow(p, &["dpr"]).ok()?;
                }
                Some((pipe, info))
            })
            .collect()
    }

    /// `doc` : un identifiant `d_…` ou un chemin.
    pub fn resolve(&mut self, wanted: &str) -> Result<Target> {
        let apps = self.open_in_apps();
        let canonical = |v: &Value| v["path"].as_str().and_then(|p| canonical(p).ok());
        if wanted.starts_with("d_") && !wanted.contains(['/', '\\', '.']) {
            if let Some((pipe, info)) = apps.iter().find(|(_, i)| i["doc"] == wanted) {
                return Ok(Target {
                    path: canonical(info),
                    doc: wanted.into(),
                    app: Some(pipe.clone()),
                });
            }
            let found: Vec<PathBuf> = self
                .index()
                .into_iter()
                .filter(|(_, d, ..)| d == wanted)
                .map(|(p, ..)| p)
                .collect();
            return match found.as_slice() {
                [one] => Ok(Target {
                    path: Some(one.clone()),
                    doc: wanted.into(),
                    app: None,
                }),
                [] => Err(Error::new(
                    "not_found",
                    format!("document inconnu : {wanted}"),
                )),
                many => Err(Error::new(
                    "conflict",
                    "plusieurs fichiers portent cet identifiant : donner le chemin",
                )
                .with("paths", json!(many))),
            };
        }
        let path = self.allow(wanted, &["dpr"])?;
        let app = apps
            .iter()
            .find(|(_, i)| canonical(i).as_ref() == Some(&path));
        let doc = match app {
            Some((_, info)) => info["doc"].as_str().unwrap_or("").to_string(),
            None => open(&path)?.manifest.id,
        };
        Ok(Target {
            path: Some(path),
            doc,
            app: app.map(|a| a.0.clone()),
        })
    }

    /// Le document tel qu'il est maintenant : celui de l'écran s'il est ouvert.
    pub fn load(&self, t: &Target) -> Result<Loaded> {
        if let Some(pipe) = &t.app {
            let v = live::request(pipe, &json!({"cmd": "get", "doc": t.doc}))?;
            let bytes = v["dpr"]
                .as_str()
                .and_then(cahier_core::base64::decode)
                .ok_or_else(|| io("réponse illisible"))?;
            return Ok(Loaded {
                doc: format::read(&bytes).map_err(io)?,
                selection: Some(v["selection"].clone()),
            });
        }
        let path = t
            .path
            .as_deref()
            .ok_or_else(|| io("document sans fichier"))?;
        Ok(Loaded {
            doc: open(path)?,
            selection: None,
        })
    }

    /// Lot sur un fichier fermé, ou sur une copie en mémoire (`dry_run`).
    pub fn edit(&mut self, t: &Target, request: &Value, dry_run: bool) -> Result<Value> {
        let ops_list = request["ops"].as_array().cloned().unwrap_or_default();
        let latex = request["syntax"] == "latex";
        let batch = request["batch_id"].as_str().unwrap_or("");
        if dry_run {
            let mut editor = editor(self.load(t)?.doc);
            let results = ops::apply(&mut editor, &ops_list, latex, &[])?;
            return Ok(json!({"applied": false, "dry_run": true, "results": results}));
        }
        if let Some(pipe) = &t.app {
            return live::request(pipe, request);
        }
        let path = t.path.clone().ok_or_else(|| io("document sans fichier"))?;
        all_apps_answer()?;
        let _lock = lock(&path)?;
        let mut journal = Journal::open(&t.doc)?;
        if let Some(e) = journal
            .entries
            .iter()
            .find(|e| e["batch_id"] == batch && e["undone"] != true)
        {
            return Ok(
                json!({"applied": false, "replayed": true, "batch_id": batch, "results": e["results"]}),
            );
        }
        let before = fs::read(&path).map_err(io)?;
        let mut editor = editor(format::read(&before).map_err(io)?);
        let results = ops::apply(&mut editor, &ops_list, latex, &[])?;
        let after = format::write(&editor.doc).map_err(io)?;
        journal.push(
            batch,
            request["label"].as_str().unwrap_or(""),
            &before,
            &after,
            &results,
        )?;
        replace(&path, &before, &after)?;
        Ok(json!({"applied": true, "batch_id": batch, "results": results}))
    }

    pub fn history(&mut self, t: &Target, args: &Value) -> Result<Value> {
        let action = args["action"].as_str().unwrap_or("list");
        if let Some(pipe) = &t.app {
            let request = json!({"cmd": "history", "doc": t.doc, "action": action, "batch_id": args["batch_id"]});
            return live::request(pipe, &request);
        }
        let path = t.path.clone().ok_or_else(|| io("document sans fichier"))?;
        all_apps_answer()?;
        let _lock = lock(&path)?;
        let mut journal = Journal::open(&t.doc)?;
        let current = fs::read(&path).map_err(io)?;
        let now = format::sha256_hex(&current);
        let wanted = args["batch_id"].as_str();
        let checkpoint = || -> Result<PathBuf> {
            let name = args["checkpoint"]
                .as_str()
                .ok_or_else(|| Error::new("invalid_op", "« checkpoint » manque"))?;
            Ok(journal.dir.join(format!("point-{}.dpr", file_name(name))))
        };
        match action {
            "list" => Ok(json!({"entries": journal.entries.iter().map(|e| json!({
                "batch_id": e["batch_id"], "label": e["label"], "at": e["at"], "undone": e["undone"],
                "undoable": e["undone"] != true && e["after_sha"] == now.as_str(),
            })).collect::<Vec<_>>()})),
            "undo" | "redo" => {
                let undo = action == "undo";
                // Annuler : le dernier appliqué. Rétablir : le premier annulé encore rétablissable.
                let i = journal
                    .entries
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(_, e)| {
                        (e["undone"] == true) != undo
                            && wanted.is_none_or(|w| e["batch_id"] == w)
                            && (undo || e["before_sha"] == now.as_str() || wanted.is_some())
                    })
                    .map(|(i, _)| i)
                    .ok_or_else(|| Error::new("not_found", "rien à faire"))?;
                let e = journal.entries[i].clone();
                let (expected, side) = if undo {
                    (&e["after_sha"], "before")
                } else {
                    (&e["before_sha"], "after")
                };
                if *expected != now.as_str() {
                    return Err(Error::new(
                        "conflict",
                        "le fichier a changé depuis ce lot : rien n’est écrasé",
                    ));
                }
                let stored = journal
                    .dir
                    .join(format!("{}.{side}.dpr", e["file"].as_str().unwrap_or("")));
                let data = fs::read(stored).map_err(io)?;
                replace(&path, &current, &data)?;
                journal.entries[i]["undone"] = undo.into();
                journal.save()?;
                Ok(json!({action: e["batch_id"]}))
            }
            "checkpoint" => {
                fs::write(checkpoint()?, &current).map_err(io)?;
                Ok(json!({"checkpoint": args["checkpoint"]}))
            }
            "restore" => {
                let data = fs::read(checkpoint()?)
                    .map_err(|_| Error::new("not_found", "point de reprise inconnu"))?;
                let batch = id::new('r');
                journal.push(&batch, "Retour au point de reprise", &current, &data, &[])?;
                replace(&path, &current, &data)?;
                Ok(json!({"restored": args["checkpoint"], "batch_id": batch}))
            }
            a => Err(format!("action inconnue : {a}").into()),
        }
    }

    /// Document neuf, d'après un modèle intégré ou enregistré.
    pub fn create(&mut self, args: &Value) -> Result<(PathBuf, Document)> {
        let name = args["template"].as_str().unwrap_or("blank");
        let mut doc = match template::create(name) {
            Some(d) => d,
            None => {
                let file = templates_dir().join(format!("{}.dpr", file_name(name)));
                let mut d = format::open(&file)
                    .map_err(|_| Error::new("not_found", format!("modèle inconnu : {name}")))?;
                d.manifest.id = id::new('d');
                d.manifest.created = format::now_iso();
                d
            }
        };
        if let Some(t) = args["title"].as_str() {
            doc.manifest.title = t.chars().take(200).collect();
        }
        let path = self.destination(args, &doc.manifest.title, "dpr")?;
        format::save(&doc, &path).map_err(io)?;
        Ok((path, doc))
    }

    /// Où écrire : `path`, ou le titre dans le premier dossier autorisé. Jamais par-dessus un
    /// fichier sans `overwrite`, et un document existant n'est jamais écrasé.
    pub fn destination(&self, args: &Value, title: &str, ext: &str) -> Result<PathBuf> {
        let default = format!("{}.{ext}", file_name(title));
        let wanted = args["path"].as_str().unwrap_or(&default);
        let wanted = if Path::new(wanted).extension().is_none() {
            format!("{wanted}.{ext}")
        } else {
            wanted.to_string()
        };
        let path = self.allow(&wanted, &[ext])?;
        if path.exists() && (ext == "dpr" || args["overwrite"].as_bool() != Some(true)) {
            return Err(Error::new(
                "exists",
                format!("existe déjà : {}", path.display()),
            ));
        }
        Ok(path)
    }
}

fn open(path: &Path) -> Result<Document> {
    format::open(path).map_err(io)
}

/// Une application muette (boîte de dialogue ouverte) a peut-être ce document à l'écran : on
/// n'écrit pas le fichier dans son dos.
fn all_apps_answer() -> Result<()> {
    for pipe in live::apps() {
        live::request(&pipe, &json!({"cmd": "info"}))?;
    }
    Ok(())
}

pub fn editor(doc: Document) -> Editor {
    let mut e = Editor::new(doc);
    e.set_math_assist(Box::new(cahier_math::Assist));
    e
}

/// Un seul serveur écrit un fichier à la fois ; le système libère le verrou d'un mort.
fn lock(path: &Path) -> Result<File> {
    let dir = live::data_dir().join("locks");
    fs::create_dir_all(&dir).map_err(io)?;
    let key = format::sha256_hex(path.to_string_lossy().to_lowercase().as_bytes());
    let file = File::create(dir.join(format!("{}.lock", &key[..24]))).map_err(io)?;
    for _ in 0..100 {
        if file.try_lock().is_ok() {
            return Ok(file);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(Error::new("busy", "un autre serveur écrit ce document"))
}

/// Écriture atomique, seulement si le fichier est encore celui qu'on a lu.
fn replace(path: &Path, expected: &[u8], data: &[u8]) -> Result<()> {
    if fs::read(path).map_err(io)? != expected {
        return Err(Error::new(
            "conflict",
            "le fichier vient de changer : relire",
        ));
    }
    let tmp = path.with_extension(format!("dpr.{}.tmp", std::process::id()));
    let written = fs::write(&tmp, data).and_then(|()| fs::rename(&tmp, path));
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written.map_err(io)
}

/// Les lots d'un document, avec l'état d'avant et d'après, hors du `.dpr`.
struct Journal {
    dir: PathBuf,
    entries: Vec<Value>,
}

impl Journal {
    fn open(doc: &str) -> Result<Journal> {
        let dir = live::data_dir().join("journal").join(file_name(doc));
        fs::create_dir_all(&dir).map_err(io)?;
        let entries = fs::read(dir.join("log.json"))
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or_default();
        Ok(Journal { dir, entries })
    }

    fn save(&self) -> Result<()> {
        let data = serde_json::to_vec(&self.entries).map_err(io)?;
        fs::write(self.dir.join("log.json"), data).map_err(io)
    }

    fn push(
        &mut self,
        batch: &str,
        label: &str,
        before: &[u8],
        after: &[u8],
        results: &[Value],
    ) -> Result<()> {
        let file = id::new('j');
        fs::write(self.dir.join(format!("{file}.before.dpr")), before).map_err(io)?;
        fs::write(self.dir.join(format!("{file}.after.dpr")), after).map_err(io)?;
        self.entries.push(json!({
            "batch_id": batch, "label": label, "at": format::now_iso(), "file": file,
            "before_sha": format::sha256_hex(before), "after_sha": format::sha256_hex(after),
            "results": results, "undone": false,
        }));
        // Seules nos propres copies sont effacées.
        while self.entries.len() > KEPT_BATCHES {
            let old = self.entries.remove(0);
            if let Some(f) = old["file"].as_str() {
                for side in ["before", "after"] {
                    let _ = fs::remove_file(self.dir.join(format!("{f}.{side}.dpr")));
                }
            }
        }
        self.save()
    }
}
