//! Une séquence vue comme une suite d'éléments d'une position chacun (caractère ou nœud).

use cahier_core::{MathItem, MathNode, Seq};
use serde_json::{Map, Value};

pub(crate) type Marks = Map<String, Value>;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tok {
    C(char, Marks),
    N(MathNode),
    U(Value),
}

impl Tok {
    /// Caractère interprété : `None` pour un nœud et pour le texte normal.
    pub fn ch(&self) -> Option<char> {
        match self {
            Tok::C(c, m) if !flag(m, "nor") && !flag(m, "lit") => Some(*c),
            _ => None,
        }
    }
}

pub(crate) fn flag(m: &Marks, key: &str) -> bool {
    m.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// `ℝ` se range comme Word le fait : `R` avec `scr = double-struck`.
pub(crate) fn chr(c: char, mut marks: Marks) -> Tok {
    let base = match c {
        'ℂ' => 'C',
        'ℍ' => 'H',
        'ℕ' => 'N',
        'ℙ' => 'P',
        'ℚ' => 'Q',
        'ℝ' => 'R',
        'ℤ' => 'Z',
        _ => return Tok::C(c, marks),
    };
    marks.insert("scr".into(), "double-struck".into());
    Tok::C(base, marks)
}

pub(crate) fn flatten(s: &Seq) -> Vec<Tok> {
    let mut out = Vec::with_capacity(s.len());
    for item in &s.0 {
        match item {
            MathItem::Run { text, marks } => {
                out.extend(text.chars().map(|c| chr(c, marks.clone())));
            }
            MathItem::Node(n) => out.push(Tok::N(n.clone())),
            MathItem::Unknown(v) => out.push(Tok::U(v.clone())),
        }
    }
    out
}

pub(crate) fn unflatten(t: impl IntoIterator<Item = Tok>) -> Seq {
    let mut items: Vec<MathItem> = Vec::new();
    for tok in t {
        match tok {
            Tok::C(c, marks) => match items.last_mut() {
                Some(MathItem::Run { text, marks: m }) if *m == marks => text.push(c),
                _ => items.push(MathItem::Run {
                    text: c.into(),
                    marks,
                }),
            },
            Tok::N(n) => items.push(MathItem::Node(n)),
            Tok::U(v) => items.push(MathItem::Unknown(v)),
        }
    }
    Seq(items)
}
