//! Lecture ciblée : un document en petits objets `{id, rev, type, …}`.

use cahier_core::format::block_revision;
use cahier_core::inline::Inline;
use cahier_core::model::{Block, BlockKind, Document};
use serde_json::{Value, json};

/// Texte d'un paragraphe tel que l'assistant peut le réécrire : `$…$` pour une équation.
pub fn text(content: &[Inline]) -> String {
    let mut s = String::new();
    for x in content {
        match x {
            Inline::Text { text, .. } => s.push_str(&text.replace('$', "\\$")),
            Inline::Break => s.push('\n'),
            Inline::Math { m } => {
                s.push('$');
                s.push_str(&cahier_math::linear(m));
                s.push('$');
            }
            Inline::Field(f) => s.push_str(&format!("[champ {f}]")),
            Inline::Image(_) => s.push_str("[image]"),
            Inline::Note(_) => s.push_str("[note]"),
            Inline::Object(_) => s.push_str("[objet]"),
        }
    }
    s
}

pub fn block(b: &Block) -> Value {
    let mut v = json!({"id": b.id, "rev": block_revision(b)});
    if let Some(s) = &b.style {
        v["style"] = s.clone().into();
    }
    if let Some(l) = &b.list {
        v["list"] = json!({"kind": l.id, "level": l.level});
    }
    let t = match &b.kind {
        BlockKind::Paragraph { content } => {
            v["text"] = text(content).into();
            "p"
        }
        BlockKind::Math { m, .. } => {
            v["math"] = cahier_math::linear(m).into();
            "math"
        }
        BlockKind::Table { rows, .. } => {
            v["rows"] = rows
                .iter()
                .map(|r| {
                    r.cells
                        .iter()
                        .map(|c| Value::from_iter(c.blocks.iter().map(|b| block(b))))
                        .collect::<Value>()
                })
                .collect();
            "table"
        }
        BlockKind::Image(i) => {
            v["alt"] = json!(i.alt);
            v["size_pt"] = json!([i.width, i.height]);
            "image"
        }
        BlockKind::Code { language, text } => {
            v["language"] = language.clone().into();
            v["text"] = text.clone().into();
            "code"
        }
        BlockKind::Toc { .. } => "toc",
        BlockKind::Break { .. } => "break",
        BlockKind::Other { t } => t,
    };
    v["type"] = t.into();
    v
}

/// Blocs du corps, dans l'ordre.
pub fn body(doc: &Document) -> impl Iterator<Item = &Block> {
    doc.sections
        .iter()
        .flat_map(|s| s.blocks.iter().map(AsRef::as_ref))
}

/// Titres et comptes : le point d'entrée d'une lecture.
pub fn outline(doc: &Document) -> Value {
    let headings: Vec<Value> = body(doc)
        .filter_map(|b| {
            let level: u8 = b.style.as_deref()?.strip_prefix("heading")?.parse().ok()?;
            Some(json!({"id": b.id, "level": level, "text": text(b.content()?)}))
        })
        .collect();
    let equations = body(doc)
        .map(|b| match &b.kind {
            BlockKind::Math { .. } => 1,
            BlockKind::Paragraph { content } => content
                .iter()
                .filter(|x| matches!(x, Inline::Math { .. }))
                .count(),
            _ => 0,
        })
        .sum::<usize>();
    let margin = |h: &Option<cahier_core::model::HeaderFooter>| {
        h.as_ref().map(|h| {
            h.blocks
                .iter()
                .filter_map(|b| b.content().map(|c| text(c)))
                .collect::<Vec<_>>()
                .join("\n")
        })
    };
    json!({
        "title": doc.manifest.title,
        "headings": headings,
        "blocks": body(doc).count(),
        "equations": equations,
        "header": doc.sections.first().and_then(|s| margin(&s.header)),
        "footer": doc.sections.first().and_then(|s| margin(&s.footer)),
    })
}
