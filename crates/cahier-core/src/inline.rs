//! Contenu d'un paragraphe (`docs/format.md` § 5, segments).
//!
//! Chaque caractère (scalaire Unicode) compte pour une position, chaque objet en ligne aussi.

use serde_json::{Map, Value, json};

use crate::math::Seq;
use crate::model::{Image, Marks};

// Le texte, variante la plus lourde, est aussi la plus fréquente : l’indirection coûterait plus.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum Inline {
    Text {
        text: String,
        marks: Marks,
    },
    /// Équation en ligne.
    Math {
        m: Seq,
    },
    /// Saut de ligne manuel.
    Break,
    Image(Box<Image>),
    /// Appel de note.
    Note(String),
    /// `page`, `pages`, `date`.
    Field(String),
    /// Renvoi, terme lié ou objet inconnu, conservé tel quel.
    Object(Value),
}

/// Caractère qui représente un objet dans le texte brut.
pub const OBJECT: char = '\u{FFFC}';

impl Inline {
    pub fn text(s: impl Into<String>) -> Inline {
        Inline::Text {
            text: s.into(),
            marks: Marks::default(),
        }
    }
    pub fn styled(s: impl Into<String>, marks: Marks) -> Inline {
        Inline::Text {
            text: s.into(),
            marks,
        }
    }
    pub fn len(&self) -> usize {
        match self {
            Inline::Text { text, .. } => text.chars().count(),
            _ => 1,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

pub fn len(content: &[Inline]) -> usize {
    content.iter().map(Inline::len).sum()
}

/// Texte brut : un caractère par position.
pub fn plain(content: &[Inline]) -> String {
    let mut s = String::new();
    for x in content {
        match x {
            Inline::Text { text, .. } => s.push_str(text),
            Inline::Break => s.push('\n'),
            _ => s.push(OBJECT),
        }
    }
    s
}

pub fn normalize(content: &mut Vec<Inline>) {
    let mut out: Vec<Inline> = Vec::with_capacity(content.len());
    for x in content.drain(..) {
        match x {
            Inline::Text { text, .. } if text.is_empty() => {}
            Inline::Text { text, marks } => match out.last_mut() {
                Some(Inline::Text { text: t, marks: m }) if *m == marks => t.push_str(&text),
                _ => out.push(Inline::Text { text, marks }),
            },
            other => out.push(other),
        }
    }
    *content = out;
}

/// Coupe pour qu'un segment commence à `offset`, et rend son index.
pub fn split_at(content: &mut Vec<Inline>, offset: usize) -> usize {
    let mut at = 0;
    for i in 0..content.len() {
        if at == offset {
            return i;
        }
        let n = content[i].len();
        if offset < at + n {
            if let Inline::Text { text, marks } = &mut content[i] {
                let byte = text
                    .char_indices()
                    .nth(offset - at)
                    .map_or(text.len(), |c| c.0);
                let right = text.split_off(byte);
                let marks = marks.clone();
                content.insert(i + 1, Inline::Text { text: right, marks });
            }
            return i + 1;
        }
        at += n;
    }
    content.len()
}

pub fn remove(content: &mut Vec<Inline>, from: usize, to: usize) -> Vec<Inline> {
    let a = split_at(content, from);
    let b = split_at(content, to.max(from));
    let out = content.drain(a..b).collect();
    normalize(content);
    out
}

pub fn insert(content: &mut Vec<Inline>, offset: usize, items: Vec<Inline>) {
    let i = split_at(content, offset);
    content.splice(i..i, items);
    normalize(content);
}

pub fn slice(content: &[Inline], from: usize, to: usize) -> Vec<Inline> {
    let mut c = content.to_vec();
    remove(&mut c, from, to)
}

/// Objet ou caractère qui commence à `offset`.
pub fn at(content: &[Inline], offset: usize) -> Option<(&Inline, usize)> {
    let mut start = 0;
    for x in content {
        let n = x.len();
        if offset < start + n {
            return Some((x, offset - start));
        }
        start += n;
    }
    None
}

pub fn char_at(content: &[Inline], offset: usize) -> Option<char> {
    match at(content, offset)? {
        (Inline::Text { text, .. }, i) => text.chars().nth(i),
        (Inline::Break, _) => Some('\n'),
        _ => Some(OBJECT),
    }
}

/// Marques que prend un caractère tapé à `offset` : celles du texte qui précède, sinon qui suit.
pub fn marks_at(content: &[Inline], offset: usize) -> Marks {
    let pick = |o: usize| match at(content, o) {
        Some((Inline::Text { marks, .. }, _)) => Some(marks.clone()),
        _ => None,
    };
    let mut m = offset
        .checked_sub(1)
        .and_then(pick)
        .or_else(|| pick(offset))
        .unwrap_or_default();
    // Un lien ne s'étend pas à ce qu'on tape après lui.
    m.link = None;
    m
}

pub fn math_mut(content: &mut [Inline], offset: usize) -> Option<&mut Seq> {
    let mut start = 0;
    for x in content {
        let n = x.len();
        if offset < start + n {
            return match x {
                Inline::Math { m } => Some(m),
                _ => None,
            };
        }
        start += n;
    }
    None
}

pub fn to_json(content: &[Inline]) -> Value {
    Value::Array(
        content
            .iter()
            .map(|x| match x {
                Inline::Text { text, marks } if marks.is_empty() => text.clone().into(),
                Inline::Text { text, marks } => json!([text, marks]),
                Inline::Math { m } => json!({"m": m.to_json()}),
                Inline::Break => json!({"br": true}),
                Inline::Image(img) => json!({"img": img}),
                Inline::Note(id) => json!({"note": id}),
                Inline::Field(f) => json!({"field": f}),
                Inline::Object(v) => v.clone(),
            })
            .collect(),
    )
}

pub fn from_json(v: &Value) -> Result<Vec<Inline>, String> {
    let list = v
        .as_array()
        .ok_or("un contenu est un tableau de segments")?;
    let mut out = Vec::with_capacity(list.len());
    for x in list {
        out.push(match x {
            Value::String(s) => Inline::text(s.clone()),
            Value::Array(a) => match a.as_slice() {
                [Value::String(s), m @ Value::Object(_)] => Inline::styled(
                    s.clone(),
                    serde_json::from_value(m.clone()).map_err(|e| format!("marques : {e}"))?,
                ),
                _ => return Err("segment invalide".into()),
            },
            Value::Object(o) => object(o, x)?,
            _ => return Err("segment invalide".into()),
        });
    }
    normalize(&mut out);
    Ok(out)
}

fn object(o: &Map<String, Value>, whole: &Value) -> Result<Inline, String> {
    let only = |k: &str| (o.len() == 1).then(|| o.get(k)).flatten();
    Ok(if let Some(m) = only("m") {
        Inline::Math {
            m: Seq::from_json(m)?,
        }
    } else if only("br") == Some(&Value::Bool(true)) {
        Inline::Break
    } else if let Some(i) = only("img") {
        Inline::Image(Box::new(
            serde_json::from_value(i.clone()).map_err(|e| format!("image : {e}"))?,
        ))
    } else if let Some(Value::String(s)) = only("note") {
        Inline::Note(s.clone())
    } else if let Some(Value::String(s)) = only("field") {
        Inline::Field(s.clone())
    } else {
        Inline::Object(whole.clone())
    })
}
