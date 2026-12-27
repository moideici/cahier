//! Modèle du document (`docs/format.md`). Les champs inconnus sont conservés (`extra`).
//!
//! Les blocs sont partagés (`Arc`) : une copie du document ne coûte presque rien, ce qui sert à
//! l'annulation ; la mise en page peut reconnaître un bloc inchangé à son adresse.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::inline::{self, Inline};
use crate::math::Seq;
use crate::styles::StyleSheet;

pub type Extra = Map<String, Value>;
pub type Blocks = Vec<Arc<Block>>;

macro_rules! props {
    ($(#[$doc:meta])* $name:ident { $($(#[$fdoc:meta])* $field:ident $(($json:literal))? : $ty:ty,)* }) => {
        $(#[$doc])*
        #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
        pub struct $name {
            $(
                $(#[$fdoc])*
                #[serde($(rename = $json,)? default, skip_serializing_if = "Option::is_none")]
                pub $field: Option<$ty>,
            )*
            #[serde(flatten)]
            pub extra: Extra,
        }

        impl $name {
            /// Applique par-dessus les champs renseignés de `over`.
            pub fn overlay(&mut self, over: &$name) {
                $(if over.$field.is_some() { self.$field.clone_from(&over.$field); })*
                for (k, v) in &over.extra { self.extra.insert(k.clone(), v.clone()); }
            }
            pub fn is_empty(&self) -> bool { *self == $name::default() }
        }
    };
}

props!(
    /// Mise en forme de caractères. `None` : hérité du style.
    Marks {
        b: bool,
        i: bool,
        /// `true` ou un nom de trait (`double`, `wave`, `dotted`…).
        u: Value,
        /// Barré.
        s: bool,
        /// `sup`, `sub` ou `base`.
        va: String,
        font: String,
        size: f64,
        /// `#RRGGBB` ou `@jeton`.
        color: String,
        /// Surlignage.
        hl: String,
        /// Style de caractères.
        style: String,
        link: String,
        lang: String,
        caps: bool,
        small_caps("smallCaps"): bool,
        hidden: bool,
        /// Espacement entre lettres, en points.
        spacing: f64,
    }
);

impl Marks {
    pub fn is_underlined(&self) -> bool {
        match &self.u {
            Some(Value::Bool(b)) => *b,
            Some(Value::String(_)) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Border {
    /// `single`, `dashed`, `dotted`, `double`.
    pub style: String,
    /// Épaisseur en points.
    pub width: f64,
    pub color: String,
    /// Distance entre le trait et le texte, en points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Borders {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<Border>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<Border>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom: Option<Border>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<Border>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LineSpacing {
    /// Multiple de l'interligne simple de la police, comme Word.
    Multiple(f64),
    /// Hauteur exacte en points.
    Exact { exact: f64 },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tab {
    /// Position en points depuis la marge gauche.
    pub pos: f64,
    /// `left`, `center`, `right`, `decimal`.
    pub align: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leader: Option<String>,
}

props!(
    /// Mise en forme de paragraphe. Longueurs en points.
    ParProps {
        /// `left`, `center`, `right`, `justify`, `distribute`.
        align: String,
        indent_left("indentLeft"): f64,
        indent_right("indentRight"): f64,
        indent_first("indentFirst"): f64,
        space_before("spaceBefore"): f64,
        space_after("spaceAfter"): f64,
        line: LineSpacing,
        keep_next("keepNext"): bool,
        keep_lines("keepLines"): bool,
        page_break_before("pageBreakBefore"): bool,
        widow_control("widowControl"): bool,
        tabs: Vec<Tab>,
        border: Borders,
        shading: String,
    }
);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ListRef {
    /// Liste définie dans `styles.lists`.
    pub id: String,
    #[serde(default)]
    pub level: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restart: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub colspan: usize,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub rowspan: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub borders: Option<Borders>,
    #[serde(default)]
    pub blocks: Blocks,
    #[serde(flatten)]
    pub extra: Extra,
}

fn one() -> usize {
    1
}
fn is_one(n: &usize) -> bool {
    *n == 1
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Row {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub header: bool,
    pub cells: Vec<Cell>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Image {
    /// `media/<sha256>.<ext>`.
    pub src: String,
    pub width: f64,
    pub height: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<Value>,
    /// `{"wrap":"behind","x":…,"y":…}` ; dans un en-tête, coordonnées de la page en points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub float: Option<Value>,
    /// Segments de la légende.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<Value>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BlockKind {
    Paragraph {
        content: Vec<Inline>,
    },
    /// Équation hors texte.
    Math {
        m: Seq,
        jc: Option<String>,
        number: Option<Value>,
        lin: Option<String>,
    },
    Table {
        cols: Vec<f64>,
        rows: Vec<Row>,
    },
    Image(Image),
    Code {
        language: String,
        text: String,
    },
    Toc {
        levels: u8,
    },
    Break {
        /// `page` ou `column`.
        kind: String,
    },
    /// `callout`, `component` ou type inconnu : conservé tel quel dans `Block::extra`.
    Other {
        t: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub id: String,
    pub style: Option<String>,
    pub par: ParProps,
    pub list: Option<ListRef>,
    pub kind: BlockKind,
    pub extra: Extra,
}

impl Block {
    pub fn new(kind: BlockKind) -> Block {
        Block {
            id: crate::id::new('b'),
            style: None,
            par: ParProps::default(),
            list: None,
            kind,
            extra: Extra::new(),
        }
    }
    pub fn paragraph(style: &str, content: Vec<Inline>) -> Block {
        let mut b = Block::new(BlockKind::Paragraph { content });
        b.style = Some(style.into());
        b
    }

    pub fn content(&self) -> Option<&Vec<Inline>> {
        match &self.kind {
            BlockKind::Paragraph { content } => Some(content),
            _ => None,
        }
    }
    pub fn content_mut(&mut self) -> Option<&mut Vec<Inline>> {
        match &mut self.kind {
            BlockKind::Paragraph { content } => Some(content),
            _ => None,
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = self.extra.clone();
        let mut put = |k: &str, v: Value| {
            m.insert(k.into(), v);
        };
        put("id", self.id.clone().into());
        if let Some(s) = &self.style {
            put("style", s.clone().into());
        }
        if !self.par.is_empty() {
            put("par", serde_json::to_value(&self.par).unwrap_or_default());
        }
        if let Some(l) = &self.list {
            put("list", serde_json::to_value(l).unwrap_or_default());
        }
        let t = match &self.kind {
            BlockKind::Paragraph { content } => {
                put("c", inline::to_json(content));
                "p"
            }
            BlockKind::Math { m, jc, number, lin } => {
                put("m", m.to_json());
                if let Some(x) = jc {
                    put("jc", x.clone().into());
                }
                if let Some(x) = number {
                    put("number", x.clone());
                }
                if let Some(x) = lin {
                    put("lin", x.clone().into());
                }
                "math"
            }
            BlockKind::Table { cols, rows } => {
                put("cols", cols.iter().map(|c| crate::json::num(*c)).collect());
                put("rows", serde_json::to_value(rows).unwrap_or_default());
                "table"
            }
            BlockKind::Image(img) => {
                if let Value::Object(o) = serde_json::to_value(img).unwrap_or_default() {
                    for (k, v) in o {
                        put(&k, v);
                    }
                }
                "image"
            }
            BlockKind::Code { language, text } => {
                put("language", language.clone().into());
                put("text", text.clone().into());
                "code"
            }
            BlockKind::Toc { levels } => {
                put("levels", (*levels).into());
                "toc"
            }
            BlockKind::Break { kind } => {
                put("kind", kind.clone().into());
                "break"
            }
            BlockKind::Other { t } => t,
        };
        m.insert("t".into(), t.into());
        Value::Object(m)
    }

    pub fn from_json(v: Value) -> Result<Block, String> {
        let Value::Object(mut m) = v else {
            return Err("un bloc est un objet".into());
        };
        fn take<T: serde::de::DeserializeOwned>(
            m: &mut Extra,
            k: &str,
        ) -> Result<Option<T>, String> {
            m.remove(k)
                .map(|v| serde_json::from_value(v).map_err(|e| format!("champ « {k} » : {e}")))
                .transpose()
        }
        let id: String = take(&mut m, "id")?.ok_or("bloc sans identifiant")?;
        let t: String = take(&mut m, "t")?.ok_or("bloc sans type")?;
        let style = take(&mut m, "style")?;
        let par = take(&mut m, "par")?.unwrap_or_default();
        let list = take(&mut m, "list")?;
        let kind = match t.as_str() {
            "p" => BlockKind::Paragraph {
                content: match m.remove("c") {
                    Some(c) => inline::from_json(&c)?,
                    None => Vec::new(),
                },
            },
            "math" => BlockKind::Math {
                m: take(&mut m, "m")?.unwrap_or_default(),
                jc: take(&mut m, "jc")?,
                number: m.remove("number"),
                lin: take(&mut m, "lin")?,
            },
            "table" => BlockKind::Table {
                cols: take(&mut m, "cols")?.unwrap_or_default(),
                rows: take(&mut m, "rows")?.unwrap_or_default(),
            },
            "image" => {
                let img = serde_json::from_value(Value::Object(std::mem::take(&mut m)))
                    .map_err(|e| format!("image : {e}"))?;
                BlockKind::Image(img)
            }
            "code" => BlockKind::Code {
                language: take(&mut m, "language")?.unwrap_or_default(),
                text: take(&mut m, "text")?.unwrap_or_default(),
            },
            "toc" => BlockKind::Toc {
                levels: take(&mut m, "levels")?.unwrap_or(3),
            },
            "break" => BlockKind::Break {
                kind: take(&mut m, "kind")?.unwrap_or_else(|| "page".into()),
            },
            _ => BlockKind::Other { t },
        };
        Ok(Block {
            id,
            style,
            par,
            list,
            kind,
            extra: m,
        })
    }
}

impl Serialize for Block {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.to_json().serialize(s)
    }
}
impl<'de> Deserialize<'de> for Block {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Block, D::Error> {
        Block::from_json(Value::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Columns {
    pub count: u8,
    pub gap: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageSetup {
    /// `A4`, `A5`, `letter` ou `[largeur,hauteur]`.
    pub size: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<String>,
    /// Haut, droite, bas, gauche, en points.
    pub margins: [f64; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<Columns>,
    /// Distance du haut de la page à l'en-tête (35,4 pt par défaut).
    #[serde(
        rename = "headerDistance",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub header_distance: Option<f64>,
    #[serde(
        rename = "footerDistance",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub footer_distance: Option<f64>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// Distance par défaut des en-tête et pied (708 twips, celle du gabarit).
pub const HEADER_DISTANCE: f64 = 35.4;

impl Default for PageSetup {
    /// La page du gabarit : A4, marges de 2,16 cm (1224 twips).
    fn default() -> PageSetup {
        PageSetup {
            size: "A4".into(),
            orientation: None,
            margins: [61.2; 4],
            columns: None,
            header_distance: None,
            footer_distance: None,
            extra: Extra::new(),
        }
    }
}

impl PageSetup {
    /// Largeur et hauteur de la page en points, orientation comprise.
    pub fn size_pt(&self) -> (f64, f64) {
        let (w, h) = match self.size.as_str() {
            Some("A5") => (419.55, 595.3),
            Some("letter") => (612.0, 792.0),
            Some(_) => (595.3, 841.9),
            None => (
                self.size[0].as_f64().unwrap_or(595.3),
                self.size[1].as_f64().unwrap_or(841.9),
            ),
        };
        if self.orientation.as_deref() == Some("landscape") {
            (w.max(h), w.min(h))
        } else {
            (w, h)
        }
    }
    /// Largeur de la zone de texte.
    pub fn text_width(&self) -> f64 {
        (self.size_pt().0 - self.margins[1] - self.margins[3]).max(36.0)
    }
}

/// En-tête ou pied de page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HeaderFooter {
    #[serde(default)]
    pub blocks: Blocks,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub id: String,
    #[serde(default)]
    pub page: PageSetup,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<HeaderFooter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer: Option<HeaderFooter>,
    pub blocks: Blocks,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Section {
    pub fn new(blocks: Vec<Block>) -> Section {
        Section {
            id: crate::id::new('s'),
            page: PageSetup::default(),
            header: None,
            footer: None,
            blocks: blocks.into_iter().map(Arc::new).collect(),
            extra: Extra::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub lang: String,
    #[serde(default)]
    pub created: String,
    #[serde(default)]
    pub modified: String,
    /// `format`, `version`, `requires`, `entries` et champs inconnus.
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub manifest: Manifest,
    pub sections: Vec<Section>,
    /// `{"f_…":{"kind":"foot"|"end","blocks":[…]}}`.
    pub notes: Extra,
    pub styles: StyleSheet,
    /// `annotations.json`, tel quel.
    pub annotations: Option<Value>,
    /// Entrées `media/…`, par nom d'entrée.
    pub media: BTreeMap<String, Arc<[u8]>>,
    /// Autres entrées de l'archive, conservées.
    pub other: BTreeMap<String, Arc<[u8]>>,
}

impl Document {
    /// Ajoute une image et rend son nom d'entrée (`media/<sha256>.<ext>`).
    pub fn add_media(&mut self, data: Vec<u8>, ext: &str) -> String {
        let ext: String = ext
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(8)
            .collect();
        let name = format!(
            "media/{}.{}",
            crate::format::sha256_hex(&data),
            ext.to_lowercase()
        );
        self.media
            .entry(name.clone())
            .or_insert_with(|| data.into());
        name
    }
}
