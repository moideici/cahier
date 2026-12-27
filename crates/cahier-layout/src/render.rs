//! Tramage d'une page par le processeur : l'écran, la vignette, le PNG et le banc d'essai
//! passent par ici.

use vello_cpu::kurbo::{Affine, Line, Rect, Shape, Stroke};
use vello_cpu::peniko::{Color, ImageSampler};
use vello_cpu::{Glyph, Image, ImageSource, Pixmap, RenderContext, Resources};

use crate::{DisplayItem, Page};

fn color(c: crate::Color) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], c[3])
}

fn stroke(width: f32, dash: Option<(f32, f32)>) -> Stroke {
    let mut s = Stroke::new(width.into());
    if let Some((on, off)) = dash {
        s = s.with_dashes(0.0, [f64::from(on), f64::from(off)]);
    }
    s
}

/// Dessine une page (fond compris) dans un contexte existant. `base` place la page : échelle et
/// décalage en pixels. La transformation du contexte est laissée modifiée.
pub fn draw(ctx: &mut RenderContext, resources: &mut Resources, page: &Page, base: Affine) {
    ctx.set_transform(base);
    ctx.set_paint(color(page.background));
    ctx.fill_rect(&Rect::new(0.0, 0.0, page.width.into(), page.height.into()));
    for item in &page.items {
        ctx.set_transform(base);
        match item {
            DisplayItem::Glyphs {
                font,
                size,
                color: c,
                coords,
                skew,
                glyphs,
            } => {
                // Un emoji ignore la couleur du texte : estompé, c'est un calque qui le voile.
                let veil = c[3] < 255
                    && crate::text::emoji_data().is_some_and(|e| e.data.len() == font.data.len());
                if veil {
                    ctx.push_opacity_layer(f32::from(c[3]) / 255.0);
                    ctx.set_paint(color([c[0], c[1], c[2], 255]));
                } else {
                    ctx.set_paint(color(*c));
                }
                let mut run = ctx
                    .glyph_run(resources, font)
                    .font_size(*size)
                    .normalized_coords(coords)
                    .hint(false);
                if let Some(a) = skew {
                    run = run.glyph_transform(Affine::skew(f64::from(a.to_radians().tan()), 0.0));
                }
                let _ = run.fill_glyphs(glyphs.iter().map(|&(id, x, y)| Glyph { id, x, y }));
                if veil {
                    ctx.pop_layer();
                }
            }
            DisplayItem::Rect { rect: r, color: c } => {
                ctx.set_paint(color(*c));
                ctx.fill_rect(&Rect::new(
                    r.x.into(),
                    r.y.into(),
                    (r.x + r.w).into(),
                    (r.y + r.h).into(),
                ));
            }
            DisplayItem::Line {
                from,
                to,
                width,
                color: c,
                dash,
            } => {
                ctx.set_paint(color(*c));
                ctx.set_stroke(stroke(*width, *dash));
                ctx.stroke_path(
                    &Line::new(
                        (f64::from(from.0), f64::from(from.1)),
                        (f64::from(to.0), f64::from(to.1)),
                    )
                    .to_path(0.1),
                );
            }
            DisplayItem::Path {
                path,
                fill,
                stroke: line,
            } => {
                if let Some(c) = fill {
                    ctx.set_paint(color(*c));
                    ctx.fill_path(path);
                }
                if let Some((c, width)) = line {
                    ctx.set_paint(color(*c));
                    ctx.set_stroke(stroke(*width, None));
                    ctx.stroke_path(path);
                }
            }
            DisplayItem::Image { src, rect, look } => {
                let Some(pix) = page.images.get(src) else {
                    continue;
                };
                let (w, h) = (f64::from(pix.width()), f64::from(pix.height()));
                let [l, t, r, b] = look.crop.map(f64::from);
                let part = Rect::new(l * w, t * h, (1.0 - r) * w, (1.0 - b) * h);
                let center = (
                    f64::from(rect.x + rect.w / 2.0),
                    f64::from(rect.y + rect.h / 2.0),
                );
                ctx.set_transform(
                    base * Affine::rotate_about(
                        f64::from(look.rot).to_radians(),
                        vello_cpu::kurbo::Point::new(center.0, center.1),
                    ) * Affine::translate((rect.x.into(), rect.y.into()))
                        * Affine::scale_non_uniform(
                            f64::from(rect.w) / part.width(),
                            f64::from(rect.h) / part.height(),
                        )
                        * Affine::translate((-part.x0, -part.y0)),
                );
                ctx.set_paint(Image {
                    image: ImageSource::Pixmap(pix.clone()),
                    sampler: ImageSampler::default(),
                });
                ctx.fill_rect(&part);
            }
        }
    }
}

/// Trame une page à `scale` pixels par point.
pub fn page(page: &Page, scale: f32) -> Pixmap {
    let w = (page.width * scale).round().max(1.0) as u16;
    let h = (page.height * scale).round().max(1.0) as u16;
    let mut ctx = RenderContext::new(w, h);
    let mut resources = Resources::new();
    draw(
        &mut ctx,
        &mut resources,
        page,
        Affine::scale(f64::from(scale)),
    );
    let mut pix = Pixmap::new(w, h);
    ctx.flush();
    ctx.render(&mut pix, &mut resources);
    pix
}
