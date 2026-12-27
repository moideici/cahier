//! Le document à l'écran : mise en page gardée, pages tramées, défilement, géométrie.

use std::collections::HashMap;
use std::rc::Rc;

use cahier_core::{Pos, Selection};
use cahier_layout::{DocLayout, Options, render};
use vello_cpu::Pixmap;
use vello_cpu::kurbo::BezPath;
use vello_cpu::peniko::color::PremulRgba8;

use crate::App;
use crate::canvas::{Canvas, R};
use crate::theme;

#[derive(Default)]
pub struct Cache {
    key: Option<(u64, bool, Option<Pos>)>,
    layout: Rc<DocLayout>,
    pages: HashMap<(usize, u32), Rc<Pixmap>>,
}

impl App {
    /// Pixels logiques par point.
    pub(crate) fn ppt(&self) -> f32 {
        self.zoom / 100.0 * 96.0 / 72.0
    }

    pub(crate) fn layout_now(&mut self) -> Rc<DocLayout> {
        let focus = &self.editor.selection().focus;
        // Seul un curseur d'équation, d'en-tête ou de pied change l'apparence des pages.
        let special = focus.math.is_some()
            || self
                .editor
                .doc
                .path(&focus.block)
                .is_some_and(|p| !matches!(p.root, cahier_core::position::Root::Body(_)));
        let context = special.then(|| {
            let mut p = focus.clone();
            p.math = p.math.map(|_| Default::default());
            p
        });
        let key = (self.editor.revision(), self.show_marks, context);
        if self.cache.key.as_ref() != Some(&key) {
            let options = Options {
                show_marks: self.show_marks,
                show_comments: true,
                focus: Some(focus.clone()),
            };
            self.cache.layout = Rc::new(self.layout.layout(&self.editor.doc, &options));
            self.cache.pages.clear();
            self.cache.key = Some(key);
        }
        self.cache.layout.clone()
    }

    /// Zone où les pages défilent.
    pub(crate) fn doc_area(&self) -> R {
        let mut top = theme::TITLE_H;
        if !self.focus {
            top += theme::TABS_H;
            if self.ribbon {
                top += theme::RIBBON_H;
            }
        }
        let left = if self.nav { theme::NAV_W } else { 0.0 };
        R::new(
            left,
            top,
            (self.width - left).max(1.0),
            (self.height - top - theme::STATUS_H).max(1.0),
        )
    }

    /// Place de chaque page à l'écran, défilement compris.
    pub(crate) fn page_rects(&mut self) -> Vec<R> {
        let layout = self.layout_now();
        let area = self.doc_area();
        let k = self.ppt();
        let widest = layout.pages.iter().map(|p| p.width * k).fold(0.0, f32::max);
        let content = widest.max(area.w - 2.0 * theme::PAGE_GAP) + 2.0 * theme::PAGE_GAP;
        let mut y = area.y + theme::PAGE_GAP - self.scroll.1;
        layout
            .pages
            .iter()
            .map(|p| {
                let (w, h) = (p.width * k, p.height * k);
                let x = area.x + (content - w) / 2.0 - self.scroll.0;
                // Sur la grille des pixels : la page tramée est posée texel pour pixel.
                let snap = |v: f32| (v * self.scale).round() / self.scale;
                let r = R::new(snap(x), snap(y), w, h);
                y += h + theme::PAGE_GAP;
                r
            })
            .collect()
    }

    pub(crate) fn content_size(&mut self) -> (f32, f32) {
        let layout = self.layout_now();
        let k = self.ppt();
        let w = layout.pages.iter().map(|p| p.width * k).fold(0.0, f32::max);
        let h: f32 = layout
            .pages
            .iter()
            .map(|p| p.height * k + theme::PAGE_GAP)
            .sum();
        (w + 2.0 * theme::PAGE_GAP, h + theme::PAGE_GAP)
    }

    pub(crate) fn clamp_scroll(&mut self) {
        let (w, h) = self.content_size();
        let area = self.doc_area();
        self.scroll.0 = self.scroll.0.clamp(0.0, (w - area.w).max(0.0));
        self.scroll.1 = self.scroll.1.clamp(0.0, (h - area.h).max(0.0));
    }

    pub(crate) fn set_zoom(&mut self, percent: f32) {
        let old = self.zoom;
        self.zoom = percent.round().clamp(10.0, 500.0);
        self.scroll.1 *= self.zoom / old;
        self.cache.pages.clear();
        self.clamp_scroll();
    }

    /// « Largeur de page » et « Page entière » de la boîte Zoom de Word.
    pub(crate) fn zoom_to_fit(&mut self, whole: bool) {
        let layout = self.layout_now();
        let area = self.doc_area();
        let Some(page) = layout.pages.first() else {
            return;
        };
        let points = 96.0 / 72.0;
        let mut zoom = (area.w - 2.0 * theme::PAGE_GAP - 14.0) / (page.width * points) * 100.0;
        if whole {
            zoom = zoom.min((area.h - 2.0 * theme::PAGE_GAP) / (page.height * points) * 100.0);
        }
        let (page, _) = self.caret_page();
        self.set_zoom(zoom.floor());
        // La page du curseur, entière, à l'écran.
        if whole && let Some(r) = self.page_rects().get(page - 1).copied() {
            self.scroll.1 += r.y - (self.doc_area().y + theme::PAGE_GAP);
            self.clamp_scroll();
        }
    }

    /// Position du document sous un point de l'écran (page la plus proche).
    pub(crate) fn pos_at(&mut self, x: f32, y: f32) -> Option<Pos> {
        let rects = self.page_rects();
        let layout = self.layout_now();
        let k = self.ppt();
        let distance = |r: &R| (r.y - y).max(y - r.bottom()).max(0.0);
        let (i, r) = rects
            .iter()
            .enumerate()
            .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))?;
        let px = (x - r.x).clamp(0.0, r.w) / k;
        let py = (y - r.y).clamp(0.0, r.h) / k;
        layout.hit(i, px, py)
    }

    /// Double-clic dans la marge du haut ou du bas : l'en-tête ou le pied.
    pub(crate) fn margin_double_click(&mut self, x: f32, y: f32) -> bool {
        let Some(command) = self.margin_at(x, y) else {
            return false;
        };
        self.act(command, &serde_json::Value::Null);
        true
    }

    /// La marge sous un point de l'écran : la commande qui ouvre son en-tête ou son pied.
    pub(crate) fn margin_at(&mut self, x: f32, y: f32) -> Option<&'static str> {
        let rects = self.page_rects();
        let layout = self.layout_now();
        let k = self.ppt();
        for (i, r) in rects.iter().enumerate() {
            if !r.contains(x, y) {
                continue;
            }
            let Some(section) = self.editor.doc.sections.get(layout.pages[i].section) else {
                continue;
            };
            let m = section.page.margins;
            let py = (y - r.y) / k;
            return if py < m[0] as f32 {
                Some("header.edit")
            } else if py > r.h / k - m[2] as f32 {
                Some("footer.edit")
            } else {
                None
            };
        }
        None
    }

    /// Le curseur à l'écran.
    pub(crate) fn caret_screen(&mut self) -> Option<R> {
        let rects = self.page_rects();
        let layout = self.layout_now();
        let k = self.ppt();
        let c = layout.caret(&self.editor.selection().focus)?;
        let r = rects.get(c.page)?;
        Some(R::new(
            r.x + c.x * k,
            r.y + c.top * k,
            1.5,
            (c.bottom - c.top) * k,
        ))
    }

    pub(crate) fn reveal_caret(&mut self) {
        let area = self.doc_area();
        let Some(c) = self.caret_screen() else {
            self.clamp_scroll();
            return;
        };
        let margin = 24.0_f32.min(area.h / 4.0);
        if c.y < area.y + margin {
            self.scroll.1 -= area.y + margin - c.y;
        } else if c.bottom() > area.bottom() - margin {
            self.scroll.1 += c.bottom() - (area.bottom() - margin);
        }
        if c.x < area.x + margin {
            self.scroll.0 -= area.x + margin - c.x;
        } else if c.x > area.right() - margin {
            self.scroll.0 += c.x - (area.right() - margin);
        }
        self.clamp_scroll();
    }

    pub(crate) fn reveal_at_top(&mut self) {
        let area = self.doc_area();
        if let Some(c) = self.caret_screen() {
            self.scroll.1 += c.y - (area.y + 40.0);
            self.clamp_scroll();
        }
    }

    /// Cadre des pages, sélection, résultats et curseur (la page elle-même est posée dessous).
    pub(crate) fn paint_document(&mut self, c: &mut Canvas) {
        let rects = self.page_rects();
        let layout = self.layout_now();
        let k = self.ppt();
        let area = self.doc_area();
        let on_screen = |r: &R| r.bottom() > area.y && r.y < area.bottom();
        let h = c.hairline();
        for r in rects.iter().filter(|r| on_screen(r)) {
            c.frame(
                R::new(r.x - h, r.y - h, r.w + 2.0 * h, r.h + 2.0 * h),
                0.0,
                theme::RULE,
            );
        }
        let paint = |c: &mut Canvas, selection: &Selection, color, tight| {
            let found = if tight {
                layout.found(selection)
            } else {
                layout.selection(selection)
            };
            for (page, s) in found {
                if let Some(r) = rects.get(page) {
                    c.rect(
                        R::new(r.x + s.x * k, r.y + s.y * k, s.w * k, s.h * k),
                        color,
                    );
                }
            }
        };
        if self.nav && self.nav_results {
            for s in &self.search.results {
                paint(c, s, theme::FOUND, true);
            }
        }
        if c.drawing() {
            self.paint_mistakes(c, &layout, &rects);
        }
        let selection = self.editor.selection().clone();
        let image = self.editor.selected_image().is_some();
        if !selection.is_caret() && !image {
            paint(c, &selection, theme::SELECTION, false);
        }
        if let Some(caret) = self.caret_screen() {
            if selection.is_caret() && self.dialog.is_none() && !self.search_focus {
                let w = c.hairline().max((self.zoom / 100.0).round());
                c.rect(R::new(caret.x, caret.y, w, caret.h), theme::INK);
            }
            if let Some((word, rest)) = self.pending_completion()
                && self.menu.is_none()
                && self.dialog.is_none()
            {
                let font = crate::canvas::Font::new(theme::UI, 12.0);
                let label = format!("{word}{rest}   Entrée");
                let w = c.text.width(&label, font) + 20.0;
                let b = R::new(caret.x - 10.0, caret.y - 30.0, w, 24.0);
                c.shadow(b, 4.0);
                c.round(b, 4.0, theme::PAPER);
                c.frame(b, 4.0, theme::RULE);
                c.text(&label, b.x + 10.0, b.y + 12.0, font, theme::INK);
            }
            if !self.compose.is_empty() {
                let font = crate::canvas::Font::new(theme::UI, 14.0);
                let width = c.text.width(&self.compose, font);
                let r = R::new(caret.x, caret.y, width + 4.0, caret.h);
                c.rect(r, theme::PAPER);
                c.text(
                    &self.compose,
                    caret.x + 2.0,
                    caret.y + caret.h / 2.0,
                    font,
                    theme::INK,
                );
                c.rect(R::new(r.x, r.bottom() - 1.0, r.w, 1.0), theme::NAVY);
            }
        }
        self.paint_picture(c);
    }

    /// Les soulignements ondulés de Word : rouge pour l'orthographe, bleu pour un mot répété.
    /// À l'écran seulement, jamais dans le PDF.
    fn paint_mistakes(&mut self, c: &mut Canvas, layout: &DocLayout, rects: &[R]) {
        let area = self.doc_area();
        let k = self.ppt();
        let mut blocks: Vec<&str> = Vec::new();
        for line in &layout.lines {
            let Some(page) = rects.get(line.page) else {
                continue;
            };
            let y = page.y + line.top * k;
            if y < area.bottom()
                && page.y + line.bottom * k > area.y
                && !blocks.contains(&line.block.as_str())
            {
                blocks.push(&line.block);
            }
        }
        for id in blocks {
            for m in self.underlined(id) {
                let color = if m.grammar || m.repeated {
                    [0x2F, 0x5F, 0xD0, 255]
                } else {
                    [0xE0, 0x1E, 0x25, 255]
                };
                let word = Selection {
                    anchor: Pos::new(&m.block, m.from),
                    focus: Pos::new(&m.block, m.to),
                };
                for (page, s) in layout.found(&word) {
                    let Some(r) = rects.get(page) else {
                        continue;
                    };
                    let (x0, x1) = (r.x + s.x * k, r.x + (s.x + s.w) * k);
                    let y = f64::from(r.y + (s.y + s.h) * k);
                    // Une dent tous les 2 pixels, comme le trait de Word.
                    let step = 2.0 * f64::from(self.zoom / 100.0).max(1.0);
                    let (mut x, mut up) = (f64::from(x0), false);
                    let mut wave = BezPath::new();
                    wave.move_to((x, y));
                    while x < f64::from(x1) {
                        x = (x + step).min(f64::from(x1));
                        up = !up;
                        wave.line_to((x, if up { y - step * 0.9 } else { y }));
                    }
                    c.stroke_path(&wave, 0.9 * (self.zoom / 100.0).max(1.0), color);
                }
            }
        }
    }

    /// Ce qui est à l'écran à cet instant, à `self.scale`.
    pub fn render(&mut self) -> Pixmap {
        match self.splash.at() {
            Some(t) => self.render_splash(t),
            None => self.render_window(),
        }
    }

    /// La fenêtre entière telle qu'elle serait affichée, à `self.scale`.
    pub(crate) fn render_window(&mut self) -> Pixmap {
        let scale = self.scale;
        let w = (self.width * scale).round().clamp(1.0, 16000.0) as u16;
        let h = (self.height * scale).round().clamp(1.0, 16000.0) as u16;
        let mut out = Pixmap::new(w, h);
        let [r, g, b, _] = theme::DESK;
        out.data_mut().fill(PremulRgba8 { r, g, b, a: 255 });
        if self.tab != crate::scene::Tab::File {
            self.paint_pages(&mut out);
        }
        let overlay = self.paint_chrome(w, h);
        for (dst, src) in out.data_mut().iter_mut().zip(overlay.data()) {
            match src.a {
                0 => {}
                255 => *dst = *src,
                a => {
                    let keep = u16::from(255 - a);
                    let mix =
                        |d: u8, s: u8| s.saturating_add(((u16::from(d) * keep + 127) / 255) as u8);
                    *dst = PremulRgba8 {
                        r: mix(dst.r, src.r),
                        g: mix(dst.g, src.g),
                        b: mix(dst.b, src.b),
                        a: 255,
                    };
                }
            }
        }
        out
    }

    fn paint_pages(&mut self, out: &mut Pixmap) {
        let rects = self.page_rects();
        let layout = self.layout_now();
        let area = self.doc_area();
        let scale = self.scale;
        let k = self.ppt() * scale;
        let (width, height) = (i64::from(out.width()), i64::from(out.height()));
        for (i, r) in rects.iter().enumerate() {
            if r.bottom() <= area.y || r.y >= area.bottom() {
                continue;
            }
            let pix = self
                .cache
                .pages
                .entry((i, k.to_bits()))
                .or_insert_with(|| Rc::new(render::page(&layout.pages[i], k)))
                .clone();
            let (x0, y0) = ((r.x * scale).round() as i64, (r.y * scale).round() as i64);
            let pw = i64::from(pix.width());
            for row in 0..i64::from(pix.height()) {
                let y = y0 + row;
                if y < 0 || y >= height {
                    continue;
                }
                let from = x0.max(0);
                let to = (x0 + pw).min(width);
                if from >= to {
                    continue;
                }
                let n = (to - from) as usize;
                let src = (row * pw + from - x0) as usize;
                let dst = (y * width + from) as usize;
                out.data_mut()[dst..dst + n].copy_from_slice(&pix.data()[src..src + n]);
            }
        }
        // Ne garder que les pages visibles et leurs voisines.
        if self.cache.pages.len() > 12 {
            self.cache.pages.clear();
        }
    }
}
