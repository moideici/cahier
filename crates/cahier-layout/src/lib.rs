//! Mise en page et tramage des pages.
//!
//! **Contrat** (`docs/contrats.md`) : les noms et signatures publics d'ici sont utilisés par
//! `cahier-app`. Longueurs en points, origine en haut à gauche de la page, y vers le bas.
//!
//! Chaîne : `text` met les paragraphes en lignes (Parley), `flow` fait des blocs une suite de
//! bandes insécables, `paginate` les répartit en pages, `query` répond au curseur et à la
//! souris, `render` trame.

mod flow;
pub mod fonts;
mod frame;
mod images;
pub mod numbering;
mod paginate;
pub mod pdf;
mod query;
pub mod render;
mod strip;
mod text;

use std::collections::HashMap;
use std::sync::Arc;

use cahier_core::position::Root;
use cahier_core::styles::StyleSheet;
use cahier_core::{Document, Pos};
use cahier_math::MathFont;
use vello_cpu::Pixmap;
pub use vello_cpu::kurbo::BezPath;
pub use vello_cpu::peniko::FontData;

pub use flow::{TABLE_BANDS, TABLE_HEADER};
pub use query::{LineBox, Zone};
pub use text::PlacedMath;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// `[r, v, b, a]`.
pub type Color = [u8; 4];

/// Ce qu'il y a à dessiner sur une page, dans l'ordre.
#[derive(Clone)]
pub enum DisplayItem {
    Glyphs {
        font: FontData,
        size: f32,
        color: Color,
        /// Coordonnées des polices variables.
        coords: Vec<i16>,
        /// Penchant d'un italique de synthèse, en degrés.
        skew: Option<f32>,
        /// Numéro du glyphe et origine sur la ligne de base.
        glyphs: Vec<(u32, f32, f32)>,
    },
    Rect {
        rect: Rect,
        color: Color,
    },
    Line {
        from: (f32, f32),
        to: (f32, f32),
        width: f32,
        color: Color,
        /// Longueurs plein puis vide.
        dash: Option<(f32, f32)>,
    },
    /// Forme quelconque (formes insérées, soulignement ondulé, marques).
    Path {
        path: BezPath,
        fill: Option<Color>,
        /// Couleur et épaisseur.
        stroke: Option<(Color, f32)>,
    },
    /// Entrée `media/…` du document ; les pixels sont dans [`Page::images`].
    Image {
        src: String,
        /// Cadre avant rotation.
        rect: Rect,
        look: Look,
    },
}

/// Ce qui change l'aspect d'une image sans changer ses pixels, et à qui elle est.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    /// Degrés, dans le sens des aiguilles d'une montre.
    pub rot: f32,
    /// Part rognée à gauche, en haut, à droite, en bas.
    pub crop: [f32; 4],
    /// Bloc et position en ligne ; bloc vide tant que la mise en page ne l'a pas posée.
    pub key: Option<(String, Option<usize>)>,
}

impl Look {
    pub fn of(img: &cahier_core::model::Image, offset: Option<usize>) -> Look {
        let mut crop = [0.0; 4];
        if let Some(c) = img.crop.as_ref().and_then(|c| c.as_array()) {
            for (out, v) in crop.iter_mut().zip(c) {
                *out = (v.as_f64().unwrap_or(0.0) as f32).clamp(0.0, 0.95);
            }
        }
        Look {
            rot: img
                .extra
                .get("rot")
                .and_then(serde_json::Value::as_f64)
                .map_or(0.0, |r| (r as f32).rem_euclid(360.0)),
            crop,
            key: Some((String::new(), offset)),
        }
    }
}

/// Encombrement d'un cadre `w` × `h` tourné de `deg` degrés.
pub fn rotated_size(w: f32, h: f32, deg: f32) -> (f32, f32) {
    if deg == 0.0 {
        return (w, h);
    }
    let (s, c) = deg.to_radians().sin_cos();
    let (s, c) = (s.abs(), c.abs());
    (w * c + h * s, w * s + h * c)
}

/// Une image posée, que l'on peut saisir à la souris.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedImage {
    pub block: String,
    pub offset: Option<usize>,
    pub page: usize,
    pub rect: Rect,
    pub rot: f32,
    pub crop: [f32; 4],
    pub src: String,
}

impl DisplayItem {
    /// Le même élément, décalé.
    pub fn moved(&self, dx: f32, dy: f32) -> DisplayItem {
        let mut out = self.clone();
        match &mut out {
            DisplayItem::Glyphs { glyphs, .. } => {
                for g in glyphs {
                    g.1 += dx;
                    g.2 += dy;
                }
            }
            DisplayItem::Rect { rect, .. } | DisplayItem::Image { rect, .. } => {
                rect.x += dx;
                rect.y += dy;
            }
            DisplayItem::Line { from, to, .. } => {
                (from.0, from.1) = (from.0 + dx, from.1 + dy);
                (to.0, to.1) = (to.0 + dx, to.1 + dy);
            }
            DisplayItem::Path { path, .. } => path.apply_affine(
                vello_cpu::kurbo::Affine::translate((f64::from(dx), f64::from(dy))),
            ),
        }
        out
    }

    /// Estompé : le corps pendant qu'on écrit dans l'en-tête ou le pied.
    fn fade(&mut self) {
        let dim = |c: &mut Color| c[3] /= 3;
        match self {
            DisplayItem::Glyphs { color, .. }
            | DisplayItem::Rect { color, .. }
            | DisplayItem::Line { color, .. } => dim(color),
            DisplayItem::Path { fill, stroke, .. } => {
                if let Some(c) = fill {
                    dim(c);
                }
                if let Some((c, _)) = stroke {
                    dim(c);
                }
            }
            DisplayItem::Image { .. } => {}
        }
    }
}

#[derive(Clone)]
pub struct Page {
    pub width: f32,
    pub height: f32,
    pub section: usize,
    pub items: Vec<DisplayItem>,
    /// Couleur de page (jeton `page` du thème, sinon blanc).
    pub background: Color,
    /// Haut et bas de la zone de texte : un double clic au-delà vise l'en-tête ou le pied.
    pub body: (f32, f32),
    pub images: HashMap<String, Arc<Pixmap>>,
}

impl Default for Page {
    fn default() -> Self {
        Page {
            width: 0.0,
            height: 0.0,
            section: 0,
            items: Vec::new(),
            background: [255; 4],
            body: (0.0, 0.0),
            images: HashMap::new(),
        }
    }
}

/// Trait du curseur.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caret {
    pub page: usize,
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    /// « Afficher tout » : marques de paragraphe, espaces, sauts.
    pub show_marks: bool,
    /// Surligne le texte commenté (à l’écran seulement).
    pub show_comments: bool,
    /// Curseur : l'équation qui le contient montre ses cases vides ; le corps est grisé quand il
    /// est dans un en-tête ou un pied.
    pub focus: Option<Pos>,
}

/// Le document mis en page. Les requêtes de géométrie portent sur cet état.
#[derive(Clone, Default)]
pub struct DocLayout {
    pub pages: Vec<Page>,
    /// Les images, dans l'ordre du dessin.
    pub images: Vec<PlacedImage>,
    /// Toutes les lignes posées.
    pub lines: Vec<LineBox>,
    /// Blocs feuilles dans l'ordre de lecture (corps, puis en-têtes et pieds).
    order: Vec<String>,
    /// Le curseur est dans un en-tête ou un pied.
    in_margin: bool,
}

/// Moteur de mise en page : garde les polices et les caches d'une frappe à l'autre.
pub struct LayoutEngine {
    pub fonts: parley::FontContext,
    pub math: MathFont,
    context: parley::LayoutContext<u32>,
    math_data: FontData,
    cache: flow::ParaCache,
    styles: StyleSheet,
    images: HashMap<String, Arc<Pixmap>>,
    toc_pages: HashMap<String, usize>,
    page_count: usize,
}

impl Default for LayoutEngine {
    fn default() -> Self {
        LayoutEngine::new(MathFont::system())
    }
}

fn math_data(math: &MathFont) -> FontData {
    let (data, index): (Arc<Vec<u8>>, u32) = math.data();
    FontData::new(vello_cpu::peniko::Blob::new(data), index)
}

fn today() -> String {
    let iso = cahier_core::format::now_iso();
    match (iso.get(0..4), iso.get(5..7), iso.get(8..10)) {
        (Some(y), Some(m), Some(d)) => format!("{d}/{m}/{y}"),
        _ => iso,
    }
}

impl LayoutEngine {
    pub fn new(math: MathFont) -> Self {
        LayoutEngine {
            fonts: fonts::context(),
            context: parley::LayoutContext::new(),
            math_data: math_data(&math),
            math,
            cache: HashMap::new(),
            styles: StyleSheet::default(),
            images: HashMap::new(),
            toc_pages: HashMap::new(),
            page_count: 1,
        }
    }

    /// La police de maths prête à dessiner.
    pub fn math_font_data(&self) -> FontData {
        self.math_data.clone()
    }

    pub fn layout(&mut self, doc: &Document, options: &Options) -> DocLayout {
        if self.styles != doc.styles {
            self.cache.clear();
            self.styles = doc.styles.clone();
        }
        for (name, data) in &doc.media {
            if !self.images.contains_key(name)
                && let Some(pix) = images::decode(data)
            {
                self.images.insert(name.clone(), pix);
            }
        }
        let numbers = numbering::number(doc);
        let background = doc
            .styles
            .color("@page")
            .map_or([255; 4], |[r, g, b]| [r, g, b, 255]);
        // Le curseur est-il dans un en-tête ou un pied ?
        let dim_body = options.focus.as_ref().is_some_and(|f| {
            doc.path(&f.block)
                .is_some_and(|p| matches!(p.root, Root::Header(_) | Root::Footer(_)))
        });
        let mut out = DocLayout {
            in_margin: dim_body,
            ..Default::default()
        };
        // Le sommaire et le champ « pages » dépendent du résultat : au plus deux passes de plus.
        for _ in 0..3 {
            out.lines.clear();
            let mut flow = flow::Flow {
                shaper: text::Shaper {
                    fonts: &mut self.fonts,
                    cx: &mut self.context,
                    math: &self.math,
                    math_data: &self.math_data,
                    sheet: &doc.styles,
                    notes: &numbers.notes,
                },
                doc,
                numbers: &numbers,
                cache: &mut self.cache,
                toc_pages: &self.toc_pages,
                date: today(),
                show_marks: options.show_marks,
                dim_body,
                frames: 0,
            };
            out.pages = paginate::paginate(&mut flow, self.page_count, background, &mut out.lines);
            flow.retain_cache();
            let toc_pages: HashMap<String, usize> = numbers
                .headings
                .iter()
                .filter_map(|h| {
                    let line = out.lines.iter().find(|l| l.block == h.id)?;
                    Some((h.id.clone(), line.page + 1))
                })
                .collect();
            let has_toc = doc
                .leaves()
                .iter()
                .any(|b| matches!(b.kind, cahier_core::BlockKind::Toc { .. }));
            let stable =
                self.page_count == out.pages.len() && (!has_toc || self.toc_pages == toc_pages);
            self.page_count = out.pages.len();
            self.toc_pages = toc_pages;
            if stable {
                break;
            }
        }
        out.order = doc.leaves().iter().map(|b| b.id.clone()).collect();
        for s in &doc.sections {
            for hf in [&s.header, &s.footer].into_iter().flatten() {
                out.order.extend(hf.blocks.iter().map(|b| b.id.clone()));
            }
        }
        for (number, page) in out.pages.iter().enumerate() {
            for item in &page.items {
                if let DisplayItem::Image { src, rect, look } = item
                    && let Some((block, offset)) = &look.key
                    && !block.is_empty()
                {
                    out.images.push(PlacedImage {
                        block: block.clone(),
                        offset: *offset,
                        page: number,
                        rect: *rect,
                        rot: look.rot,
                        crop: look.crop,
                        src: src.clone(),
                    });
                }
            }
        }
        self.decorate(&mut out, options);
        if options.show_comments {
            mark_comments(doc, &mut out);
        }
        out
    }

    /// Ce qui dépend du curseur et des pixels : images, cases vides, corps estompé.
    fn decorate(&self, out: &mut DocLayout, options: &Options) {
        for page in &mut out.pages {
            if out.in_margin {
                // Repères pointillés : on écrit hors de la zone de texte.
                for y in [page.body.0, page.body.1] {
                    page.items.push(DisplayItem::Line {
                        from: (0.0, y),
                        to: (page.width, y),
                        width: 0.6,
                        color: text::MARK,
                        dash: Some((3.0, 3.0)),
                    });
                }
            }
            let mut missing = Vec::new();
            for item in &page.items {
                if let DisplayItem::Image { src, rect, .. } = item {
                    match self.images.get(src) {
                        Some(pix) => {
                            page.images.insert(src.clone(), pix.clone());
                        }
                        None => missing.push(*rect),
                    }
                }
            }
            // Image illisible (JPEG compris) : un cadre barré à sa place.
            for r in missing {
                let color = [0x8A, 0x93, 0xA3, 255];
                let corners = [
                    (r.x, r.y),
                    (r.x + r.w, r.y),
                    (r.x + r.w, r.y + r.h),
                    (r.x, r.y + r.h),
                ];
                for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0), (0, 2), (1, 3)] {
                    page.items.push(DisplayItem::Line {
                        from: corners[a],
                        to: corners[b],
                        width: 0.6,
                        color,
                        dash: None,
                    });
                }
            }
        }
        // Cases vides de l'équation où l'on écrit.
        let Some(focus) = options.focus.as_ref().filter(|f| f.math.is_some()) else {
            return;
        };
        for l in &out.lines {
            if l.block != focus.block {
                continue;
            }
            let Some(m) = l.math.iter().find(|m| m.offset == focus.offset) else {
                continue;
            };
            let Some(page) = out.pages.get_mut(l.page) else {
                continue;
            };
            for (_, r) in &m.bx.placeholders {
                let (x0, y0) = (m.x + r.x, m.baseline + r.y);
                let (x1, y1) = (x0 + r.w, y0 + r.h);
                for (from, to) in [
                    ((x0, y0), (x1, y0)),
                    ((x1, y0), (x1, y1)),
                    ((x1, y1), (x0, y1)),
                    ((x0, y1), (x0, y0)),
                ] {
                    page.items.push(DisplayItem::Line {
                        from,
                        to,
                        width: 0.5,
                        color: text::MARK,
                        dash: Some((1.2, 1.0)),
                    });
                }
            }
        }
    }
}

/// Voile rose sur chaque passage commenté ; un commentaire sans passage marque le début du bloc.
fn mark_comments(doc: &Document, out: &mut DocLayout) {
    const VEIL: Color = [0xE8, 0x3E, 0x8C, 45];
    let Some(list) = doc
        .annotations
        .as_ref()
        .and_then(|a| a["comments"].as_array())
    else {
        return;
    };
    for c in list {
        let (Some(id), quote) = (c["block"].as_str(), c["quote"].as_str().unwrap_or("")) else {
            continue;
        };
        let Some(content) = doc.block(id).and_then(|b| b.content()) else {
            continue;
        };
        let plain = cahier_core::inline::plain(content);
        let from = plain
            .find(quote)
            .map_or(0, |byte| plain[..byte].chars().count());
        let selection = cahier_core::Selection {
            anchor: Pos::new(id, from),
            focus: Pos::new(id, from + quote.chars().count()),
        };
        let mut rects = out.selection(&selection);
        if quote.is_empty()
            && let Some(caret) = out.caret(&selection.anchor)
        {
            let rect = Rect {
                x: caret.x,
                y: caret.top,
                w: 3.0,
                h: caret.bottom - caret.top,
            };
            rects.push((caret.page, rect));
        }
        for (page, rect) in rects {
            if let Some(p) = out.pages.get_mut(page) {
                p.items.push(DisplayItem::Rect { rect, color: VEIL });
            }
        }
    }
}
