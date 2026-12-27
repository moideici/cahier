//! Cadres de paragraphe (bordures et trame), comme ceux de Word.

use cahier_core::ParProps;
use cahier_core::model::Border;
use cahier_core::styles::StyleSheet;

use crate::text::rgba;
use crate::{Color, DisplayItem, Rect};

#[derive(Clone)]
struct Side {
    style: String,
    width: f32,
    space: f32,
    color: Color,
}

/// Un cadre et la place qu'il prend autour du texte.
#[derive(Clone)]
pub struct Frame {
    pub id: usize,
    pub x0: f32,
    pub x1: f32,
    /// Haut, droite, bas, gauche.
    sides: [Option<Side>; 4],
    fill: Option<Color>,
}

impl Frame {
    /// `None` : le paragraphe n'a ni bordure ni trame.
    pub fn new(sheet: &StyleSheet, par: &ParProps, width: f32, id: usize) -> Option<Frame> {
        let side = |b: Option<&Border>| {
            b.map(|b| Side {
                style: b.style.clone(),
                width: (b.width as f32).clamp(0.0, 24.0),
                space: (b.space.unwrap_or(0.0) as f32).clamp(0.0, 100.0),
                color: rgba(sheet, &b.color).unwrap_or([0, 0, 0, 255]),
            })
        };
        let borders = par.border.clone().unwrap_or_default();
        let sides = [
            side(borders.top.as_ref()),
            side(borders.right.as_ref()),
            side(borders.bottom.as_ref()),
            side(borders.left.as_ref()),
        ];
        let fill = par.shading.as_deref().and_then(|c| rgba(sheet, c));
        if fill.is_none() && sides.iter().all(Option::is_none) {
            return None;
        }
        let outer = |s: &Option<Side>| s.as_ref().map_or(0.0, |s| s.space + s.width);
        Some(Frame {
            id,
            x0: par.indent_left.unwrap_or(0.0) as f32 - outer(&sides[3]),
            x1: width - par.indent_right.unwrap_or(0.0) as f32 + outer(&sides[1]),
            sides,
            fill,
        })
    }

    pub fn pad_top(&self) -> f32 {
        self.sides[0].as_ref().map_or(0.0, |s| s.space + s.width)
    }

    pub fn pad_bottom(&self) -> f32 {
        self.sides[2].as_ref().map_or(0.0, |s| s.space + s.width)
    }

    /// Le cadre entre deux ordonnées, décalé de `dx`.
    pub fn draw(&self, dx: f32, y0: f32, y1: f32, out: &mut Vec<DisplayItem>) {
        let (x0, x1) = (self.x0 + dx, self.x1 + dx);
        if let Some(color) = self.fill {
            out.push(DisplayItem::Rect {
                rect: Rect {
                    x: x0,
                    y: y0,
                    w: x1 - x0,
                    h: y1 - y0,
                },
                color,
            });
        }
        for (i, side) in self.sides.iter().enumerate() {
            let Some(s) = side else { continue };
            if s.width <= 0.0 {
                continue;
            }
            let w = s.width;
            // Rectangle couvrant le trait, posé à l'intérieur du cadre.
            let r = match i {
                0 => Rect {
                    x: x0,
                    y: y0,
                    w: x1 - x0,
                    h: w,
                },
                1 => Rect {
                    x: x1 - w,
                    y: y0,
                    w,
                    h: y1 - y0,
                },
                2 => Rect {
                    x: x0,
                    y: y1 - w,
                    w: x1 - x0,
                    h: w,
                },
                _ => Rect {
                    x: x0,
                    y: y0,
                    w,
                    h: y1 - y0,
                },
            };
            let across = i % 2 == 0;
            let middle = |dash| {
                let (from, to) = if across {
                    ((r.x, r.y + w / 2.0), (r.x + r.w, r.y + w / 2.0))
                } else {
                    ((r.x + w / 2.0, r.y), (r.x + w / 2.0, r.y + r.h))
                };
                DisplayItem::Line {
                    from,
                    to,
                    width: w,
                    color: s.color,
                    dash,
                }
            };
            match s.style.as_str() {
                "dashed" => out.push(middle(Some((w * 2.5, w * 1.6)))),
                "dotted" => out.push(middle(Some((w, w * 1.6)))),
                "double" => {
                    let third = w / 3.0;
                    for k in [0.0, 2.0] {
                        let mut part = r;
                        if across {
                            part.y += third * k;
                            part.h = third;
                        } else {
                            part.x += third * k;
                            part.w = third;
                        }
                        out.push(DisplayItem::Rect {
                            rect: part,
                            color: s.color,
                        });
                    }
                }
                _ => out.push(DisplayItem::Rect {
                    rect: r,
                    color: s.color,
                }),
            }
        }
    }
}
