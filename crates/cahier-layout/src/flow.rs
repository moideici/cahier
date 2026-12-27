//! Des blocs aux bandes : paragraphes, listes, cadres, tableaux, images, équations, sommaire,
//! formes et zones de texte.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use cahier_core::model::{Blocks, Border, Borders, Image, LineSpacing, Row};
use cahier_core::styles::StyleSheet;
use cahier_core::{Block, BlockKind, Document, Inline, Marks, ParProps};
use serde_json::Value;
use vello_cpu::kurbo::{self, BezPath, Shape as _};

use crate::frame::Frame;
use crate::numbering::Numbers;
use crate::query::{LineBox, Zone};
use crate::strip::{Strip, draw_column, stack};
use crate::text::{self, MARK, Para, ParaInput, PlacedMath, Shaper, TextLine, Wrap, rgba};
use crate::{Color, DisplayItem, Look, Rect, rotated_size};

/// Marges intérieures d'une case (108 twips à gauche et à droite, comme Word).
const CELL_X: f32 = 5.4;
const CELL_Y: f32 = 3.5;
/// Style de tableau relevé dans les cours : en-tête bleu foncé, bandes bleu pâle alternées.
pub const TABLE_HEADER: Color = [0x0F, 0x47, 0x61, 255];
pub const TABLE_BANDS: [Color; 2] = [[0xEA, 0xF0, 0xF6, 255], [0xC9, 0xDC, 0xEC, 255]];

pub struct Cached {
    block: Arc<Block>,
    width: f32,
    extra: String,
    para: Rc<Para>,
}

pub type ParaCache = HashMap<usize, Cached>;

/// Contexte d'une suite de blocs.
#[derive(Clone, Copy)]
pub struct Ctx {
    pub width: f32,
    pub zone: Zone,
    pub page: usize,
    pub pages: usize,
    pub in_cell: bool,
    pub force: Option<(Color, bool)>,
    /// Hauteur utile d'une page, pour borner les images.
    pub height: f32,
    pub depth: u8,
    /// Image que le paragraphe contourne.
    pub wrap: Option<Wrap>,
}

pub struct Flow<'a> {
    pub shaper: Shaper<'a>,
    pub doc: &'a Document,
    pub numbers: &'a Numbers,
    pub cache: &'a mut ParaCache,
    /// Page de chaque titre, d'après la passe précédente.
    pub toc_pages: &'a HashMap<String, usize>,
    pub date: String,
    pub show_marks: bool,
    /// Le curseur est dans un en-tête ou un pied : le corps est estompé.
    pub dim_body: bool,
    pub frames: usize,
}

fn rect_path(r: Rect, radius: f32) -> BezPath {
    let k = kurbo::Rect::new(
        r.x.into(),
        r.y.into(),
        (r.x + r.w).into(),
        (r.y + r.h).into(),
    );
    if radius > 0.0 {
        kurbo::RoundedRect::from_rect(k, f64::from(radius)).to_path(0.05)
    } else {
        k.to_path(0.05)
    }
}

fn flag(par: &ParProps, key: &str) -> bool {
    par.extra.get(key).and_then(Value::as_bool) == Some(true)
}

/// Coordonnée d'un objet ancré, qui peut être négative.
fn coordinate(v: &Value) -> f32 {
    v.as_f64()
        .map_or(0.0, |x| (x as f32).clamp(-4000.0, 4000.0))
}

fn num(v: &Value, default: f32, max: f32) -> f32 {
    v.as_f64().map_or(default, |x| (x as f32).clamp(0.0, max))
}

/// Image ancrée au paragraphe qui suit (`float.rel = "column"`).
struct Floating {
    items: Vec<DisplayItem>,
    behind: bool,
    line: LineBox,
    /// Ce que le texte contourne, habillage « carré ».
    wrap: Option<Wrap>,
}

fn keyed(mut look: Look, block: &str) -> Look {
    if let Some(k) = &mut look.key {
        k.0 = block.into();
    }
    look
}

/// Donne à une image posée par la mise en lignes le bloc qui la porte.
fn name_images(items: &mut [DisplayItem], block: &str) {
    for item in items {
        if let DisplayItem::Image { look, .. } = item
            && let Some(k) = &mut look.key
            && k.0.is_empty()
        {
            k.0 = block.into();
        }
    }
}

/// Ligne d'un objet (image, saut, sommaire) : deux positions, avant et après.
fn object_line(block: &str, zone: Zone, r: Rect) -> LineBox {
    let mut line = LineBox::new(
        block,
        zone,
        TextLine {
            top: r.y,
            bottom: r.y + r.h,
            baseline: r.y + r.h,
            ascent: r.h,
            descent: 0.0,
            stops: vec![(0, r.x), (1, r.x + r.w)],
            ..Default::default()
        },
    );
    (line.x0, line.x1) = (r.x, r.x + r.w);
    line
}

/// Après un bloc : pose les images en attente sur sa première bande, et compte la hauteur
/// consommée à côté d'une image habillée.
fn settle(
    out: &mut [Strip],
    start: usize,
    pending: &mut Vec<Floating>,
    around: &mut Option<Wrap>,
    text: bool,
) {
    let Some(first) = out.get_mut(start) else {
        return;
    };
    let mut lines = Vec::new();
    for f in pending.drain(..) {
        let behind = f.behind;
        first
            .anchored
            .extend(f.items.into_iter().map(|i| (i, behind)));
        lines.push(f.line);
    }
    first.lines.splice(0..0, lines);
    let Some(w) = around else { return };
    if !text {
        // Un tableau ou une équation ne passe pas à côté : sous l'image.
        first.before = first.before.max(w.bottom);
        if start > 0 {
            out[start - 1].glue = true;
        }
        *around = None;
        return;
    }
    let mut used = 0.0;
    for s in &mut out[start..] {
        used += s.height;
        // Le texte à côté de l'image reste sur sa page.
        s.glue |= used < w.bottom;
    }
    w.top -= used;
    w.bottom -= used;
    if w.bottom <= 0.0 {
        *around = None;
    }
}

impl Flow<'_> {
    fn sheet(&self) -> &StyleSheet {
        &self.doc.styles
    }

    pub fn blocks(&mut self, blocks: &Blocks, ctx: Ctx) -> Vec<Strip> {
        let mut out: Vec<Strip> = Vec::new();
        // Paragraphes voisins de mêmes bordures et retraits : un seul cadre.
        let mut group: Option<(ParProps, Rc<Frame>)> = None;
        // « Pas d'espace entre les paragraphes du même style » : le précédent et sa dernière bande.
        let mut contextual: Option<(Option<String>, usize)> = None;
        // Images en attente de leur paragraphe, et ce qui reste à contourner.
        let mut pending: Vec<Floating> = Vec::new();
        let mut around: Option<Wrap> = None;
        for block in blocks {
            let start = out.len();
            if let BlockKind::Image(img) = &block.kind
                && let Some(f) = self.floating(block, img, ctx)
            {
                if let Some(w) = f.wrap {
                    around = Some(around.map_or(w, |a| Wrap {
                        x0: a.x0.min(w.x0),
                        x1: a.x1.max(w.x1),
                        top: a.top.min(w.top),
                        bottom: a.bottom.max(w.bottom),
                    }));
                }
                pending.push(f);
                continue;
            }
            let text = matches!(
                block.kind,
                BlockKind::Paragraph { .. } | BlockKind::Code { .. }
            );
            // L'espace entre les deux paragraphes entame la hauteur à contourner.
            if let Some(w) = &mut around
                && pending.is_empty()
                && text
            {
                let before = self.resolve(block, ctx).0.space_before.unwrap_or(0.0) as f32;
                let used = out.last().map_or(0.0, |p| p.after.max(before));
                w.top -= used;
                w.bottom -= used;
            }
            match &block.kind {
                // Une équation hors texte partage le cadre et la trame de ses voisins.
                BlockKind::Paragraph { .. } | BlockKind::Code { .. } | BlockKind::Math { .. } => {
                    let (par, marks) = self.resolve(block, ctx);
                    let key = ParProps {
                        border: par.border.clone(),
                        shading: par.shading.clone(),
                        indent_left: par.indent_left,
                        indent_right: par.indent_right,
                        ..Default::default()
                    };
                    let strips = match &block.kind {
                        BlockKind::Math { m, jc, number, .. } => {
                            vec![self.equation(block, m, jc.as_deref(), number.as_ref(), ctx)]
                        }
                        _ => {
                            let ctx = Ctx {
                                wrap: around.filter(|w| w.bottom > 0.0),
                                ..ctx
                            };
                            self.paragraph(block, &par, &marks, ctx)
                        }
                    };
                    let tight = flag(&par, "contextualSpacing");
                    let joins = contextual.take().filter(|(style, _)| *style == block.style);
                    let frame = match &group {
                        Some((k, f)) if *k == key => Some(f.clone()),
                        _ => {
                            self.frames += 1;
                            Frame::new(self.sheet(), &par, ctx.width, self.frames).map(Rc::new)
                        }
                    };
                    let continued = frame.is_some() && group.as_ref().is_some_and(|g| g.0 == key);
                    out.extend(strips);
                    if tight && let Some((_, previous)) = joins {
                        out[previous].after = 0.0;
                        if let Some(s) = out.get_mut(start) {
                            s.before = 0.0;
                        }
                    }
                    if tight && out.len() > start {
                        contextual = Some((block.style.clone(), out.len() - 1));
                    }
                    if let Some(f) = &frame {
                        for s in &mut out[start..] {
                            s.frame = Some(f.clone());
                        }
                        if continued {
                            out[start - 1].frame_last = false;
                        } else if let Some(s) = out.get_mut(start) {
                            s.frame_first = true;
                        }
                        if let Some(s) = out.last_mut() {
                            s.frame_last = true;
                        }
                    }
                    group = frame.map(|f| (key, f));
                    settle(&mut out, start, &mut pending, &mut around, text);
                    continue;
                }
                BlockKind::Table { cols, rows } => out.extend(self.table(block, cols, rows, ctx)),
                BlockKind::Image(img) => out.push(self.image(block, img, ctx)),
                BlockKind::Toc { levels } => out.extend(self.toc(block, *levels, ctx)),
                BlockKind::Break { kind } => out.push(self.page_break(block, kind, ctx)),
                BlockKind::Other { t } => match t.as_str() {
                    "callout" if ctx.depth < 4 => out.extend(self.callout(block, ctx)),
                    "shape" => out.push(self.shape(block, ctx)),
                    "textbox" if ctx.depth < 4 => out.push(self.text_box(block, ctx)),
                    other => out.push(self.unknown(block, other, ctx)),
                },
            }
            settle(&mut out, start, &mut pending, &mut around, false);
            group = None;
            contextual = None;
        }
        // Une image plus haute que le texte qui reste garde sa place.
        let rest = around.map_or(0.0, |w| w.bottom.max(0.0));
        if !pending.is_empty() || rest > 0.0 {
            if rest > 0.0
                && let Some(s) = out.last_mut()
            {
                s.glue = true;
            }
            let start = out.len();
            out.push(Strip {
                height: rest,
                ..Default::default()
            });
            settle(&mut out, start, &mut pending, &mut None, false);
        }
        // Le cadrage de chaque groupe prend sa place dans les bandes des bouts.
        for s in &mut out {
            if s.frame_first {
                let pad = s.pad_top();
                s.items = s.items.iter().map(|i| i.moved(0.0, pad)).collect();
                s.lines = s.lines.iter().map(|l| l.moved(0.0, pad)).collect();
                s.height += pad;
            }
            if s.frame_last {
                s.height += s.pad_bottom();
            }
        }
        out
    }

    /// Mise en forme effective d'un paragraphe, tableau compris.
    fn resolve(&self, block: &Block, ctx: Ctx) -> (ParProps, Marks) {
        let (mut par, mut marks) = self.sheet().resolve_par(block);
        if matches!(block.kind, BlockKind::Code { .. }) {
            marks.font = Some(cahier_core::charter::MONO.into());
            marks.size = Some(9.5);
            par.line = Some(LineSpacing::Multiple(1.15));
            par.shading.get_or_insert_with(|| "#F4F5F7".into());
            let air = Some(Border {
                style: "none".into(),
                width: 0.0,
                color: "#F4F5F7".into(),
                space: Some(6.0),
            });
            par.border.get_or_insert(Borders {
                top: air.clone(),
                right: air.clone(),
                bottom: air.clone(),
                left: air,
            });
            par.indent_left = Some(8.0);
            par.indent_right = Some(8.0);
        }
        // Dans une case, le corps de texte n'a ni interligne 1,5 ni espace après.
        let plain = matches!(
            block.style.as_deref(),
            None | Some("normal" | "bodyText" | "listBullet" | "listNumber" | "listLetter")
        );
        if ctx.in_cell && plain {
            par.space_after = block.par.space_after.or(Some(0.0));
            par.line = block.par.line.or(Some(LineSpacing::Multiple(1.15)));
        }
        // Corps de la marque de paragraphe : la hauteur d'un paragraphe vide ou d'une équation.
        let bare = matches!(block.kind, BlockKind::Math { .. })
            || block.content().is_some_and(Vec::is_empty);
        if bare && let Some(size) = block.par.extra.get("markSize").and_then(Value::as_f64) {
            marks.size = Some(size.clamp(1.0, 400.0));
        }
        (par, marks)
    }

    #[allow(clippy::too_many_arguments)]
    fn shape_para(
        &mut self,
        content: &[Inline],
        par: &ParProps,
        base: &Marks,
        width: f32,
        label: Option<&str>,
        ctx: Ctx,
    ) -> Para {
        self.shaper.paragraph(&ParaInput {
            content,
            wrap: ctx.wrap,
            par,
            base,
            width,
            label,
            page: ctx.page,
            pages: ctx.pages,
            date: &self.date,
            show_marks: self.show_marks,
            force: ctx.force,
        })
    }

    fn cached(&mut self, block: &Arc<Block>, par: &ParProps, marks: &Marks, ctx: Ctx) -> Rc<Para> {
        let code;
        let content: &[Inline] = match &block.kind {
            BlockKind::Code { text, .. } => {
                code = [Inline::text(text.as_str())];
                &code
            }
            _ => block.content().map_or(&[], Vec::as_slice),
        };
        let label = self.numbers.lists.get(&block.id).map(String::as_str);
        // Tout ce qui peut changer la mise en lignes sans changer le bloc.
        let notes: Vec<&str> = content
            .iter()
            .filter_map(|x| match x {
                Inline::Note(id) => self.numbers.notes.get(id).map(String::as_str),
                Inline::Field(_) => Some("?"),
                _ => None,
            })
            .collect();
        let volatile = notes.contains(&"?");
        let extra = format!(
            "{label:?}{notes:?}{:?}{}{}",
            ctx.force, ctx.in_cell, self.show_marks
        );
        let key = Arc::as_ptr(block) as usize;
        let volatile = volatile || ctx.wrap.is_some();
        if !volatile
            && let Some(c) = self.cache.get(&key)
            && c.width == ctx.width
            && c.extra == extra
        {
            return c.para.clone();
        }
        let para = Rc::new(self.shape_para(content, par, marks, ctx.width, label, ctx));
        if !volatile {
            let entry = Cached {
                block: block.clone(),
                width: ctx.width,
                extra,
                para: para.clone(),
            };
            self.cache.insert(key, entry);
        }
        para
    }

    /// Une bande par ligne.
    fn strips_of(&self, id: &str, para: &Para, par: &ParProps, ctx: Ctx) -> Vec<Strip> {
        let n = para.lines.len();
        let left = par.indent_left.unwrap_or(0.0) as f32;
        let mut bottom = 0.0;
        let mut out: Vec<Strip> = para
            .lines
            .iter()
            .map(|l| {
                // À côté d'une image, une ligne peut sauter sous elle : le saut est dans sa bande.
                let top = if para.wrapped {
                    let top = bottom;
                    bottom = l.bottom;
                    top
                } else {
                    l.top
                };
                let mut items: Vec<DisplayItem> =
                    l.items.iter().map(|i| i.moved(0.0, -top)).collect();
                name_images(&mut items, id);
                let mut line = LineBox::new(id, ctx.zone, l.clone()).moved(0.0, -top);
                line.top = l.top - top;
                (line.x0, line.x1) = (left.min(0.0), ctx.width);
                let height = l.bottom - top;
                let hang = match par.line {
                    Some(LineSpacing::Multiple(k)) if k > 1.0 => height - height / k as f32,
                    _ => 0.0,
                };
                Strip {
                    height,
                    hang,
                    items,
                    lines: vec![line],
                    notes: l.notes.clone(),
                    ..Default::default()
                }
            })
            .collect();
        let keep_lines = par.keep_lines == Some(true);
        let widows = par.widow_control != Some(false);
        for (i, s) in out.iter_mut().enumerate() {
            let inside = i + 1 < n;
            s.glue = inside && (keep_lines || (widows && (i == 0 || i + 2 == n)));
        }
        if let Some(s) = out.first_mut() {
            s.before = par.space_before.unwrap_or(0.0) as f32;
            s.page_break_before = par.page_break_before == Some(true);
            s.floats = para.floats.clone();
            for (item, _) in &mut s.floats {
                name_images(std::slice::from_mut(item), id);
            }
        }
        if let Some(s) = out.last_mut() {
            s.after = par.space_after.unwrap_or(0.0) as f32;
            s.glue |= par.keep_next == Some(true);
        }
        out
    }

    fn paragraph(
        &mut self,
        block: &Arc<Block>,
        par: &ParProps,
        marks: &Marks,
        ctx: Ctx,
    ) -> Vec<Strip> {
        let para = self.cached(block, par, marks, ctx);
        let mut out = self.strips_of(&block.id, &para, par, ctx);
        if let Some(content) = block.content()
            && let Some(s) = out.first_mut()
        {
            s.anchored = self.anchored(content, ctx);
            for (item, _) in &mut s.anchored {
                name_images(std::slice::from_mut(item), &block.id);
            }
        }
        if self.show_marks
            && block.content().is_some()
            && let Some(s) = out.last_mut()
            && let Some(line) = s.lines.last()
            && let Some(&(_, x)) = line.stops.last()
        {
            let base = Marks {
                size: marks.size,
                color: Some("#6B7A99".into()),
                ..Default::default()
            };
            let mark = self.shape_para(
                &[Inline::text("¶")],
                &ParProps::default(),
                &base,
                100.0,
                None,
                ctx,
            );
            if let Some(m) = mark.lines.first() {
                let dy = line.baseline - m.baseline;
                s.items.extend(m.items.iter().map(|i| i.moved(x + 1.0, dy)));
            }
        }
        out
    }

    /// Images, formes et zones de texte ancrées à un paragraphe (`float.rel = "paragraph"`, ou
    /// coordonnées de la page pour une forme dessinée).
    fn anchored(&mut self, content: &[Inline], ctx: Ctx) -> Vec<(DisplayItem, bool)> {
        let mut out = Vec::new();
        let mut next = 0;
        for x in content {
            let offset = next;
            next += x.len();
            match x {
                Inline::Image(img) => {
                    let Some(f) = img.float.as_ref().filter(|f| f["rel"] == "paragraph") else {
                        continue;
                    };
                    let rect = Rect {
                        x: coordinate(&f["x"]),
                        y: coordinate(&f["y"]),
                        w: img.width as f32,
                        h: img.height as f32,
                    };
                    let item = DisplayItem::Image {
                        src: img.src.clone(),
                        rect,
                        look: Look::of(img, Some(offset)),
                    };
                    out.push((item, f["wrap"] == "behind"));
                }
                Inline::Object(v) if ctx.depth < 4 => {
                    let Some(e) = v.get("draw").and_then(Value::as_object) else {
                        continue;
                    };
                    let float = e.get("float").cloned().unwrap_or_default();
                    let items = if e.contains_key("blocks") {
                        self.text_box_items(e, ctx).2
                    } else {
                        self.shape_items(e, ctx).2
                    };
                    let (dx, dy) = (coordinate(&float["x"]), coordinate(&float["y"]));
                    let behind = float["wrap"] == "behind";
                    out.extend(items.iter().map(|i| (i.moved(dx, dy), behind)));
                }
                _ => {}
            }
        }
        out
    }

    fn equation(
        &mut self,
        block: &Block,
        m: &cahier_core::Seq,
        jc: Option<&str>,
        number: Option<&Value>,
        ctx: Ctx,
    ) -> Strip {
        let (par, marks) = self.resolve(block, ctx);
        let size = text::math_size(m).unwrap_or(marks.size.unwrap_or(11.0) as f32);
        let left = par.indent_left.unwrap_or(0.0) as f32;
        let width = ctx.width - left - par.indent_right.unwrap_or(0.0) as f32;
        let bx = text::display_math(self.shaper.math, m, size, width);
        let x = left
            + match jc {
                Some("left") => 0.0,
                Some("right") => width - bx.width,
                _ => (width - bx.width) / 2.0,
            }
            .max(0.0);
        // Sur la ligne d'en-tête d'un tableau, l'équation est blanche comme le texte.
        let color = ctx.force.map(|f| f.0).unwrap_or_else(|| {
            marks
                .color
                .as_deref()
                .and_then(|c| rgba(self.sheet(), c))
                .unwrap_or([0x11, 0x16, 0x1F, 255])
        });
        let pad = 3.0;
        let baseline = pad + bx.ascent;
        let height = bx.ascent + bx.descent + 2.0 * pad;
        let mut items = Vec::new();
        text::math_items(self.shaper.math_data, &bx, x, baseline, color, &mut items);
        let mut line = object_line(
            &block.id,
            ctx.zone,
            Rect {
                x,
                y: 0.0,
                w: bx.width,
                h: height,
            },
        );
        (line.x0, line.x1) = (0.0, ctx.width);
        line.baseline = baseline;
        line.math.push(PlacedMath {
            offset: 0,
            x,
            baseline,
            bx,
        });
        if let Some(n) = number {
            let text = match n {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            };
            if !text.is_empty() {
                let right = ParProps {
                    align: Some("right".into()),
                    ..Default::default()
                };
                let label = [Inline::text(format!("({text})"))];
                let para = self.shape_para(&label, &right, &marks, ctx.width, None, ctx);
                if let Some(l) = para.lines.first() {
                    let dy = baseline - l.baseline;
                    items.extend(l.items.iter().map(|i| i.moved(0.0, dy)));
                }
            }
        }
        Strip {
            height,
            before: par.space_before.unwrap_or(0.0) as f32,
            after: par.space_after.unwrap_or(0.0) as f32,
            items,
            lines: vec![line],
            glue: par.keep_next == Some(true),
            page_break_before: par.page_break_before == Some(true),
            ..Default::default()
        }
    }

    fn table(&mut self, block: &Block, cols: &[f64], rows: &[Row], ctx: Ctx) -> Vec<Strip> {
        if rows.is_empty() || ctx.depth >= 4 {
            return Vec::new();
        }
        let count = rows
            .iter()
            .map(|r| {
                r.cells
                    .iter()
                    .map(|c| c.colspan.clamp(1, 63))
                    .sum::<usize>()
            })
            .max()
            .unwrap_or(1)
            .clamp(1, 63);
        let mut widths: Vec<f32> = (0..count)
            .map(|i| cols.get(i).map_or(72.0, |w| (*w as f32).clamp(8.0, 2000.0)))
            .collect();
        let mut total: f32 = widths.iter().sum();
        // Un tableau venu de Word peut mordre sur les marges, comme chez lui.
        let imported = rows[0]
            .cells
            .first()
            .is_some_and(|c| c.extra.contains_key("margins"));
        let limit = if imported && ctx.depth == 0 {
            ctx.width + 90.0
        } else {
            ctx.width
        };
        if total > limit + 0.5 {
            widths.iter_mut().for_each(|w| *w *= limit / total);
            total = limit;
        }
        let shift = match block.par.align.as_deref() {
            Some("center") => (ctx.width - total) / 2.0,
            Some("right") => ctx.width - total,
            _ => block.par.indent_left.unwrap_or(0.0) as f32,
        };
        let x_of = |c: usize| shift + widths[..c].iter().sum::<f32>();
        // Marges d'une case : haut, droite, bas, gauche.
        let margins = |cell: &cahier_core::model::Cell| {
            let own = cell.extra.get("margins");
            let side = |i: usize, default: f32| {
                own.and_then(|m| m.get(i))
                    .map_or(default, |v| num(v, default, 100.0))
            };
            [
                side(0, CELL_Y),
                side(1, CELL_X),
                side(2, CELL_Y),
                side(3, CELL_X),
            ]
        };
        let styled = block.style.as_deref() != Some("plain") && rows[0].header;

        // Place des cases dans la grille, fusions verticales comprises.
        let mut taken = vec![0usize; count];
        let mut placed: Vec<(usize, usize, usize, usize, usize)> = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            let mut col = 0;
            for (i, cell) in row.cells.iter().enumerate() {
                while col < count && taken[col] > r {
                    col += 1;
                }
                if col >= count {
                    break;
                }
                let span = cell.colspan.clamp(1, count - col);
                let down = cell.rowspan.clamp(1, rows.len() - r);
                for t in &mut taken[col..col + span] {
                    *t = r + down;
                }
                placed.push((r, i, col, span, down));
                col += span;
            }
        }

        let mut heights: Vec<f32> = rows
            .iter()
            .map(|r| match r.extra.get("height") {
                Some(h) => num(&h["exact"], num(&h["min"], 0.0, 2000.0), 2000.0),
                None if imported => 0.0,
                None => CELL_Y * 2.0 + 12.0,
            })
            .collect();
        let exact: Vec<bool> = rows
            .iter()
            .map(|r| {
                r.extra
                    .get("height")
                    .is_some_and(|h| h["exact"].is_number())
            })
            .collect();
        let mut contents = Vec::with_capacity(placed.len());
        let mut band = 0;
        let fills: Vec<Option<Color>> = rows
            .iter()
            .map(|row| {
                if !styled {
                    None
                } else if row.header {
                    Some(TABLE_HEADER)
                } else {
                    band += 1;
                    Some(TABLE_BANDS[(band - 1) % 2])
                }
            })
            .collect();
        for &(r, i, col, span, down) in &placed {
            let cell = &rows[r].cells[i];
            let width = widths[col..col + span].iter().sum::<f32>();
            let header = styled && rows[r].header && cell.fill.is_none();
            let [top, right, bottom, left] = margins(cell);
            let inner = Ctx {
                wrap: None,
                width: (width - left - right).max(8.0),
                in_cell: true,
                force: header.then_some(([255; 4], true)),
                depth: ctx.depth + 1,
                ..ctx
            };
            let strips = self.blocks(&cell.blocks, inner);
            let (h, stacked) = stack(strips, top);
            let h = h + top + bottom;
            if down == 1 && !exact[r] {
                heights[r] = heights[r].max(h);
            }
            contents.push((h, stacked));
        }
        for (k, &(r, _, _, _, down)) in placed.iter().enumerate() {
            if down > 1 {
                let have: f32 = heights[r..r + down].iter().sum();
                let need = contents[k].0;
                heights[r + down - 1] += (need - have).max(0.0);
            }
        }

        let grid = if block.style.as_deref() == Some("noBorders") {
            None
        } else {
            Some(self.sheet().color("@ink").unwrap_or([0x11, 0x16, 0x1F]))
        };
        let mut out: Vec<Strip> = (0..rows.len())
            .map(|r| Strip {
                height: heights[r],
                glue: rows[r].header && r + 1 < rows.len(),
                ..Default::default()
            })
            .collect();
        for (&(r, i, col, span, down), (content, mut stacked)) in placed.iter().zip(contents) {
            let cell = &rows[r].cells[i];
            let rect = Rect {
                x: x_of(col),
                y: 0.0,
                w: widths[col..col + span].iter().sum(),
                h: heights[r..r + down].iter().sum(),
            };
            for s in &mut out[r..r + down - 1] {
                s.glue = true;
            }
            let strip = &mut out[r];
            let fill = cell
                .fill
                .as_deref()
                .and_then(|c| rgba(self.sheet(), c))
                .or(fills[r]);
            if let Some(color) = fill {
                strip.items.push(DisplayItem::Rect { rect, color });
            }
            let spare = (rect.h - content).max(0.0);
            let drop = match cell.extra.get("valign").and_then(Value::as_str) {
                Some("center") => spare / 2.0,
                Some("bottom") => spare,
                _ => 0.0,
            };
            for s in &mut stacked {
                s.1 += drop;
            }
            // Un objet devant le texte passe aussi devant les cases et les lignes suivantes.
            for (s, y) in &mut stacked {
                let (front, behind): (Vec<_>, Vec<_>) = std::mem::take(&mut s.anchored)
                    .into_iter()
                    .partition(|a| !a.1);
                s.anchored = behind;
                let dx = rect.x + margins(cell)[3];
                strip
                    .anchored
                    .extend(front.into_iter().map(|a| (a.0.moved(dx, *y), false)));
            }
            let start = strip.lines.len();
            draw_column(
                &stacked,
                rect.x + margins(cell)[3],
                &mut strip.items,
                &mut strip.lines,
            );
            for line in &mut strip.lines[start..] {
                // La case entière répond au clic.
                (line.x0, line.x1) = (rect.x, rect.x + rect.w);
            }
            let sides = [
                ((rect.x, 0.0), (rect.x + rect.w, 0.0)),
                ((rect.x + rect.w, 0.0), (rect.x + rect.w, rect.h)),
                ((rect.x, rect.h), (rect.x + rect.w, rect.h)),
                ((rect.x, 0.0), (rect.x, rect.h)),
            ];
            let own = cell
                .borders
                .as_ref()
                .map(|b| [&b.top, &b.right, &b.bottom, &b.left]);
            for (k, (from, to)) in sides.into_iter().enumerate() {
                let line = match own {
                    Some(b) => b[k].as_ref().map(|b| {
                        let dash = match b.style.as_str() {
                            "dashed" => Some((3.0, 2.0)),
                            "dotted" => Some((1.0, 1.6)),
                            _ => None,
                        };
                        let color = rgba(self.sheet(), &b.color).unwrap_or([0, 0, 0, 255]);
                        ((b.width as f32).clamp(0.0, 12.0), color, dash)
                    }),
                    None => grid.map(|[r, g, b]| (0.5, [r, g, b, 255], None)),
                };
                if let Some((width, color, dash)) = line {
                    strip.items.push(DisplayItem::Line {
                        from,
                        to,
                        width,
                        color,
                        dash,
                    });
                }
            }
        }
        // Les lignes d'en-tête de tête se répètent en haut des pages suivantes.
        if rows[0].header && rows.len() > 1 {
            let mut head = out[0].clone();
            head.lines.clear();
            head.glue = false;
            let head = Rc::new(head);
            for s in &mut out[1..] {
                s.repeat = Some(head.clone());
            }
        }
        if let Some(s) = out.first_mut() {
            s.before = block.par.space_before.unwrap_or(6.0) as f32;
        }
        if let Some(s) = out.last_mut() {
            s.after = block.par.space_after.unwrap_or(8.0) as f32;
        }
        out
    }

    /// Taille montrée d'une image : ramenée à la place disponible.
    fn fit(width: f32, height: f32, ctx: Ctx) -> (f32, f32) {
        let (w, h) = (width.clamp(1.0, 4000.0), height.clamp(1.0, 4000.0));
        let k = (ctx.width / w).min((ctx.height - 24.0) / h).min(1.0);
        (w * k, h * k)
    }

    /// Image habillée, devant ou derrière : hors du flux, posée à côté du paragraphe qui suit.
    fn floating(&mut self, block: &Block, img: &Image, ctx: Ctx) -> Option<Floating> {
        let f = img.float.as_ref().filter(|f| f["rel"] == "column")?;
        if f["wrap"] == "topBottom" {
            return None;
        }
        let (x, y) = (coordinate(&f["x"]), coordinate(&f["y"]));
        let strip = self.image(block, img, ctx);
        let (w, h) = (img.width as f32, img.height as f32);
        let (bw, bh) = rotated_size(w, h, Look::of(img, None).rot);
        let (left, top) = (x + (w - bw) / 2.0, (y + (h - bh) / 2.0).max(0.0));
        // Montrée mais hors des lignes : on la saisit par son cadre, pas par le texte.
        let mut line = object_line(
            &block.id,
            ctx.zone,
            Rect {
                x,
                y,
                w: 1.0,
                h: 1.0,
            },
        );
        line.zone = Zone::Frozen;
        Some(Floating {
            line,
            behind: f["wrap"] != "front",
            wrap: (f["wrap"] == "square").then_some(Wrap {
                x0: left,
                x1: left + bw,
                top,
                bottom: strip.height,
            }),
            items: strip.items,
        })
    }

    fn image(&mut self, block: &Block, img: &Image, ctx: Ctx) -> Strip {
        let (par, _) = self.resolve(block, ctx);
        // Ancrée à la colonne, « haut et bas » : sa place dans le texte, à son abscisse.
        let own = img.float.as_ref().filter(|f| f["rel"] == "column");
        if let Some(f) = &img.float
            && own.is_none()
        {
            let rect = Rect {
                x: f["x"].as_f64().unwrap_or(0.0) as f32,
                y: f["y"].as_f64().unwrap_or(0.0) as f32,
                w: img.width as f32,
                h: img.height as f32,
            };
            // « Haut et bas » garde la place dans le texte ; les autres habillages flottent.
            if f["wrap"] != "topBottom" {
                let item = DisplayItem::Image {
                    src: img.src.clone(),
                    rect,
                    look: keyed(Look::of(img, None), &block.id),
                };
                return Strip {
                    floats: vec![(item, f["wrap"] != "front")],
                    lines: vec![object_line(
                        &block.id,
                        ctx.zone,
                        Rect {
                            h: 1.0,
                            w: 1.0,
                            ..Rect::default()
                        },
                    )],
                    ..Default::default()
                };
            }
        }
        let look = keyed(Look::of(img, None), &block.id);
        // La place prise est celle du cadre une fois tourné.
        let (fw, fh) = rotated_size(img.width as f32, img.height as f32, look.rot);
        let (bw, bh) = Self::fit(fw, fh, ctx);
        let k = bw / fw;
        let (w, h) = (img.width as f32 * k, img.height as f32 * k);
        let (mut x, mut y) = match par.align.as_deref() {
            Some("center") => ((ctx.width - bw) / 2.0, 0.0),
            Some("right") => (ctx.width - bw, 0.0),
            _ => (0.0, 0.0),
        };
        if let Some(f) = own {
            // `x` et `y` sont ceux du cadre avant rotation.
            x = coordinate(&f["x"]) + (w - bw) / 2.0;
            y = (coordinate(&f["y"]) + (h - bh) / 2.0).max(0.0);
        }
        let rect = Rect {
            x: x + (bw - w) / 2.0,
            y: y + (bh - h) / 2.0,
            w,
            h,
        };
        let mut items = vec![DisplayItem::Image {
            src: img.src.clone(),
            rect,
            look,
        }];
        let mut height = y + bh;
        if let Some(c) = &img.caption
            && let Ok(content) = cahier_core::inline::from_json(c)
        {
            let caption = Block::paragraph("caption", content);
            let (mut cpar, marks) = self.sheet().resolve_par(&caption);
            cpar.align = par.align.clone();
            let para = self.shape_para(
                caption.content().map_or(&[], Vec::as_slice),
                &cpar,
                &marks,
                if own.is_some() { bw } else { ctx.width },
                None,
                ctx,
            );
            height += 4.0;
            for l in &para.lines {
                items.extend(
                    l.items
                        .iter()
                        .map(|i| i.moved(if own.is_some() { x } else { 0.0 }, height - l.top)),
                );
                height += l.bottom - l.top;
            }
        }
        let mut line = object_line(&block.id, ctx.zone, rect);
        (line.x0, line.x1) = (0.0, ctx.width);
        Strip {
            height,
            before: par.space_before.unwrap_or(0.0) as f32,
            after: par.space_after.unwrap_or(8.0) as f32,
            items,
            lines: vec![line],
            page_break_before: par.page_break_before == Some(true),
            ..Default::default()
        }
    }

    fn toc(&mut self, block: &Block, levels: u8, ctx: Ctx) -> Vec<Strip> {
        let numbers = self.numbers;
        let entries: Vec<_> = numbers
            .headings
            .iter()
            .filter(|h| h.level <= levels)
            .collect();
        let mut out = Vec::new();
        for h in &entries {
            let level = f64::from(h.level.saturating_sub(1));
            let par = ParProps {
                indent_left: Some(14.0 * level),
                line: Some(LineSpacing::Multiple(1.25)),
                tabs: Some(vec![cahier_core::model::Tab {
                    pos: f64::from(ctx.width),
                    align: "right".into(),
                    leader: Some("dot".into()),
                }]),
                ..Default::default()
            };
            let marks = Marks {
                font: Some(cahier_core::charter::SANS.into()),
                size: Some(if h.level == 1 { 11.5 } else { 10.5 }),
                b: Some(h.level == 1),
                color: Some(if h.level <= 2 { "@accent1" } else { "@ink" }.into()),
                ..Default::default()
            };
            let page = self
                .toc_pages
                .get(&h.id)
                .map_or_else(|| "0".into(), |p| p.to_string());
            let content = [Inline::text(format!("{}\t{page}", h.text))];
            let para = self.shape_para(&content, &par, &marks, ctx.width, None, ctx);
            let mut strips = self.strips_of(&block.id, &para, &par, ctx);
            for s in &mut strips {
                for l in &mut s.lines {
                    l.stops = vec![(0, l.x0.max(0.0))];
                }
            }
            out.extend(strips);
        }
        if out.is_empty() {
            let marks = Marks {
                color: Some("@muted".into()),
                ..Default::default()
            };
            let par = ParProps::default();
            let content = [Inline::text("Aucun titre à reprendre dans le sommaire.")];
            let para = self.shape_para(&content, &par, &marks, ctx.width, None, ctx);
            out = self.strips_of(&block.id, &para, &par, ctx);
            for l in out.iter_mut().flat_map(|s| &mut s.lines) {
                l.stops = vec![(0, 0.0)];
            }
        }
        // Après le sommaire : au bout de la dernière entrée.
        if let Some(l) = out.last_mut().and_then(|s| s.lines.last_mut()) {
            l.stops.push((1, ctx.width));
        }
        if let Some(s) = out.last_mut() {
            s.after = 10.0;
        }
        out
    }

    fn page_break(&mut self, block: &Block, kind: &str, ctx: Ctx) -> Strip {
        let height: f32 = if self.show_marks { 14.0 } else { 0.0 };
        let mut line = object_line(
            &block.id,
            ctx.zone,
            Rect {
                x: 0.0,
                y: 0.0,
                w: ctx.width,
                h: height.max(10.0),
            },
        );
        line.stops = vec![(0, 0.0), (1, 0.0)];
        let mut items = Vec::new();
        if self.show_marks {
            let par = ParProps {
                align: Some("center".into()),
                ..Default::default()
            };
            let marks = Marks {
                size: Some(8.0),
                font: Some(cahier_core::charter::MONO.into()),
                color: Some("#6B7A99".into()),
                ..Default::default()
            };
            let label = if kind == "column" {
                "Saut de colonne"
            } else {
                "Saut de page"
            };
            let para = self.shape_para(&[Inline::text(label)], &par, &marks, ctx.width, None, ctx);
            for l in &para.lines {
                items.extend(l.items.iter().map(|i| i.moved(0.0, 2.0 - l.top)));
            }
            let side = (ctx.width - 100.0) / 2.0;
            for x in [0.0, ctx.width - side] {
                items.push(DisplayItem::Line {
                    from: (x, 7.0),
                    to: (x + side, 7.0),
                    width: 0.6,
                    color: MARK,
                    dash: Some((1.0, 2.0)),
                });
            }
        }
        Strip {
            height,
            items,
            lines: vec![line],
            break_after: Some(if kind == "column" { "column" } else { "page" }),
            ..Default::default()
        }
    }

    /// Encadré du format natif (`t: callout`) : montré avec le style de son genre. Son contenu
    /// n'est pas encore modifiable.
    fn callout(&mut self, block: &Block, ctx: Ctx) -> Vec<Strip> {
        let kind = block
            .extra
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("");
        let style = match kind {
            "warning" | "remark" => "warning",
            "exercise" => "exercise",
            "solution" => "solution",
            "quote" => "quote",
            _ => "definition",
        };
        let mut blocks: Blocks = Vec::new();
        if let Some(Ok(mut title)) = block.extra.get("title").map(cahier_core::inline::from_json) {
            let tag = if style == "warning" {
                "tagWarning"
            } else {
                "tag"
            };
            for x in &mut title {
                if let Inline::Text { marks, .. } = x {
                    marks.style.get_or_insert_with(|| tag.into());
                }
            }
            let mut p = Block::paragraph(style, title);
            p.par.space_after = Some(2.0);
            blocks.push(Arc::new(p));
        }
        let inner = block.extra.get("blocks").cloned().unwrap_or_default();
        for mut b in serde_json::from_value::<Vec<Block>>(inner).unwrap_or_default() {
            if matches!(b.style.as_deref(), None | Some("normal" | "bodyText")) {
                b.style = Some(style.into());
                b.par.space_before = b.par.space_before.or(Some(0.0));
            }
            blocks.push(Arc::new(b));
        }
        let inner = Ctx {
            wrap: None,
            depth: ctx.depth + 1,
            zone: Zone::Frozen,
            ..ctx
        };
        let mut out = self.blocks(&blocks, inner);
        // Les blocs de l'encadré sont éphémères : rien ne doit rester dans le cache.
        for b in &blocks {
            self.cache.remove(&(Arc::as_ptr(b) as usize));
        }
        let height = out.first().map_or(0.0, |s| s.height);
        for s in &mut out {
            s.lines.clear();
            s.glue = true;
        }
        if let Some(s) = out.last_mut() {
            s.glue = false;
        }
        if let Some(s) = out.first_mut() {
            let mut line = object_line(
                &block.id,
                ctx.zone,
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w: ctx.width,
                    h: height,
                },
            );
            line.stops = vec![(0, 0.0), (1, ctx.width)];
            s.lines.push(line);
        }
        out
    }

    /// Place d'un objet dessiné : dans le texte, ou flottant si `float {x,y}` est donné.
    fn drawn(&self, block: &Block, w: f32, h: f32, items: Vec<DisplayItem>, ctx: Ctx) -> Strip {
        let float = block.extra.get("float");
        if let Some(f) = float {
            let (x, y) = (num(&f["x"], 0.0, 2000.0), num(&f["y"], 0.0, 3000.0));
            let behind = f["wrap"] == "behind";
            let mut line = object_line(
                &block.id,
                ctx.zone,
                Rect {
                    w: 1.0,
                    h: 1.0,
                    ..Rect::default()
                },
            );
            line.stops = vec![(0, 0.0), (1, 0.0)];
            return Strip {
                floats: items.iter().map(|i| (i.moved(x, y), behind)).collect(),
                lines: vec![line],
                ..Default::default()
            };
        }
        let x = match block.par.align.as_deref() {
            Some("center") => (ctx.width - w) / 2.0,
            Some("right") => ctx.width - w,
            _ => 0.0,
        }
        .max(0.0);
        let mut line = object_line(&block.id, ctx.zone, Rect { x, y: 0.0, w, h });
        (line.x0, line.x1) = (0.0, ctx.width);
        Strip {
            height: h,
            before: block.par.space_before.unwrap_or(4.0) as f32,
            after: block.par.space_after.unwrap_or(8.0) as f32,
            items: items.iter().map(|i| i.moved(x, 0.0)).collect(),
            lines: vec![line],
            ..Default::default()
        }
    }

    /// `{"t":"shape","shape":…,"width","height","fill","stroke","strokeWidth","float","text"}`,
    /// et `flipH`, `flipV`, `head`, `tail`, `rot` pour les traits venus de Word.
    fn shape(&mut self, block: &Block, ctx: Ctx) -> Strip {
        let (w, h, items) = self.shape_items(&block.extra, ctx);
        self.drawn(block, w, h, items, ctx)
    }

    /// Largeur, hauteur et dessin d'une forme, depuis son coin haut gauche.
    fn shape_items(
        &mut self,
        e: &serde_json::Map<String, Value>,
        ctx: Ctx,
    ) -> (f32, f32, Vec<DisplayItem>) {
        let get = |k: &str| e.get(k).cloned().unwrap_or_default();
        let on = |k: &str| get(k).as_bool() == Some(true);
        let kind = get("shape").as_str().unwrap_or("rect").to_string();
        // Un trait de Word peut avoir une largeur ou une hauteur nulle.
        let drawn_by_word = e.contains_key("flipV") || e.contains_key("flipH");
        let word_line = kind == "line" && (drawn_by_word || e.get("float").is_some());
        let limit = if word_line { 0.0 } else { 1.0 };
        let w = num(&get("width"), 120.0, ctx.width.max(600.0)).max(limit);
        let h: f32 = num(&get("height"), 60.0, (ctx.height - 24.0).max(0.0));
        let color = |k: &str| get(k).as_str().and_then(|c| rgba(self.sheet(), c));
        let fill = color("fill");
        let stroke = color("stroke").unwrap_or([0x19, 0x32, 0x5B, 255]);
        let sw = num(&get("strokeWidth"), 1.5, 24.0);
        let inset = sw / 2.0;
        let r = Rect {
            x: inset,
            y: inset,
            w: (w - sw).max(0.0),
            h: (h - sw).max(0.0),
        };
        let (w64, h64) = (f64::from(w), f64::from(h));
        let mut fill = fill;
        let mut path = match kind.as_str() {
            "ellipse" => kurbo::Ellipse::new(
                (w64 / 2.0, h64 / 2.0),
                (f64::from(r.w) / 2.0, f64::from(r.h) / 2.0),
                0.0,
            )
            .to_path(0.05),
            "roundRect" => rect_path(r, 8.0),
            "triangle" => {
                let mut p = BezPath::new();
                p.move_to((w64 / 2.0, f64::from(r.y)));
                p.line_to((f64::from(r.x + r.w), f64::from(r.y + r.h)));
                p.line_to((f64::from(r.x), f64::from(r.y + r.h)));
                p.close_path();
                p
            }
            "line" | "arrow" => {
                fill = None;
                // Du format natif : diagonale montante. De Word : descendante, puis retournée.
                let (mut from, mut to) = if word_line {
                    ((0.0, 0.0), (w64, h64))
                } else {
                    ((0.0, h64), (w64, 0.0))
                };
                if on("flipH") {
                    (from.0, to.0) = (to.0, from.0);
                }
                if on("flipV") {
                    (from.1, to.1) = (to.1, from.1);
                }
                let mut p = BezPath::new();
                p.move_to(from);
                p.line_to(to);
                let head = f64::from(sw) * 3.0 + 3.0;
                let mut tip = |at: (f64, f64), tail: (f64, f64)| {
                    let angle = (at.1 - tail.1).atan2(at.0 - tail.0);
                    for side in [-0.42, 0.42] {
                        let a: f64 = angle + std::f64::consts::PI + side;
                        p.move_to(at);
                        p.line_to((at.0 + head * a.cos(), at.1 + head * a.sin()));
                    }
                };
                if kind == "arrow" || on("tail") {
                    tip(to, from);
                }
                if on("head") {
                    tip(from, to);
                }
                p
            }
            _ => rect_path(r, 0.0),
        };
        if let Some(angle) = get("rot").as_f64().filter(|a| a.is_finite()) {
            path.apply_affine(kurbo::Affine::rotate_about(
                angle.to_radians(),
                (w64 / 2.0, h64 / 2.0),
            ));
        }
        let mut items = vec![DisplayItem::Path {
            path,
            fill,
            stroke: (sw > 0.0).then_some((stroke, sw)),
        }];
        if let Some(text) = get("text").as_str() {
            let par = ParProps {
                align: Some("center".into()),
                ..Default::default()
            };
            let marks = self
                .sheet()
                .resolve_par(&Block::paragraph("normal", Vec::new()))
                .1;
            let para = self.shape_para(&[Inline::text(text)], &par, &marks, w, None, ctx);
            let total: f32 = para.lines.iter().map(|l| l.bottom - l.top).sum();
            let top = (h - total) / 2.0;
            for l in &para.lines {
                items.extend(l.items.iter().map(|i| i.moved(0.0, top)));
            }
        }
        (w, if word_line { h } else { h.max(sw) }, items)
    }

    /// `{"t":"textbox","width","height","fill","stroke","inset","anchor","float","blocks":[…]}`.
    fn text_box(&mut self, block: &Block, ctx: Ctx) -> Strip {
        let (w, h, items) = self.text_box_items(&block.extra, ctx);
        self.drawn(block, w, h, items, ctx)
    }

    fn text_box_items(
        &mut self,
        e: &serde_json::Map<String, Value>,
        ctx: Ctx,
    ) -> (f32, f32, Vec<DisplayItem>) {
        let get = |k: &str| e.get(k).cloned().unwrap_or_default();
        // Venue de Word : ses marges, et pas de contour s'il n'en a pas.
        let word = e.contains_key("inset");
        let w = num(&get("width"), 200.0, ctx.width.max(600.0)).max(if word { 6.0 } else { 30.0 });
        let color = |k: &str| get(k).as_str().and_then(|c| rgba(self.sheet(), c));
        let (fill, stroke) = (color("fill"), color("stroke"));
        let blocks: Blocks = serde_json::from_value::<Vec<Block>>(get("blocks"))
            .unwrap_or_default()
            .into_iter()
            .map(Arc::new)
            .collect();
        let inset = get("inset");
        let side = |i: usize| inset.get(i).map_or(7.0, |v| num(v, 7.0, 200.0));
        let [top, right, bottom, left] = [side(0), side(1), side(2), side(3)];
        let inner = Ctx {
            wrap: None,
            width: (w - left - right).max(4.0),
            zone: Zone::Frozen,
            in_cell: true,
            depth: ctx.depth + 1,
            ..ctx
        };
        let strips = self.blocks(&blocks, inner);
        for b in &blocks {
            self.cache.remove(&(Arc::as_ptr(b) as usize));
        }
        let (content, mut stacked) = stack(strips, top);
        let given = num(&get("height"), 0.0, (ctx.height - 24.0).max(0.0));
        let h: f32 = if word && given > 0.0 {
            given
        } else {
            (content + top + bottom).max(given)
        };
        let spare = (h - content - top - bottom).max(0.0);
        let shift = match get("anchor").as_str() {
            Some("ctr") => spare / 2.0,
            Some("b") => spare,
            _ => 0.0,
        };
        for s in &mut stacked {
            s.1 += shift;
        }
        let rect = Rect {
            x: 0.5,
            y: 0.5,
            w: w - 1.0,
            h: h - 1.0,
        };
        let line = if word {
            stroke.map(|c| (c, num(&get("strokeWidth"), 0.75, 24.0)))
        } else {
            Some((stroke.unwrap_or([0x19, 0x32, 0x5B, 255]), 0.75))
        };
        let mut items = vec![DisplayItem::Path {
            path: rect_path(rect, 0.0),
            fill,
            stroke: line,
        }];
        let mut lines = Vec::new();
        draw_column(&stacked, left, &mut items, &mut lines);
        (w, h, items)
    }

    /// Composant ou bloc inconnu : un cadre qui le dit. Le bloc reste intact dans le document.
    fn unknown(&mut self, block: &Block, t: &str, ctx: Ctx) -> Strip {
        let name = block
            .extra
            .get("alt")
            .and_then(Value::as_str)
            .map_or_else(|| format!("Bloc « {t} » non affiché"), str::to_string);
        let par = ParProps {
            align: Some("center".into()),
            ..Default::default()
        };
        let marks = Marks {
            size: Some(9.0),
            color: Some("@muted".into()),
            ..Default::default()
        };
        let para = self.shape_para(&[Inline::text(name)], &par, &marks, ctx.width, None, ctx);
        let mut items = vec![DisplayItem::Path {
            path: rect_path(
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w: ctx.width,
                    h: 48.0,
                },
                0.0,
            ),
            fill: Some([0xF4, 0xF5, 0xF7, 255]),
            stroke: None,
        }];
        for l in &para.lines {
            items.extend(l.items.iter().map(|i| i.moved(0.0, 18.0 - l.top)));
        }
        self.drawn(block, ctx.width, 48.0, items, ctx)
    }

    /// Bloc qui existe encore : le reste du cache s'oublie.
    pub fn retain_cache(&mut self) {
        self.cache.retain(|_, c| Arc::strong_count(&c.block) > 1);
    }
}
