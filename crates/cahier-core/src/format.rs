//! Lecture et écriture du format `.dpr` (`docs/format.md`).

use std::collections::BTreeMap;
use std::fmt;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::json::canonical;
use crate::model::{Block, Document, Manifest, Section};
use crate::styles::StyleSheet;

pub const MIMETYPE: &str = "application/vnd.dpr.document+zip";
const MAX_ENTRIES: usize = 5_000;
const MAX_BYTES: u64 = 500 * 1024 * 1024;
const MAX_DEPTH: usize = 64;

#[derive(Debug)]
pub enum FormatError {
    /// La signature n'est pas celle d'un document Cahier.
    NotDpr,
    /// Contenu refusé à la lecture défensive.
    Refused(String),
    Invalid(String),
    Io(std::io::Error),
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormatError::NotDpr => write!(f, "ce fichier n’est pas un document Cahier"),
            FormatError::Refused(s) => write!(f, "document refusé : {s}"),
            FormatError::Invalid(s) => write!(f, "document illisible : {s}"),
            FormatError::Io(e) => write!(f, "erreur de fichier : {e}"),
        }
    }
}
impl std::error::Error for FormatError {}
impl From<std::io::Error> for FormatError {
    fn from(e: std::io::Error) -> Self {
        FormatError::Io(e)
    }
}

pub type Entries = BTreeMap<String, Arc<[u8]>>;

/// Reconnaît le format à sa signature, jamais à l'extension.
pub fn is_dpr(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
        && bytes.get(30..38) == Some(b"mimetype".as_slice())
        && bytes.get(38..38 + MIMETYPE.len()) == Some(MIMETYPE.as_bytes())
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Révision d'un bloc : empreinte de sa forme canonique sans aucun champ `ooxml`.
pub fn block_revision(block: &Block) -> String {
    revision_of(&block.to_json())
}

pub fn revision_of(v: &Value) -> String {
    fn strip(v: &Value) -> Value {
        match v {
            Value::Object(m) => Value::Object(
                m.iter()
                    .filter(|(k, _)| *k != "ooxml")
                    .map(|(k, v)| (k.clone(), strip(v)))
                    .collect(),
            ),
            Value::Array(a) => a.iter().map(strip).collect(),
            other => other.clone(),
        }
    }
    let mut h = sha256_hex(crate::json::jcs(&strip(v)).as_bytes());
    h.truncate(12);
    h
}

/// Date ISO 8601 UTC, à la seconde.
pub fn now_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    iso(secs)
}

fn iso(secs: u64) -> String {
    // Calendrier civil à partir du nombre de jours (algorithme de H. Hinnant).
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let s = secs % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

// ----- écriture -----

/// Toutes les entrées de l'archive, `mimetype` comprise.
pub fn to_entries(doc: &Document) -> Entries {
    let mut entries = Entries::new();
    let mut put = |name: &str, data: Vec<u8>| {
        entries.insert(name.to_string(), data.into());
    };
    let value = |v: &Value| canonical(v).into_bytes();
    let document = json!({
        "sections": serde_json::to_value(&doc.sections).unwrap_or_default(),
        "notes": doc.notes,
    });
    put("document.json", value(&document));
    put(
        "styles.json",
        value(&serde_json::to_value(&doc.styles).unwrap_or_default()),
    );
    if let Some(a) = &doc.annotations {
        put("annotations.json", value(a));
    }
    for (name, data) in doc.media.iter().chain(&doc.other) {
        entries.insert(name.clone(), data.clone());
    }

    let mut manifest = serde_json::to_value(&doc.manifest).unwrap_or_default();
    let digests: Map<String, Value> = entries
        .iter()
        .map(|(n, d)| (n.clone(), format!("sha256:{}", sha256_hex(d)).into()))
        .collect();
    let mut requires = Map::new();
    for s in &doc.sections {
        for b in &s.blocks {
            let j = &b.extra;
            if let (Some(t), Some(v)) = (j.get("type").and_then(Value::as_str), j.get("version")) {
                requires.insert(t.into(), v.clone());
            }
        }
    }
    manifest["format"] = "dpr".into();
    if manifest.get("version").is_none() {
        manifest["version"] = "1.0".into();
    }
    manifest["requires"] = Value::Object(requires);
    manifest["entries"] = Value::Object(digests);
    entries.insert(
        "manifest.json".into(),
        canonical(&manifest).into_bytes().into(),
    );
    entries.insert("mimetype".into(), MIMETYPE.as_bytes().into());
    entries
}

/// L'archive : `mimetype` d'abord et non compressée, puis les entrées triées, à date fixe.
pub fn write(doc: &Document) -> Result<Vec<u8>, FormatError> {
    pack(&to_entries(doc))
}

pub fn pack(entries: &Entries) -> Result<Vec<u8>, FormatError> {
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};
    let err = |e: zip::result::ZipError| FormatError::Invalid(e.to_string());
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default()
        .last_modified_time(zip::DateTime::default())
        .compression_method(CompressionMethod::Deflated);
    let first = entries.get_key_value("mimetype");
    let rest = entries.iter().filter(|(n, _)| *n != "mimetype");
    for (name, data) in first.into_iter().chain(rest) {
        let o = if name == "mimetype" {
            options.compression_method(CompressionMethod::Stored)
        } else {
            options
        };
        zip.start_file(name.as_str(), o).map_err(err)?;
        zip.write_all(data)?;
    }
    Ok(zip.finish().map_err(err)?.into_inner())
}

/// Enregistrement atomique : fichier temporaire puis renommage.
pub fn save(doc: &Document, path: &Path) -> Result<(), FormatError> {
    let bytes = write(doc)?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    let tmp = std::path::PathBuf::from(tmp);
    let result = std::fs::File::create(&tmp)
        .and_then(|mut f| {
            f.write_all(&bytes)?;
            f.sync_all()
        })
        .and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(result?)
}

pub fn open(path: &Path) -> Result<Document, FormatError> {
    if std::fs::metadata(path)?.len() > MAX_BYTES {
        return Err(FormatError::Refused("fichier de plus de 500 Mo".into()));
    }
    read(&std::fs::read(path)?)
}

// ----- lecture -----

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains(['\\', ':', '\0'])
        && name.split('/').all(|p| p != ".." && p != ".")
}

pub fn read(bytes: &[u8]) -> Result<Document, FormatError> {
    if !is_dpr(bytes) {
        return Err(FormatError::NotDpr);
    }
    let err = |e: zip::result::ZipError| FormatError::Invalid(e.to_string());
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(err)?;
    if zip.len() > MAX_ENTRIES {
        return Err(FormatError::Refused("trop d’entrées".into()));
    }
    // La bibliothèque masque les noms en double : on les compte dans le répertoire central.
    let central = bytes.windows(4).filter(|w| *w == b"PK\x01\x02").count();
    let mut entries = Entries::new();
    let mut total = 0u64;
    for i in 0..zip.len() {
        let file = zip.by_index(i).map_err(err)?;
        let name = file.name().to_string();
        if name.ends_with('/') {
            continue;
        }
        if !safe_name(&name) {
            return Err(FormatError::Refused(format!("nom d’entrée « {name} »")));
        }
        let mut data = Vec::new();
        // La taille annoncée ne prouve rien : on borne la lecture elle-même.
        file.take(MAX_BYTES - total + 1).read_to_end(&mut data)?;
        total += data.len() as u64;
        if total > MAX_BYTES {
            return Err(FormatError::Refused("plus de 500 Mo décompressés".into()));
        }
        if entries.insert(name, data.into()).is_some() {
            return Err(FormatError::Refused("entrées en double".into()));
        }
    }
    let declared = bytes
        .windows(22)
        .rev()
        .find(|w| w.starts_with(b"PK\x05\x06"))
        .map_or(0, |w| u16::from_le_bytes([w[10], w[11]]) as usize);
    if declared != zip.len() && central > zip.len() {
        return Err(FormatError::Refused("entrées en double".into()));
    }
    from_entries(entries)
}

/// Contrôle d'un JSON venu d'un fichier : profondeur, clés, nombres, couleurs, polices.
pub(crate) fn check(v: &Value, key: &str, depth: usize) -> Result<(), FormatError> {
    let refuse = |s: String| Err(FormatError::Refused(s));
    if depth > MAX_DEPTH {
        return refuse("imbrication de plus de 64 niveaux".into());
    }
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                if k == "__proto__" {
                    return refuse("clé __proto__".into());
                }
                check(x, k, depth + 1)?;
            }
        }
        Value::Array(a) => {
            for x in a {
                check(x, key, depth + 1)?;
            }
        }
        Value::Number(n) => {
            if n.as_f64().is_none_or(|f| !f.is_finite() || f.abs() > 1e7) {
                return refuse(format!("nombre hors bornes pour « {key} »"));
            }
        }
        Value::String(s) => match key {
            "color" | "hl" | "shading" | "fill" if !valid_color(s) => {
                return refuse(format!("couleur invalide « {} »", s.escape_debug()));
            }
            "font" if !valid_font(s) => return refuse("nom de police invalide".into()),
            _ => {}
        },
        _ => {}
    }
    Ok(())
}

/// `#RRGGBB` ou `@jeton`.
pub fn valid_color(s: &str) -> bool {
    match s.strip_prefix('@') {
        Some(t) => !t.is_empty() && t.len() <= 32 && t.chars().all(|c| c.is_ascii_alphanumeric()),
        None => crate::charter::rgb(s).is_some(),
    }
}

pub fn valid_font(s: &str) -> bool {
    !s.is_empty()
        && s.chars().count() <= 64
        && s.chars()
            .all(|c| c.is_alphanumeric() || c == ' ' || c == '-')
}

/// Seuls ces liens sont actifs ; les autres restent dans le texte, inertes.
pub fn link_is_safe(link: &str) -> bool {
    let l = link.to_ascii_lowercase();
    ["https:", "http:", "mailto:", "#b_"]
        .iter()
        .any(|p| l.starts_with(p))
}

pub fn from_entries(mut entries: Entries) -> Result<Document, FormatError> {
    let invalid = |s: String| FormatError::Invalid(s);
    if entries.remove("mimetype").as_deref() != Some(MIMETYPE.as_bytes()) {
        return Err(FormatError::NotDpr);
    }
    let mut json = |name: &str| -> Result<Option<Value>, FormatError> {
        let Some(data) = entries.remove(name) else {
            return Ok(None);
        };
        let v: Value = serde_json::from_slice(&data)
            .map_err(|e| FormatError::Invalid(format!("{name} : {e}")))?;
        check(&v, "", 0)?;
        Ok(Some(v))
    };
    let manifest = json("manifest.json")?.ok_or_else(|| invalid("manifest.json absent".into()))?;
    let document = json("document.json")?.ok_or_else(|| invalid("document.json absent".into()))?;
    let styles = json("styles.json")?.ok_or_else(|| invalid("styles.json absent".into()))?;
    let annotations = json("annotations.json")?;

    let mut manifest: Manifest =
        serde_json::from_value(manifest).map_err(|e| invalid(format!("manifest.json : {e}")))?;
    // Recalculées à chaque écriture.
    manifest.extra.remove("entries");
    let Value::Object(mut document) = document else {
        return Err(invalid("document.json n’est pas un objet".into()));
    };
    let sections: Vec<Section> =
        serde_json::from_value(document.remove("sections").unwrap_or_default())
            .map_err(|e| invalid(format!("document.json : {e}")))?;
    if sections.is_empty() {
        return Err(invalid("aucune section".into()));
    }
    let notes = match document.remove("notes") {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let styles: StyleSheet =
        serde_json::from_value(styles).map_err(|e| invalid(format!("styles.json : {e}")))?;
    let (media, other) = entries
        .into_iter()
        .partition(|(n, _)| n.starts_with("media/"));
    Ok(Document {
        manifest,
        sections,
        notes,
        styles,
        annotations,
        media,
        other,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        assert_eq!(super::iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(super::iso(1_798_380_000), "2026-12-27T14:00:00Z");
    }
}
