//! PDF écrit à partir des mêmes éléments que l'écran : mêmes positions, polices embarquées
//! (sous-ensembles), texte sélectionnable.
//!
//! La liste d'affichage ne garde que les numéros de glyphes : le texte est retrouvé par la table
//! `cmap` de chaque police. Un glyphe sans caractère propre (variante de taille d'un signe de
//! maths) se dessine mais ne se copie pas.

use std::collections::HashMap;

use krilla::color::rgb;
use krilla::geom::{PathBuilder, Point, Size, Transform};
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::{Fill, Stroke, StrokeDash};
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph};
use vello_cpu::kurbo::PathEl;

use crate::{Color, DisplayItem, Page};

struct Face {
    font: Font,
    chars: HashMap<u32, char>,
}

fn chars_of(data: &[u8], index: u32) -> HashMap<u32, char> {
    let mut map = HashMap::new();
    let Ok(face) = ttf_parser::Face::parse(data, index) else {
        return map;
    };
    let Some(cmap) = face.tables().cmap else {
        return map;
    };
    for table in cmap.subtables {
        if !table.is_unicode() {
            continue;
        }
        table.codepoints(|cp| {
            if let (Some(g), Some(c)) = (table.glyph_index(cp), char::from_u32(cp)) {
                // Plusieurs caractères pour un glyphe : le plus petit est le plus ordinaire
                // (espace plutôt qu'espace insécable).
                let at = map.entry(u32::from(g.0)).or_insert(c);
                *at = (*at).min(c);
            }
        });
    }
    map
}

fn opacity(c: Color) -> NormalizedF32 {
    NormalizedF32::new(f32::from(c[3]) / 255.0).unwrap_or(NormalizedF32::ONE)
}

fn fill(c: Color) -> Fill {
    Fill {
        paint: rgb::Color::new(c[0], c[1], c[2]).into(),
        opacity: opacity(c),
        ..Fill::default()
    }
}

fn stroke(c: Color, width: f32, dash: Option<(f32, f32)>) -> Stroke {
    Stroke {
        paint: rgb::Color::new(c[0], c[1], c[2]).into(),
        opacity: opacity(c),
        width,
        dash: dash.map(|(on, off)| StrokeDash {
            array: vec![on, off],
            offset: 0.0,
        }),
        ..Stroke::default()
    }
}

fn paint(s: &mut Surface, f: Option<Fill>, line: Option<Stroke>, path: PathBuilder) {
    // Sans fond ni trait, `krilla` remplirait en noir : une forme invisible doit le rester.
    if f.is_none() && line.is_none() {
        return;
    }
    if let Some(p) = path.finish() {
        s.set_fill(f);
        s.set_stroke(line);
        s.draw_path(&p);
        s.set_stroke(None);
    }
}

fn rectangle(x: f32, y: f32, w: f32, h: f32) -> PathBuilder {
    let mut pb = PathBuilder::new();
    pb.move_to(x, y);
    pb.line_to(x + w, y);
    pb.line_to(x + w, y + h);
    pb.line_to(x, y + h);
    pb.close();
    pb
}

fn item(s: &mut Surface, page: &Page, it: &DisplayItem, faces: &mut HashMap<(u64, u32), Face>) {
    match it {
        DisplayItem::Glyphs {
            font,
            size,
            color,
            skew,
            glyphs,
            ..
        } => {
            let key = (font.data.id(), font.index);
            if let std::collections::hash_map::Entry::Vacant(slot) = faces.entry(key) {
                let Some(loaded) = Font::new(font.data.data().to_vec().into(), font.index) else {
                    return;
                };
                slot.insert(Face {
                    font: loaded,
                    chars: chars_of(font.data.data(), font.index),
                });
            }
            let face = &faces[&key];
            let Some(&(_, x0, y0)) = glyphs.first() else {
                return;
            };
            let mut text = String::new();
            let mut out = Vec::with_capacity(glyphs.len());
            for (i, &(id, x, y)) in glyphs.iter().enumerate() {
                let start = text.len();
                if let Some(&c) = face.chars.get(&id) {
                    text.push(c);
                }
                let next = glyphs.get(i + 1).map_or(x, |g| g.1);
                out.push(KrillaGlyph {
                    glyph_id: GlyphId::new(id),
                    text_range: start..text.len(),
                    x_advance: (next - x) / size,
                    x_offset: 0.0,
                    y_offset: (y0 - y) / size,
                    y_advance: 0.0,
                    location: None,
                });
            }
            s.set_fill(Some(fill(*color)));
            s.set_stroke(None);
            if let Some(a) = skew {
                // L'italique de synthèse penche autour de la ligne de base.
                let k = a.to_radians().tan();
                s.push_transform(&Transform::from_row(1.0, 0.0, -k, 1.0, k * y0, 0.0));
            }
            s.draw_glyphs(
                Point::from_xy(x0, y0),
                &out,
                face.font.clone(),
                &text,
                *size,
                false,
            );
            if skew.is_some() {
                s.pop();
            }
        }
        DisplayItem::Rect { rect: r, color } => {
            paint(s, Some(fill(*color)), None, rectangle(r.x, r.y, r.w, r.h));
        }
        DisplayItem::Line {
            from,
            to,
            width,
            color,
            dash,
        } => {
            let mut pb = PathBuilder::new();
            pb.move_to(from.0, from.1);
            pb.line_to(to.0, to.1);
            paint(s, None, Some(stroke(*color, *width, *dash)), pb);
        }
        DisplayItem::Path {
            path,
            fill: f,
            stroke: line,
        } => {
            let mut pb = PathBuilder::new();
            let p = |p: vello_cpu::kurbo::Point| (p.x as f32, p.y as f32);
            for el in path.elements() {
                match *el {
                    PathEl::MoveTo(a) => pb.move_to(p(a).0, p(a).1),
                    PathEl::LineTo(a) => pb.line_to(p(a).0, p(a).1),
                    PathEl::QuadTo(a, b) => pb.quad_to(p(a).0, p(a).1, p(b).0, p(b).1),
                    PathEl::CurveTo(a, b, c) => {
                        pb.cubic_to(p(a).0, p(a).1, p(b).0, p(b).1, p(c).0, p(c).1);
                    }
                    PathEl::ClosePath => pb.close(),
                }
            }
            paint(s, f.map(fill), line.map(|(c, w)| stroke(c, w, None)), pb);
        }
        DisplayItem::Image { src, rect, look } => {
            let Some(pix) = page.images.get(src) else {
                return;
            };
            let (w, h) = (u32::from(pix.width()), u32::from(pix.height()));
            let mut data = Vec::with_capacity(pix.data().len() * 4);
            for p in pix.data() {
                // La page tramée est prémultipliée, le PDF veut l'alpha droit.
                let straight = |c: u8| {
                    (u16::from(c) * 255)
                        .checked_div(u16::from(p.a))
                        .map_or(0, |v| v.min(255) as u8)
                };
                data.extend([straight(p.r), straight(p.g), straight(p.b), p.a]);
            }
            let [l, t, r, b] = look.crop;
            // L'image entière, débordant du cadre de ce qui est rogné.
            let (fw, fh) = (rect.w / (1.0 - l - r), rect.h / (1.0 - t - b));
            if let Some(size) = Size::from_wh(fw, fh) {
                let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
                let (sin, cos) = look.rot.to_radians().sin_cos();
                let turned = look.rot != 0.0;
                if turned {
                    s.push_transform(&Transform::from_row(
                        cos,
                        sin,
                        -sin,
                        cos,
                        cx - cos * cx + sin * cy,
                        cy - sin * cx - cos * cy,
                    ));
                }
                let cropped = look.crop != [0.0; 4];
                if cropped && let Some(frame) = rectangle(rect.x, rect.y, rect.w, rect.h).finish() {
                    s.push_clip_path(&frame, &krilla::paint::FillRule::NonZero);
                }
                s.push_transform(&Transform::from_translate(rect.x - l * fw, rect.y - t * fh));
                s.draw_image(krilla::image::Image::from_rgba8(data, w, h), size);
                s.pop();
                if cropped {
                    s.pop();
                }
                if turned {
                    s.pop();
                }
            }
        }
    }
}

/// Une page PDF par page mise en page, aux mêmes dimensions en points.
pub fn export(pages: &[Page]) -> Result<Vec<u8>, String> {
    let mut doc = krilla::Document::new();
    let mut faces = HashMap::new();
    for page in pages {
        let settings =
            PageSettings::from_wh(page.width, page.height).ok_or("dimensions de page invalides")?;
        let mut p = doc.start_page_with(settings);
        let mut s = p.surface();
        if page.background != [255; 4] {
            paint(
                &mut s,
                Some(fill(page.background)),
                None,
                rectangle(0.0, 0.0, page.width, page.height),
            );
        }
        for it in &page.items {
            item(&mut s, page, it, &mut faces);
        }
        s.finish();
        p.finish();
    }
    doc.finish().map_err(|e| format!("PDF impossible : {e:?}"))
}
