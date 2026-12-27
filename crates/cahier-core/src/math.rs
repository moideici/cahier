//! Arbre de maths calqué sur OMML (`docs/format.md` § 6).
//!
//! Une séquence est une suite d'éléments ; chaque caractère et chaque nœud compte pour une
//! position. Les arguments d'un nœud sont rangés dans un ordre fixe, ce qui permet de parcourir
//! l'arbre sans connaître le type du nœud (voir [`NodeKind::arg_keys`]).

use serde_json::{Map, Value};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seq(pub Vec<MathItem>);

#[derive(Clone, Debug, PartialEq)]
pub enum MathItem {
    /// Caractères de mêmes marques (`sty`, `scr`, `nor`, `color`…).
    Run {
        text: String,
        marks: Map<String, Value>,
    },
    Node(MathNode),
    /// Nœud d'un type inconnu, conservé tel quel.
    Unknown(Value),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Fraction,
    Radical,
    Sup,
    Sub,
    SubSup,
    Pre,
    Nary,
    Delimiter,
    Matrix,
    EqArray,
    Func,
    LimLow,
    LimUpp,
    Accent,
    Bar,
    GroupChr,
    Boxed,
    BorderBox,
    Phantom,
}

const KINDS: [(NodeKind, &str); 19] = [
    (NodeKind::Fraction, "f"),
    (NodeKind::Radical, "rad"),
    (NodeKind::Sup, "sSup"),
    (NodeKind::Sub, "sSub"),
    (NodeKind::SubSup, "sSubSup"),
    (NodeKind::Pre, "sPre"),
    (NodeKind::Nary, "nary"),
    (NodeKind::Delimiter, "d"),
    (NodeKind::Matrix, "m"),
    (NodeKind::EqArray, "eqArr"),
    (NodeKind::Func, "func"),
    (NodeKind::LimLow, "limLow"),
    (NodeKind::LimUpp, "limUpp"),
    (NodeKind::Accent, "acc"),
    (NodeKind::Bar, "bar"),
    (NodeKind::GroupChr, "groupChr"),
    (NodeKind::Boxed, "box"),
    (NodeKind::BorderBox, "borderBox"),
    (NodeKind::Phantom, "phant"),
];

impl NodeKind {
    pub fn code(self) -> &'static str {
        KINDS.iter().find(|k| k.0 == self).map_or("", |k| k.1)
    }
    pub fn from_code(code: &str) -> Option<NodeKind> {
        KINDS.iter().find(|k| k.1 == code).map(|k| k.0)
    }
    /// Clés JSON des arguments, dans l'ordre de `MathNode::args`. Vide pour les nœuds à liste
    /// d'arguments (`d`, `m`, `eqArr`).
    pub fn arg_keys(self) -> &'static [&'static str] {
        use NodeKind::*;
        match self {
            Fraction => &["num", "den"],
            Radical => &["deg", "e"],
            Sup => &["e", "sup"],
            Sub => &["e", "sub"],
            SubSup => &["e", "sub", "sup"],
            Pre => &["sub", "sup", "e"],
            Nary => &["sub", "sup", "e"],
            Func => &["fName", "e"],
            LimLow | LimUpp => &["e", "lim"],
            Accent | Bar | GroupChr | Boxed | BorderBox | Phantom => &["e"],
            Delimiter | Matrix | EqArray => &[],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MathNode {
    pub kind: NodeKind,
    /// Arguments ; pour une matrice, les cases ligne par ligne.
    pub args: Vec<Seq>,
    /// Nombre de colonnes d'une matrice, 0 ailleurs.
    pub cols: usize,
    /// Options (`chr`, `type`, `degHide`, `begChr`, `id`, `ctrl`…), clés du format.
    pub props: Map<String, Value>,
}

impl MathNode {
    /// Nœud neuf aux arguments vides. Une matrice naît en 2 × 2, les autres listes avec un élément.
    pub fn new(kind: NodeKind) -> MathNode {
        let (count, cols) = match kind {
            NodeKind::Matrix => (4, 2),
            NodeKind::Delimiter => (1, 0),
            NodeKind::EqArray => (2, 0),
            k => (k.arg_keys().len(), 0),
        };
        MathNode {
            kind,
            args: vec![Seq::default(); count],
            cols,
            props: Map::new(),
        }
    }

    pub fn flag(&self, key: &str) -> bool {
        self.props
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// L'argument est-il affiché, donc accessible au curseur ?
    pub fn arg_visible(&self, arg: usize) -> bool {
        use NodeKind::*;
        match (self.kind, arg) {
            (Radical, 0) => !self.flag("degHide"),
            (Nary, 0) => !self.flag("subHide"),
            (Nary, 1) => !self.flag("supHide"),
            _ => arg < self.args.len(),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = self.props.clone();
        m.insert("o".into(), self.kind.code().into());
        match self.kind {
            NodeKind::Delimiter | NodeKind::EqArray => {
                let list = self.args.iter().map(Seq::to_json).collect();
                m.insert("e".into(), Value::Array(list));
            }
            NodeKind::Matrix => {
                let rows = self
                    .args
                    .chunks(self.cols.max(1))
                    .map(|r| Value::Array(r.iter().map(Seq::to_json).collect()))
                    .collect();
                m.insert("mr".into(), Value::Array(rows));
            }
            kind => {
                for (key, seq) in kind.arg_keys().iter().zip(&self.args) {
                    // Un argument masqué et vide est une valeur par défaut : omis.
                    let hidden = (*key == "deg" && self.flag("degHide"))
                        || (kind == NodeKind::Nary && self.flag(&format!("{key}Hide")));
                    if !(hidden && seq.0.is_empty()) {
                        m.insert((*key).into(), seq.to_json());
                    }
                }
            }
        }
        Value::Object(m)
    }

    fn from_object(kind: NodeKind, mut m: Map<String, Value>) -> Result<MathNode, String> {
        m.remove("o");
        let mut cols = 0;
        let list = |v: Option<Value>| -> Vec<Value> {
            match v {
                Some(Value::Array(a)) => a,
                _ => Vec::new(),
            }
        };
        let args = match kind {
            NodeKind::Delimiter | NodeKind::EqArray => list(m.remove("e"))
                .iter()
                .map(Seq::from_json)
                .collect::<Result<Vec<_>, _>>()?,
            NodeKind::Matrix => {
                let rows: Vec<Vec<Value>> = list(m.remove("mr"))
                    .into_iter()
                    .map(|r| list(Some(r)))
                    .collect();
                cols = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
                let mut cells = Vec::new();
                for row in rows {
                    for i in 0..cols {
                        cells.push(match row.get(i) {
                            Some(c) => Seq::from_json(c)?,
                            None => Seq::default(),
                        });
                    }
                }
                cells
            }
            kind => kind
                .arg_keys()
                .iter()
                .map(|k| {
                    m.remove(*k)
                        .map_or(Ok(Seq::default()), |v| Seq::from_json(&v))
                })
                .collect::<Result<Vec<_>, _>>()?,
        };
        Ok(MathNode {
            kind,
            args,
            cols,
            props: m,
        })
    }
}

impl MathItem {
    fn len(&self) -> usize {
        match self {
            MathItem::Run { text, .. } => text.chars().count(),
            _ => 1,
        }
    }
}

impl Seq {
    pub fn text(s: &str) -> Seq {
        let mut seq = Seq::default();
        seq.insert_text(0, s);
        seq
    }

    /// Nombre de positions : caractères et nœuds.
    pub fn len(&self) -> usize {
        self.0.iter().map(MathItem::len).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Coupe les suites de caractères pour qu'un élément commence à `offset`, et rend son index.
    fn split(&mut self, offset: usize) -> usize {
        let mut at = 0;
        for i in 0..self.0.len() {
            if at == offset {
                return i;
            }
            let len = self.0[i].len();
            if offset < at + len {
                if let MathItem::Run { text, marks } = &mut self.0[i] {
                    let byte = text
                        .char_indices()
                        .nth(offset - at)
                        .map_or(text.len(), |c| c.0);
                    let right = text.split_off(byte);
                    let marks = marks.clone();
                    self.0.insert(i + 1, MathItem::Run { text: right, marks });
                }
                return i + 1;
            }
            at += len;
        }
        self.0.len()
    }

    /// Fusionne les suites voisines de mêmes marques et retire les vides.
    pub fn normalize(&mut self) {
        let mut out: Vec<MathItem> = Vec::with_capacity(self.0.len());
        for item in self.0.drain(..) {
            match item {
                MathItem::Run { text, .. } if text.is_empty() => {}
                MathItem::Run { text, marks } => match out.last_mut() {
                    Some(MathItem::Run { text: t, marks: m }) if *m == marks => t.push_str(&text),
                    _ => out.push(MathItem::Run { text, marks }),
                },
                other => out.push(other),
            }
        }
        self.0 = out;
    }

    /// Élément à la position `offset` : le caractère ou le nœud qui commence là.
    pub fn at(&self, offset: usize) -> Option<(Option<char>, Option<&MathNode>)> {
        let mut at = 0;
        for item in &self.0 {
            let len = item.len();
            if offset < at + len {
                return Some(match item {
                    MathItem::Run { text, .. } => (text.chars().nth(offset - at), None),
                    MathItem::Node(n) => (None, Some(n)),
                    MathItem::Unknown(_) => (None, None),
                });
            }
            at += len;
        }
        None
    }

    pub fn node_at(&self, offset: usize) -> Option<&MathNode> {
        self.at(offset).and_then(|x| x.1)
    }
    pub fn node_at_mut(&mut self, offset: usize) -> Option<&mut MathNode> {
        let mut at = 0;
        for item in &mut self.0 {
            let len = item.len();
            if offset < at + len {
                return match item {
                    MathItem::Node(n) => Some(n),
                    _ => None,
                };
            }
            at += len;
        }
        None
    }

    /// Insère des caractères en prenant les marques de la suite qui précède.
    pub fn insert_text(&mut self, offset: usize, s: &str) {
        let i = self.split(offset);
        let marks = match i.checked_sub(1).and_then(|p| self.0.get(p)) {
            Some(MathItem::Run { marks, .. }) => marks.clone(),
            _ => Map::new(),
        };
        self.0.insert(
            i,
            MathItem::Run {
                text: s.into(),
                marks,
            },
        );
        self.normalize();
    }

    pub fn insert(&mut self, offset: usize, items: Vec<MathItem>) {
        let i = self.split(offset);
        self.0.splice(i..i, items);
        self.normalize();
    }

    /// Retire les positions `from..to` et les rend.
    pub fn remove(&mut self, from: usize, to: usize) -> Vec<MathItem> {
        let a = self.split(from);
        let b = self.split(to.max(from));
        let out = self.0.drain(a..b).collect();
        self.normalize();
        out
    }

    /// Caractères de la séquence, nœuds remplacés par U+FFFC.
    pub fn plain(&self) -> String {
        let mut s = String::new();
        for item in &self.0 {
            match item {
                MathItem::Run { text, .. } => s.push_str(text),
                _ => s.push('\u{FFFC}'),
            }
        }
        s
    }

    pub fn to_json(&self) -> Value {
        Value::Array(
            self.0
                .iter()
                .map(|item| match item {
                    MathItem::Run { text, marks } if marks.is_empty() => text.clone().into(),
                    MathItem::Run { text, marks } => {
                        Value::Array(vec![text.clone().into(), Value::Object(marks.clone())])
                    }
                    MathItem::Node(n) => n.to_json(),
                    MathItem::Unknown(v) => v.clone(),
                })
                .collect(),
        )
    }

    pub fn from_json(v: &Value) -> Result<Seq, String> {
        let list = v.as_array().ok_or("une séquence de maths est un tableau")?;
        let mut items = Vec::with_capacity(list.len());
        for x in list {
            items.push(match x {
                Value::String(s) => MathItem::Run {
                    text: s.clone(),
                    marks: Map::new(),
                },
                Value::Array(a) => match a.as_slice() {
                    [Value::String(s), Value::Object(m)] => MathItem::Run {
                        text: s.clone(),
                        marks: m.clone(),
                    },
                    _ => return Err("segment de maths invalide".into()),
                },
                Value::Object(m) => match m
                    .get("o")
                    .and_then(Value::as_str)
                    .and_then(NodeKind::from_code)
                {
                    Some(kind) => MathItem::Node(MathNode::from_object(kind, m.clone())?),
                    None => MathItem::Unknown(x.clone()),
                },
                _ => return Err("élément de maths invalide".into()),
            });
        }
        let mut seq = Seq(items);
        seq.normalize();
        Ok(seq)
    }
}

impl serde::Serialize for Seq {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.to_json().serialize(s)
    }
}
impl<'de> serde::Deserialize<'de> for Seq {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Seq, D::Error> {
        let v = Value::deserialize(d)?;
        Seq::from_json(&v).map_err(serde::de::Error::custom)
    }
}
