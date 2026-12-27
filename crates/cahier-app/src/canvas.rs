//! Peinture de l'interface (Vello CPU) en pixels logiques : formes, texte (Parley), icônes.
//!
//! Un canevas « muet » (`Canvas::measure`) ne dessine rien : la même fonction qui peint l'écran
//! donne ainsi les zones cliquables.

use std::collections::HashMap;
use std::rc::Rc;

use cahier_layout::fonts;
use parley::{
    FontContext, FontFamily, FontStyle, FontWeight, Layout, LayoutContext, PositionedLayoutItem,
    StyleProperty,
};
use vello_cpu::kurbo::{Affine, BezPath, Cap, Join, Line, Rect, RoundedRect, Shape, Stroke};
use vello_cpu::peniko::{Color, FontData, ImageSampler};
use vello_cpu::{Glyph, Image, ImageSource, Pixmap, RenderContext, Resources};

use crate::theme::Rgba;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> R {
        R { x, y, w, h }
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn inset(&self, d: f32) -> R {
        R::new(
            self.x + d,
            self.y + d,
            (self.w - 2.0 * d).max(0.0),
            (self.h - 2.0 * d).max(0.0),
        )
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Font<'a> {
    pub family: &'a str,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
}

impl<'a> Font<'a> {
    pub fn new(family: &'a str, size: f32) -> Font<'a> {
        Font {
            family,
            size,
            bold: false,
            italic: false,
        }
    }
    pub fn bold(mut self) -> Font<'a> {
        self.bold = true;
        self
    }
}

type TextKey = (String, String, u32, bool, bool);

/// Polices et textes déjà mis en page, gardés d'une image à l'autre.
pub struct TextKit {
    fonts: FontContext,
    cx: LayoutContext<()>,
    cache: HashMap<TextKey, Rc<Layout<()>>>,
    families: Vec<String>,
}

impl Default for TextKit {
    fn default() -> Self {
        TextKit {
            fonts: fonts::context(),
            cx: LayoutContext::new(),
            cache: HashMap::new(),
            families: Vec::new(),
        }
    }
}

impl TextKit {
    /// Les polices disponibles, triées.
    pub fn families(&mut self) -> &[String] {
        if self.families.is_empty() {
            let mut names: Vec<String> = self
                .fonts
                .collection
                .family_names()
                .filter(|n| !n.starts_with('@'))
                .map(String::from)
                .collect();
            names.sort_by_key(|n| n.to_lowercase());
            names.dedup();
            self.families = names;
        }
        &self.families
    }

    fn layout(&mut self, text: &str, font: Font) -> Rc<Layout<()>> {
        let key = (
            text.to_string(),
            font.family.to_string(),
            (font.size * 100.0) as u32,
            font.bold,
            font.italic,
        );
        if let Some(l) = self.cache.get(&key) {
            return l.clone();
        }
        if self.cache.len() > 4000 {
            self.cache.clear();
        }
        let mut b = self.cx.ranged_builder(&mut self.fonts, text, 1.0, false);
        b.push_default(StyleProperty::FontFamily(FontFamily::Source(
            format!("\"{}\", \"IBM Plex Sans\"", font.family.replace('"', "")).into(),
        )));
        b.push_default(StyleProperty::FontSize(font.size));
        if font.bold {
            b.push_default(StyleProperty::FontWeight(FontWeight::new(700.0)));
        }
        if font.italic {
            b.push_default(StyleProperty::FontStyle(FontStyle::Italic));
        }
        let mut layout = b.build(text);
        layout.break_all_lines(None);
        let layout = Rc::new(layout);
        self.cache.insert(key, layout.clone());
        layout
    }

    pub fn width(&mut self, text: &str, font: Font) -> f32 {
        self.layout(text, font).full_width()
    }
}

struct Ink {
    ctx: RenderContext,
    res: Resources,
}

pub struct Canvas<'a> {
    ink: Option<Ink>,
    pub scale: f32,
    pub text: &'a mut TextKit,
    size: (u16, u16),
}

fn color(c: Rgba) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], c[3])
}

impl<'a> Canvas<'a> {
    pub fn new(text: &'a mut TextKit, w: u16, h: u16, scale: f32) -> Canvas<'a> {
        let mut ctx = RenderContext::new(w, h);
        ctx.set_transform(Affine::scale(f64::from(scale)));
        Canvas {
            ink: Some(Ink {
                ctx,
                res: Resources::new(),
            }),
            scale,
            text,
            size: (w, h),
        }
    }

    /// Ne dessine rien : mesure seulement.
    pub fn measure(text: &'a mut TextKit, scale: f32) -> Canvas<'a> {
        Canvas {
            ink: None,
            scale,
            text,
            size: (1, 1),
        }
    }

    pub fn drawing(&self) -> bool {
        self.ink.is_some()
    }

    pub fn finish(self) -> Pixmap {
        let mut pix = Pixmap::new(self.size.0, self.size.1);
        if let Some(mut ink) = self.ink {
            ink.ctx.flush();
            ink.ctx.render(&mut pix, &mut ink.res);
        }
        pix
    }

    /// Ramène une longueur sur la grille des pixels.
    pub fn snap(&self, v: f32) -> f64 {
        f64::from((v * self.scale).round()) / f64::from(self.scale)
    }

    /// Épaisseur d'un filet : un nombre entier de pixels.
    pub fn hairline(&self) -> f32 {
        self.scale.floor().max(1.0) / self.scale
    }

    fn snapped(&self, r: R) -> Rect {
        Rect::new(
            self.snap(r.x),
            self.snap(r.y),
            self.snap(r.x + r.w),
            self.snap(r.y + r.h),
        )
    }

    pub fn rect(&mut self, r: R, c: Rgba) {
        let rect = self.snapped(r);
        if let Some(i) = &mut self.ink {
            i.ctx.set_paint(color(c));
            i.ctx.fill_rect(&rect);
        }
    }

    pub fn round(&mut self, r: R, radius: f32, c: Rgba) {
        let rect = self.snapped(r);
        if let Some(i) = &mut self.ink {
            i.ctx.set_paint(color(c));
            i.ctx
                .fill_path(&RoundedRect::from_rect(rect, f64::from(radius)).to_path(0.05));
        }
    }

    /// Contour d'un filet, à l'intérieur de `r`.
    pub fn frame(&mut self, r: R, radius: f32, c: Rgba) {
        let t = f64::from(self.hairline());
        let rect = self.snapped(r).inset(-t / 2.0);
        self.stroke_path(
            &RoundedRect::from_rect(rect, f64::from(radius)).to_path(0.05),
            t as f32,
            c,
        );
    }

    pub fn shadow(&mut self, r: R, radius: f32) {
        let rect = self.snapped(r);
        if let Some(i) = &mut self.ink {
            i.ctx.set_paint(Color::from_rgba8(17, 22, 31, 38));
            i.ctx.fill_blurred_rounded_rect(
                &Rect::new(rect.x0, rect.y0 + 3.0, rect.x1, rect.y1 + 3.0),
                radius,
                8.0,
            );
        }
    }

    pub fn stroke_path(&mut self, path: &BezPath, width: f32, c: Rgba) {
        if let Some(i) = &mut self.ink {
            i.ctx.set_paint(color(c));
            i.ctx.set_stroke(
                Stroke::new(width.into())
                    .with_caps(Cap::Round)
                    .with_join(Join::Round),
            );
            i.ctx.stroke_path(path);
        }
    }

    pub fn dashed(&mut self, a: (f32, f32), b: (f32, f32), c: Rgba) {
        if let Some(i) = &mut self.ink {
            i.ctx.set_paint(color(c));
            i.ctx
                .set_stroke(Stroke::new(1.0).with_dashes(0.0, [2.0, 2.0]));
            i.ctx.stroke_path(
                &Line::new(
                    (f64::from(a.0), f64::from(a.1)),
                    (f64::from(b.0), f64::from(b.1)),
                )
                .to_path(0.1),
            );
        }
    }

    pub fn icon(&mut self, name: &str, x: f32, y: f32, size: f32, c: Rgba) {
        let at =
            Affine::translate((self.snap(x), self.snap(y))) * Affine::scale(f64::from(size) / 24.0);
        // Trait d'environ 1,4 px à 18 px, comme les icônes d'Office.
        let width = (size / 16.0).max(1.2);
        for path in crate::icons::paths(name) {
            self.stroke_path(&(at * path.clone()), width, c);
        }
    }

    /// Texte dont le milieu vertical est `cy`. Rend sa largeur.
    pub fn text(&mut self, s: &str, x: f32, cy: f32, font: Font, c: Rgba) -> f32 {
        let layout = self.text.layout(s, font);
        let width = layout.full_width();
        let top = cy - layout.height() / 2.0;
        let Some(i) = &mut self.ink else { return width };
        i.ctx.set_paint(color(c));
        for line in layout.lines() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(gr) = item else {
                    continue;
                };
                let run = gr.run();
                // La ligne de base tombe sur un pixel entier : le texte reste net.
                let base = ((top + gr.baseline()) * self.scale).round() / self.scale;
                let dy = base - gr.baseline();
                let x = (x * self.scale).round() / self.scale;
                let glyphs: Vec<Glyph> = gr
                    .positioned_glyphs()
                    .map(|g| Glyph {
                        id: g.id,
                        x: g.x + x,
                        y: g.y + dy,
                    })
                    .collect();
                let coords: Vec<i16> = run
                    .normalized_coords()
                    .iter()
                    .map(|c| c.to_bits())
                    .collect();
                let mut b = i
                    .ctx
                    .glyph_run(&mut i.res, run.font())
                    .font_size(run.font_size())
                    .normalized_coords(&coords)
                    .hint(true);
                if let Some(a) = run.synthesis().skew() {
                    b = b.glyph_transform(Affine::skew(f64::from(a.to_radians().tan()), 0.0));
                }
                let _ = b.fill_glyphs(glyphs.into_iter());
            }
        }
        width
    }

    pub fn text_center(&mut self, s: &str, cx: f32, cy: f32, font: Font, c: Rgba) {
        let w = self.text.width(s, font);
        self.text(s, cx - w / 2.0, cy, font, c);
    }

    /// Texte coupé avec « … » s'il dépasse `max`.
    pub fn text_clipped(&mut self, s: &str, x: f32, cy: f32, max: f32, font: Font, c: Rgba) {
        if self.text.width(s, font) <= max {
            self.text(s, x, cy, font, c);
            return;
        }
        let mut cut: String = s.to_string();
        while cut.pop().is_some() && self.text.width(&format!("{cut}…"), font) > max {}
        self.text(&format!("{cut}…"), x, cy, font, c);
    }

    /// Glyphes placés par leur numéro (aperçus d'équations).
    pub fn glyph(&mut self, font: &FontData, glyph: u32, x: f32, y: f32, size: f32, c: Rgba) {
        if let Some(i) = &mut self.ink {
            i.ctx.set_paint(color(c));
            let _ = i
                .ctx
                .glyph_run(&mut i.res, font)
                .font_size(size)
                .hint(false)
                .fill_glyphs(std::iter::once(Glyph { id: glyph, x, y }));
        }
    }

    /// Une image tramée d’avance, posée pixel pour pixel dans `r`.
    pub fn image(&mut self, pix: &std::sync::Arc<Pixmap>, r: R) {
        let (x, y) = (self.snap(r.x), self.snap(r.y));
        let scale = f64::from(self.scale);
        if let Some(i) = &mut self.ink {
            let (w, h) = (f64::from(pix.width()), f64::from(pix.height()));
            let base = Affine::scale(scale);
            i.ctx
                .set_transform(Affine::translate((x * scale, y * scale)));
            i.ctx.set_paint(Image {
                image: ImageSource::Pixmap(pix.clone()),
                sampler: ImageSampler::default(),
            });
            i.ctx.fill_rect(&Rect::new(0.0, 0.0, w, h));
            i.ctx.set_transform(base);
        }
    }

    pub fn fill_path(&mut self, path: &vello_cpu::kurbo::BezPath, c: Rgba) {
        let scale = f64::from(self.scale);
        if let Some(i) = &mut self.ink {
            i.ctx.set_transform(Affine::scale(scale));
            i.ctx.set_paint(color(c));
            i.ctx.fill_path(path);
        }
    }

    pub fn push_clip(&mut self, r: R) {
        let rect = self.snapped(r);
        if let Some(i) = &mut self.ink {
            i.ctx.push_clip_layer(&rect.to_path(0.1));
        }
    }

    pub fn pop_clip(&mut self) {
        if let Some(i) = &mut self.ink {
            i.ctx.pop_layer();
        }
    }
}
