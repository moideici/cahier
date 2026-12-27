//! Import `.docx` vers le modèle de Cahier (`docs/format.md`).
//!
//! Règle : rien ne se perd en silence. Ce qui n'est pas compris est compté dans le [`Report`],
//! et le fichier d'origine reste dans `source/original.docx`.

mod body;
mod draw;
mod math;
mod props;
mod styles;
mod symbols;
mod table;
mod xml;

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::io::{Cursor, Read};
use std::path::Path;

use cahier_core::{Document, format};

const MAX_ENTRIES: usize = 5_000;
const MAX_BYTES: u64 = 400 * 1024 * 1024;

/// Ce qui n'a pas été repris tel quel, avec le nombre de fois.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub items: BTreeMap<String, usize>,
}

impl Report {
    pub(crate) fn add(&mut self, what: String) {
        *self.items.entry(what).or_default() += 1;
    }
    pub fn count(&self) -> usize {
        self.items.values().sum()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.items.is_empty() {
            return writeln!(f, "tout est repris");
        }
        for (what, n) in &self.items {
            writeln!(f, "{n} × {what}")?;
        }
        Ok(())
    }
}

/// Les parties du paquet Office.
pub(crate) struct Package {
    parts: HashMap<String, Vec<u8>>,
}

/// Relations d'une partie : identifiant vers (cible, externe).
pub(crate) type Rels = HashMap<String, (String, bool)>;

impl Package {
    fn read(bytes: &[u8]) -> Result<Package, String> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|e| format!("ce fichier n’est pas un document Word : {e}"))?;
        if zip.len() > MAX_ENTRIES {
            return Err("trop d’entrées".into());
        }
        let mut parts = HashMap::new();
        let mut total = 0u64;
        for i in 0..zip.len() {
            let file = zip.by_index(i).map_err(|e| e.to_string())?;
            let name = file.name().replace('\\', "/");
            let mut data = Vec::new();
            // La taille annoncée ne prouve rien : on borne la lecture elle-même.
            file.take(MAX_BYTES - total + 1)
                .read_to_end(&mut data)
                .map_err(|e| e.to_string())?;
            total += data.len() as u64;
            if total > MAX_BYTES {
                return Err("document trop gros une fois décompressé".into());
            }
            parts.insert(name, data);
        }
        Ok(Package { parts })
    }

    pub(crate) fn data(&self, name: &str) -> Option<&[u8]> {
        self.parts.get(name).map(Vec::as_slice)
    }

    pub(crate) fn text(&self, name: &str) -> Option<String> {
        let d = self.data(name)?;
        let d = d.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(d);
        String::from_utf8(d.to_vec()).ok()
    }

    pub(crate) fn rels(&self, part: &str) -> Rels {
        let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
        let name = if dir.is_empty() {
            format!("_rels/{file}.rels")
        } else {
            format!("{dir}/_rels/{file}.rels")
        };
        let mut out = Rels::new();
        let Some(text) = self.text(&name) else {
            return out;
        };
        let Ok(doc) = roxmltree::Document::parse(&text) else {
            return out;
        };
        for r in doc.root_element().children().filter(|n| n.is_element()) {
            let (Some(id), Some(target)) = (r.attribute("Id"), r.attribute("Target")) else {
                continue;
            };
            let external = r.attribute("TargetMode") == Some("External");
            let target = if external {
                target.to_string()
            } else {
                resolve(dir, target)
            };
            out.insert(id.to_string(), (target, external));
        }
        out
    }
}

fn resolve(dir: &str, target: &str) -> String {
    let joined = match target.strip_prefix('/') {
        Some(t) => t.to_string(),
        None => format!("{dir}/{target}"),
    };
    let mut out: Vec<&str> = Vec::new();
    for p in joined.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            p => out.push(p),
        }
    }
    out.join("/")
}

/// Le contenu est-il un paquet Word ?
pub fn is_docx(bytes: &[u8]) -> bool {
    !format::is_dpr(bytes)
        && zip::ZipArchive::new(Cursor::new(bytes))
            .is_ok_and(|z| z.file_names().any(|n| n.ends_with("word/document.xml")))
}

/// Importe un fichier : document et rapport.
pub fn open(path: &Path) -> Result<(Document, Report), String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_BYTES {
        return Err("fichier trop gros".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let title = path
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    read(&bytes, &title)
}

/// Importe le contenu d'un `.docx` ; le document rendu se relit toujours.
pub fn read(bytes: &[u8], title: &str) -> Result<(Document, Report), String> {
    let package = Package::read(bytes)?;
    let mut report = Report::default();
    let mut doc = body::import(&package, title, &mut report)?;
    doc.other
        .insert("source/original.docx".into(), bytes.to_vec().into());
    // Ce qu'on écrit doit se relire : la lecture défensive du format s'applique aussi ici.
    let written = format::write(&doc).map_err(|e| e.to_string())?;
    format::read(&written).map_err(|e| format!("import incohérent : {e}"))?;
    Ok((doc, report))
}
