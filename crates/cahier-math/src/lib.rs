//! Maths : mise en page des équations et saisie « comme Word ».
//!
//! **Contrat** (`docs/contrats.md`) : les noms et signatures publics d'ici sont utilisés par
//! `cahier-layout` et `cahier-app`. Le reste du crate est libre.
//!
//! Repère d'une équation : origine à gauche sur la ligne de base, **x vers la droite, y vers le
//! bas** (un numérateur a des y négatifs), longueurs en points.
//!
//! Modules : `parse` (UnicodeMath), `linear` (retour au linéaire), `input` (frappe), `structure`
//! et [`keys`] (Entrée, Tab, Retour arrière), [`gallery`] (ruban), `engine` (rendu).
//! Les comportements de Word incertains sont listés dans [`word`].

pub mod emoji;
mod engine;
pub mod gallery;
mod input;
pub mod keys;
mod linear;
mod parse;
mod structure;
mod tables;
mod token;
pub mod word;

pub use linear::linear;
pub use parse::parse_linear;
pub use tables::{autocorrect, functions, replacement};

use std::collections::HashMap;
use std::sync::Arc;

use cahier_core::MathKey;
use cahier_core::{MathAssist, MathItem, MathNode, MathPos, MathStep, NodeKind, Seq};
use serde_json::Value;

/// Police de secours, libre (OFL, voir `assets/OFL-STIX.txt`).
const STIX: &[u8] = include_bytes!("../assets/STIXTwoMath-Regular.ttf");
const CAMBRIA: &str = r"C:\Windows\Fonts\cambria.ttc";

/// Police de maths chargée. Cambria Math se lit sur place : jamais copiée.
#[derive(Clone)]
pub struct MathFont {
    data: Arc<Vec<u8>>,
    index: u32,
    pub is_cambria: bool,
}

impl MathFont {
    pub fn system() -> MathFont {
        std::fs::read(CAMBRIA)
            .ok()
            .and_then(|d| MathFont::from_bytes(d, true))
            .unwrap_or_else(MathFont::stix)
    }
    pub fn stix() -> MathFont {
        MathFont::from_bytes(STIX.to_vec(), false).expect("STIX a une table MATH")
    }
    fn from_bytes(data: Vec<u8>, is_cambria: bool) -> Option<MathFont> {
        let count = ttf_parser::fonts_in_collection(&data).unwrap_or(1);
        let index = (0..count).find(|&i| {
            ttf_parser::Face::parse(&data, i).is_ok_and(|f| f.tables().math.is_some())
        })?;
        Some(MathFont {
            data: Arc::new(data),
            index,
            is_cambria,
        })
    }
    /// Octets et index dans la collection : de quoi dessiner les glyphes par leur numéro.
    pub fn data(&self) -> (Arc<Vec<u8>>, u32) {
        (self.data.clone(), self.index)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Item {
    /// Glyphe `glyph` de la police de maths, à l'origine (`x`, `y`), corps `size`.
    Glyph {
        glyph: u16,
        x: f32,
        y: f32,
        size: f32,
    },
    /// Glyphe de la police d'emojis ([`emoji::font`]), à l'origine (`x`, `y`), corps `size`.
    Emoji {
        glyph: u16,
        x: f32,
        y: f32,
        size: f32,
    },
    /// Trait plein (barre de fraction, de racine).
    Rule(Rect),
    /// Couleur de ce qui suit (marque `color` d'un caractère) ; `None` : celle du texte.
    Paint(Option<[u8; 3]>),
}

/// Une position de curseur et le trait qui la montre.
#[derive(Clone, Debug, PartialEq)]
pub struct CaretStop {
    pub pos: MathPos,
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
}

/// Une équation mise en page.
#[derive(Clone, Debug, Default)]
pub struct MathBox {
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
    pub items: Vec<Item>,
    /// Toutes les positions du curseur, dans l'ordre de lecture (celui de `MathPos::next`).
    pub stops: Vec<CaretStop>,
    /// Cases vides à dessiner en pointillé quand le curseur est dans l'équation.
    pub placeholders: Vec<(MathPos, Rect)>,
    /// L'équation mise en page : le haut et le bas en dépendent.
    tree: Seq,
}

impl MathBox {
    pub fn caret(&self, pos: &MathPos) -> Option<&CaretStop> {
        self.stops.iter().find(|s| s.pos == *pos)
    }

    /// Position la plus proche d'un point (clic). À égalité, la plus profonde (le trait le plus
    /// court).
    pub fn hit(&self, x: f32, y: f32) -> MathPos {
        let distance = |s: &CaretStop| {
            let dy = (s.top - y).max(y - s.bottom).max(0.0);
            (s.x - x).abs() + dy * 4.0 + (s.bottom - s.top) * 0.01
        };
        self.stops
            .iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            .map(|s| s.pos.clone())
            .unwrap_or_default()
    }

    /// Rectangles à surligner entre deux positions. Entre deux séquences, les nœuds de la
    /// séquence commune sont pris en entier (comme `cahier-core`).
    pub fn selection(&self, a: &MathPos, b: &MathPos) -> Vec<Rect> {
        let common = a
            .path
            .iter()
            .zip(&b.path)
            .take_while(|(x, y)| x == y)
            .count();
        let end = |p: &MathPos, after: bool| match p.path.get(common) {
            Some(step) => step.at + usize::from(after),
            None => p.offset,
        };
        let (x, y) = (end(a, false), end(b, true));
        let (from, to) = if a.path == b.path {
            (a.offset.min(b.offset), a.offset.max(b.offset))
        } else {
            (x.min(y).min(end(b, false)), x.max(y).max(end(a, true)))
        };
        let path = a.path[..common].to_vec();
        let inside: Vec<&CaretStop> = self
            .stops
            .iter()
            .filter(|s| s.pos.path == path && (from..=to).contains(&s.pos.offset) && from != to)
            .collect();
        if inside.is_empty() {
            return Vec::new();
        }
        let fold = |f: fn(f32, f32) -> f32, g: fn(&CaretStop) -> f32| {
            inside.iter().map(|s| g(s)).reduce(f).unwrap_or(0.0)
        };
        let (left, right) = (fold(f32::min, |s| s.x), fold(f32::max, |s| s.x));
        let top = fold(f32::min, |s| s.top);
        vec![Rect {
            x: left,
            y: top,
            w: right - left,
            h: fold(f32::max, |s| s.bottom) - top,
        }]
    }

    /// Flèches haut et bas (numérateur vers dénominateur, lignes d'une matrice). `None` : la
    /// flèche sort de l'équation.
    pub fn vertical(&self, from: &MathPos, down: bool) -> Option<MathPos> {
        let x = self.caret(from)?.x;
        (0..from.path.len()).rev().find_map(|depth| {
            let step = from.path[depth];
            let parent = MathPos {
                path: from.path[..depth].to_vec(),
                offset: 0,
            };
            let node = parent.seq(&self.tree)?.node_at(step.at)?;
            let arg = neighbour(node, step.arg, down)?;
            let mut path = parent.path;
            path.push(MathStep { at: step.at, arg });
            self.stops
                .iter()
                .filter(|s| s.pos.path == path)
                .min_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs()))
                .map(|s| s.pos.clone())
        })
    }
}

/// L'argument au-dessus ou au-dessous d'un autre.
fn neighbour(n: &MathNode, arg: usize, down: bool) -> Option<usize> {
    use NodeKind::*;
    let found = match (n.kind, arg, down) {
        (Fraction, 0, true) | (LimLow | LimUpp, 0, true) => Some(1),
        (Fraction, 1, false) => Some(0),
        (LimLow, 1, false) => Some(0),
        (LimUpp, 0, false) => Some(1),
        (LimUpp, 1, true) => Some(0),
        (LimLow | LimUpp, _, _) => None,
        (Sup, 0, false) => Some(1),
        (Sup, 1, true) => Some(0),
        (Sub, 0, true) => Some(1),
        (Sub, 1, false) => Some(0),
        // base 0, indice 1, exposant 2
        (SubSup, 0 | 1, false) => Some(2),
        (SubSup, 0 | 2, true) => Some(1),
        // borne basse 0, borne haute 1, opérande 2
        (Nary, 0 | 2, false) => Some(1),
        (Nary, 1 | 2, true) => Some(0),
        (Radical, 1, false) => Some(0),
        (Radical, 0, true) => Some(1),
        (Matrix, a, false) => a.checked_sub(n.cols.max(1)),
        (Matrix, a, true) => Some(a + n.cols.max(1)),
        (EqArray, a, false) => a.checked_sub(1),
        (EqArray, a, true) => Some(a + 1),
        _ => None,
    }?;
    (found < n.args.len() && n.arg_visible(found)).then_some(found)
}

/// Retrouve dans le JSON les séquences de l'arbre, pour rattacher les repères du moteur.
fn index(s: &Seq, v: &Value, path: &mut Vec<MathStep>, out: &mut HashMap<usize, Vec<MathStep>>) {
    out.insert(v as *const Value as usize, path.clone());
    let Some(list) = v.as_array() else { return };
    let mut at = 0;
    // `Seq::to_json` rend une valeur par élément, dans l'ordre.
    for (item, obj) in s.0.iter().zip(list) {
        match item {
            MathItem::Node(n) => {
                let cols = n.cols.max(1);
                for (arg, child) in n.args.iter().enumerate() {
                    let found = match n.kind {
                        NodeKind::Delimiter | NodeKind::EqArray => obj["e"].get(arg),
                        NodeKind::Matrix => {
                            obj["mr"].get(arg / cols).and_then(|r| r.get(arg % cols))
                        }
                        kind => kind.arg_keys().get(arg).and_then(|k| obj.get(*k)),
                    };
                    if let Some(found) = found {
                        path.push(MathStep { at, arg });
                        index(child, found, path, out);
                        path.pop();
                    }
                }
                at += 1;
            }
            MathItem::Run { text, .. } => at += text.chars().count(),
            MathItem::Unknown(_) => at += 1,
        }
    }
}

/// Met une équation en page. `size` : corps du texte en points ; `display` : hors texte.
pub fn layout(font: &MathFont, m: &Seq, size: f32, display: bool) -> MathBox {
    layout_within(font, m, size, display, f32::INFINITY)
}

/// Comme [`layout`], coupée en lignes quand elle dépasse `max` points.
pub fn layout_within(font: &MathFont, m: &Seq, size: f32, display: bool, max: f32) -> MathBox {
    let Ok(face) = engine::font::Font::parse(&font.data[..]) else {
        return MathBox::default();
    };
    let json = m.to_json();
    let mut paths = HashMap::new();
    index(m, &json, &mut Vec::new(), &mut paths);
    let bx = engine::layout::Engine { font: &face, size }.wrapped(&json, display, max);
    let width = bx.w + bx.ic;

    let mut items = Vec::new();
    let mut placeholders = Vec::new();
    // Position -> abscisse ; séquence -> hauteur commune de son trait.
    let mut xs: HashMap<(usize, usize), f32> = HashMap::new();
    let mut lines: HashMap<usize, (f32, f32)> = HashMap::new();
    for item in &bx.items {
        match *item {
            engine::layout::Item::Glyph { g, x, y, size } => items.push(Item::Glyph {
                glyph: g,
                x,
                y: -y,
                size,
            }),
            engine::layout::Item::Emoji { g, x, y, size } => items.push(Item::Emoji {
                glyph: g,
                x,
                y: -y,
                size,
            }),
            engine::layout::Item::Paint(rgb) => items.push(Item::Paint(rgb)),
            engine::layout::Item::Rule { x, y, w, h } => {
                items.push(Item::Rule(Rect { x, y: -y - h, w, h }));
            }
            engine::layout::Item::Slot { seq, x, y, w, h } => {
                if let Some(path) = paths.get(&seq) {
                    let pos = MathPos {
                        path: path.clone(),
                        offset: 0,
                    };
                    placeholders.push((pos, Rect { x, y: -y - h, w, h }));
                }
            }
            engine::layout::Item::Stop {
                seq,
                offset,
                x,
                y,
                asc,
                desc,
            } => {
                xs.entry((seq, offset)).or_insert(x);
                let line = lines.entry(seq).or_insert((-y - asc, -y + desc));
                line.0 = line.0.min(-y - asc);
                line.1 = line.1.max(-y + desc);
            }
        }
    }
    let (ascent, descent) = (bx.asc.max(size * 0.75), bx.desc.max(size * 0.25));
    let key = |p: &[MathStep]| p.iter().map(|s| (s.at, s.arg)).collect::<Vec<_>>();
    let ids: HashMap<Vec<(usize, usize)>, usize> =
        paths.iter().map(|(id, p)| (key(p), *id)).collect();

    // Une position par pas de `MathPos::next`, à toute profondeur.
    let mut stops: Vec<CaretStop> = Vec::new();
    let mut at = Some(MathPos::root(0));
    while let Some(pos) = at {
        at = pos.next(m);
        let id = ids.get(&key(&pos.path)).copied().unwrap_or(0);
        let x = xs.get(&(id, pos.offset)).copied();
        let (top, bottom) = match lines.get(&id) {
            Some(&l) if !pos.path.is_empty() => l,
            _ => (-ascent, descent),
        };
        // Sans repère (signe d'alignement), la position reste à côté de la précédente.
        let previous = stops.last().map_or(0.0, |s| s.x);
        let x = match x {
            Some(x) => x,
            None if pos.path.is_empty() && pos.offset == m.len() => width,
            None => previous,
        };
        stops.push(CaretStop {
            pos,
            x,
            top,
            bottom,
        });
    }
    MathBox {
        width,
        ascent,
        descent,
        items,
        stops,
        placeholders,
        tree: m.clone(),
    }
}

/// Saisie : correction automatique (`docs/reference-word/math-autocorrect.json`), construction à
/// l'espace, linéaire et professionnel. À brancher avec `Editor::set_math_assist`.
#[derive(Default)]
pub struct Assist;

impl MathAssist for Assist {
    fn after_insert(&mut self, root: &mut Seq, at: &MathPos, typed: &str) -> Option<MathPos> {
        input::after_insert(root, at, typed)
    }
    fn key(&mut self, root: &mut Seq, at: &MathPos, key: MathKey) -> Option<MathPos> {
        keys::apply(root, at, key)
    }
    fn toggle_normal(&mut self, root: &mut Seq, at: &MathPos, to: usize) -> bool {
        keys::flip_normal(root, at, to)
    }
    fn build_up(&mut self, root: &mut Seq) {
        parse::build_up(root);
    }
    fn build_down(&mut self, root: &mut Seq) {
        *root = Seq::text(&linear::linear(root));
    }
    fn parse(&mut self, linear: &str) -> Seq {
        parse_linear(linear)
    }
    fn linear(&self, m: &Seq) -> String {
        linear::linear(m)
    }
}
