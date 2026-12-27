//! Numéros des listes, des notes, et titres du sommaire.

use std::collections::HashMap;

use cahier_core::model::Blocks;
use cahier_core::{Block, BlockKind, Document, Inline};

/// Un titre repris par le sommaire.
pub struct Heading {
    pub id: String,
    pub level: u8,
    pub text: String,
}

#[derive(Default)]
pub struct Numbers {
    /// Libellé de puce ou de numéro, par bloc.
    pub lists: HashMap<String, String>,
    /// Numéro affiché d'une note, par identifiant de note.
    pub notes: HashMap<String, String>,
    /// Identifiants des notes de fin, dans l'ordre.
    pub endnotes: Vec<String>,
    pub headings: Vec<Heading>,
}

pub fn roman(mut n: u32) -> String {
    let mut s = String::new();
    for (value, digits) in [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ] {
        while n >= value && s.len() < 32 {
            s.push_str(digits);
            n -= value;
        }
    }
    s
}

fn letters(n: u32) -> String {
    let n = n.max(1) - 1;
    let c = char::from(b'a' + (n % 26) as u8);
    std::iter::repeat_n(c, (n / 26 + 1).min(8) as usize).collect()
}

fn format(n: u32, format: &str) -> String {
    match format {
        "lowerLetter" => letters(n),
        "upperLetter" => letters(n).to_uppercase(),
        "lowerRoman" => roman(n),
        "upperRoman" => roman(n).to_uppercase(),
        _ => n.to_string(),
    }
}

struct Walk<'a> {
    doc: &'a Document,
    counters: HashMap<&'a str, [Option<u32>; 9]>,
    foot: u32,
    end: u32,
    out: Numbers,
}

impl<'a> Walk<'a> {
    fn blocks(&mut self, blocks: &'a Blocks) {
        for b in blocks {
            self.block(b);
        }
    }

    fn block(&mut self, b: &'a Block) {
        if let Some(l) = &b.list
            && let Some(def) = self.doc.styles.lists.get(&l.id)
        {
            let level = usize::from(l.level).min(8);
            let start = |i: usize| {
                def.levels
                    .get(i)
                    .or(def.levels.last())
                    .map_or(1, |x| x.start)
            };
            let counters = self.counters.entry(&l.id).or_default();
            counters[level] = Some(match (l.restart, counters[level]) {
                (Some(n), _) => n,
                (None, Some(n)) => n.saturating_add(1),
                (None, None) => start(level),
            });
            counters[level + 1..].fill(None);
            if let Some(def_level) = def.levels.get(level).or(def.levels.last()) {
                let mut text = def_level.text.clone();
                if def_level.format != "bullet" {
                    for i in (0..=level).rev() {
                        let f = def
                            .levels
                            .get(i)
                            .filter(|_| !def_level.legal)
                            .map_or("decimal", |x| x.format.as_str());
                        let n = counters[i].unwrap_or_else(|| start(i));
                        text = text.replace(&format!("%{}", i + 1), &format(n, f));
                    }
                }
                self.out.lists.insert(b.id.clone(), text);
            }
        }
        if let Some(level) = b
            .style
            .as_deref()
            .and_then(|s| s.strip_prefix("heading"))
            .and_then(|n| n.parse::<u8>().ok())
            && let Some(content) = b.content()
        {
            let text: String = content
                .iter()
                .filter_map(|x| match x {
                    Inline::Text { text, marks } if marks.hidden != Some(true) => {
                        Some(text.as_str())
                    }
                    _ => None,
                })
                .collect();
            if !text.trim().is_empty() {
                self.out.headings.push(Heading {
                    id: b.id.clone(),
                    level,
                    text: text.split_whitespace().collect::<Vec<_>>().join(" "),
                });
            }
        }
        for x in b.content().into_iter().flatten() {
            if let Inline::Note(id) = x {
                let end = self.doc.notes.get(id).is_some_and(|n| n["kind"] == "end");
                let label = if end {
                    self.end += 1;
                    self.out.endnotes.push(id.clone());
                    roman(self.end)
                } else {
                    self.foot += 1;
                    self.foot.to_string()
                };
                self.out.notes.insert(id.clone(), label);
            }
        }
        if let BlockKind::Table { rows, .. } = &b.kind {
            for cell in rows.iter().flat_map(|r| &r.cells) {
                self.blocks(&cell.blocks);
            }
        }
    }
}

pub fn number(doc: &Document) -> Numbers {
    let mut w = Walk {
        doc,
        counters: HashMap::new(),
        foot: 0,
        end: 0,
        out: Numbers::default(),
    };
    for s in &doc.sections {
        w.blocks(&s.blocks);
    }
    w.out
}
