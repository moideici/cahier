//! Géométrie du document mis en page : curseur, clic, sélection, haut et bas.

use cahier_core::{MathPos, Pos, Selection};

use crate::text::{PlacedMath, TextLine};
use crate::{Caret, DocLayout, Rect};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Zone {
    #[default]
    Body,
    Header(usize),
    Footer(usize),
    /// Montré mais pas modifiable (contenu d'un encadré natif ou d'une zone de texte).
    Frozen,
}

/// Une ligne posée sur une page.
#[derive(Clone, Default)]
pub struct LineBox {
    pub block: String,
    pub page: usize,
    pub zone: Zone,
    pub top: f32,
    pub bottom: f32,
    pub baseline: f32,
    pub ascent: f32,
    pub descent: f32,
    /// Étendue horizontale qui répond au clic (colonne ou case).
    pub x0: f32,
    pub x1: f32,
    /// Positions du curseur sur la ligne et leurs abscisses.
    pub stops: Vec<(usize, f32)>,
    pub math: Vec<PlacedMath>,
}

impl LineBox {
    pub fn new(block: &str, zone: Zone, line: TextLine) -> LineBox {
        LineBox {
            block: block.into(),
            zone,
            top: line.top,
            bottom: line.bottom,
            baseline: line.baseline,
            ascent: line.ascent,
            descent: line.descent,
            stops: line.stops,
            math: line.math,
            ..Default::default()
        }
    }

    pub fn moved(&self, dx: f32, dy: f32) -> LineBox {
        let mut l = self.clone();
        l.top += dy;
        l.bottom += dy;
        l.baseline += dy;
        l.x0 += dx;
        l.x1 += dx;
        l.stops.iter_mut().for_each(|s| s.1 += dx);
        l.math.iter_mut().for_each(|m| m.shift(dx, dy));
        l
    }

    fn caret(&self, x: f32) -> Caret {
        // Trait à la hauteur du texte, sans déborder de la ligne.
        Caret {
            page: self.page,
            x,
            top: (self.baseline - self.ascent).max(self.top.min(self.baseline - 4.0)),
            bottom: (self.baseline + self.descent).min(self.bottom.max(self.baseline + 2.0)),
        }
    }

    fn math_at(&self, offset: usize) -> Option<&PlacedMath> {
        self.math.iter().find(|m| m.offset == offset)
    }
}

impl DocLayout {
    fn line_of(&self, block: &str, offset: usize) -> Option<(usize, f32)> {
        let mut fallback = None;
        for (i, l) in self.lines.iter().enumerate() {
            if l.block != block {
                continue;
            }
            if let Some(s) = l.stops.iter().find(|s| s.0 == offset) {
                return Some((i, s.1));
            }
            // Position sans abscisse propre : la dernière qui la précède.
            if let Some(s) = l.stops.iter().rev().find(|s| s.0 < offset) {
                fallback = Some((i, s.1));
            }
        }
        fallback
    }

    /// Ligne et équation d'une position dans les maths.
    fn equation_of(&self, pos: &Pos) -> Option<(usize, &PlacedMath)> {
        self.lines.iter().enumerate().find_map(|(i, l)| {
            (l.block == pos.block)
                .then(|| l.math_at(pos.offset))
                .flatten()
                .map(|m| (i, m))
        })
    }

    /// Trait du curseur à une position.
    pub fn caret(&self, pos: &Pos) -> Option<Caret> {
        if let Some(mp) = &pos.math
            && let Some((i, m)) = self.equation_of(pos)
            && let Some(stop) = m.bx.caret(mp)
        {
            return Some(Caret {
                page: self.lines[i].page,
                x: m.x + stop.x,
                top: m.baseline + stop.top,
                bottom: m.baseline + stop.bottom,
            });
        }
        let (i, x) = self.line_of(&pos.block, pos.offset)?;
        Some(self.lines[i].caret(x))
    }

    /// Position d'une ligne la plus proche d'une abscisse ; dans une équation, à la bonne
    /// profondeur.
    fn pick(&self, line: &LineBox, x: f32, y: f32) -> Option<Pos> {
        for m in &line.math {
            if x >= m.x - 0.5 && x <= m.x + m.bx.width + 0.5 {
                let mp = m.bx.hit(x - m.x, y - m.baseline);
                // Sur les bords mêmes, avant ou après l'équation : la position du texte.
                let edge = mp.path.is_empty()
                    && (x - m.x < 0.5 && mp.offset == 0
                        || m.x + m.bx.width - x < 0.5 && mp.offset > 0);
                if edge {
                    continue;
                }
                return Some(Pos::in_math(&line.block, m.offset, mp));
            }
        }
        let s = line
            .stops
            .iter()
            .min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs()))?;
        Some(Pos::new(&line.block, s.0))
    }

    /// Position sous un point d'une page (clic, glisser). La zone est celle du curseur : le corps,
    /// ou l'en-tête et le pied quand `Options::focus` y est.
    pub fn hit(&self, page: usize, x: f32, y: f32) -> Option<Pos> {
        let distance = |l: &LineBox| {
            let dy = (l.top - y).max(y - l.bottom).max(0.0);
            let dx = (l.x0 - x).max(x - l.x1).max(0.0);
            (dy, dx)
        };
        let margin = self.in_margin;
        let line = self
            .lines
            .iter()
            .filter(|l| l.page == page && l.zone != Zone::Frozen)
            .filter(|l| matches!(l.zone, Zone::Header(_) | Zone::Footer(_)) == margin)
            .min_by(|a, b| {
                let (a, b) = (distance(a), distance(b));
                (a.0 + a.1).total_cmp(&(b.0 + b.1))
            })?;
        self.pick(line, x, y)
    }

    /// Rectangles à surligner, avec leur page.
    pub fn selection(&self, selection: &Selection) -> Vec<(usize, Rect)> {
        self.ranges(selection, false)
    }

    /// Comme [`Self::selection`], à la hauteur du texte seulement : résultats de recherche.
    pub fn found(&self, selection: &Selection) -> Vec<(usize, Rect)> {
        self.ranges(selection, true)
    }

    fn ranges(&self, selection: &Selection, tight: bool) -> Vec<(usize, Rect)> {
        let (a, b) = (&selection.anchor, &selection.focus);
        if a == b {
            return Vec::new();
        }
        // Les deux bouts dans la même équation : on surligne dans l'équation.
        if let (Some(ma), Some(mb)) = (&a.math, &b.math)
            && a.block == b.block
            && a.offset == b.offset
        {
            let Some((i, m)) = self.equation_of(a) else {
                return Vec::new();
            };
            let page = self.lines[i].page;
            return m
                .bx
                .selection(ma, mb)
                .into_iter()
                .map(|r| {
                    let rect = Rect {
                        x: m.x + r.x,
                        y: m.baseline + r.y,
                        w: r.w,
                        h: r.h,
                    };
                    (page, rect)
                })
                .collect();
        }
        let index = |p: &Pos| self.order.iter().position(|id| *id == p.block);
        let (Some(ia), Some(ib)) = (index(a), index(b)) else {
            return Vec::new();
        };
        // Une équation dont un seul bout est sélectionné est prise en entier.
        let (first, last) = if (ia, a.offset, a.math.is_some()) <= (ib, b.offset, b.math.is_some())
        {
            (
                (ia, a.offset),
                (ib, b.offset + usize::from(b.math.is_some())),
            )
        } else {
            (
                (ib, b.offset),
                (ia, a.offset + usize::from(a.math.is_some())),
            )
        };
        let mut out = Vec::new();
        for l in &self.lines {
            let Some(i) = self.order.iter().position(|id| *id == l.block) else {
                continue;
            };
            if i < first.0 || i > last.0 || l.zone == Zone::Frozen {
                continue;
            }
            let from = if i == first.0 { first.1 } else { 0 };
            let to = if i == last.0 { last.1 } else { usize::MAX };
            let inside: Vec<f32> = l
                .stops
                .iter()
                .filter(|s| s.0 >= from && s.0 <= to)
                .map(|s| s.1)
                .collect();
            if inside.is_empty() {
                continue;
            }
            let x0 = inside.iter().copied().fold(f32::MAX, f32::min);
            let mut x1 = inside.iter().copied().fold(f32::MIN, f32::max);
            // La sélection se poursuit après la ligne : petite queue, comme Word.
            if l.stops.last().is_some_and(|s| s.0 < to) {
                x1 += 3.0;
            }
            if x1 > x0 {
                let (top, bottom) = if tight {
                    let c = l.caret(x0);
                    (c.top, c.bottom)
                } else {
                    (l.top, l.bottom)
                };
                let rect = Rect {
                    x: x0,
                    y: top,
                    w: x1 - x0,
                    h: bottom - top,
                };
                out.push((l.page, rect));
            }
        }
        out
    }

    /// Ligne au-dessus ou au-dessous ; `goal_x` garde la colonne d'une flèche à l'autre.
    pub fn vertical(&self, from: &Pos, down: bool, goal_x: f32) -> Option<Pos> {
        if let Some(mp) = &from.math
            && let Some((_, m)) = self.equation_of(from)
            && let Some(next) = m.bx.vertical(mp, down)
        {
            return Some(Pos::in_math(&from.block, from.offset, next));
        }
        let (i, _) = self.line_of(&from.block, from.offset)?;
        let here = &self.lines[i];
        // Ordre vertical : page, puis ordonnée.
        let key = |l: &LineBox| (l.page, (l.top * 4.0) as i64);
        let next = self
            .lines
            .iter()
            .filter(|l| l.zone == here.zone && !l.stops.is_empty())
            .filter(|l| {
                if down {
                    l.page > here.page || (l.page == here.page && l.top >= here.bottom - 1.0)
                } else {
                    l.page < here.page || (l.page == here.page && l.bottom <= here.top + 1.0)
                }
            })
            .min_by_key(|l| {
                let (page, y) = key(l);
                let outside = (l.x0 - goal_x).max(goal_x - l.x1).max(0.0) as i64;
                if down {
                    (i64::try_from(page).unwrap_or(0), outside > 0, y, outside)
                } else {
                    (-i64::try_from(page).unwrap_or(0), outside > 0, -y, outside)
                }
            })?;
        let s = next
            .stops
            .iter()
            .min_by(|a, b| (a.1 - goal_x).abs().total_cmp(&(b.1 - goal_x).abs()))?;
        for m in &next.math {
            if goal_x > m.x + 1.0 && goal_x < m.x + m.bx.width - 1.0 {
                let y = if down { -m.bx.ascent } else { m.bx.descent };
                let mp: MathPos = m.bx.hit(goal_x - m.x, y);
                return Some(Pos::in_math(&next.block, m.offset, mp));
            }
        }
        Some(Pos::new(&next.block, s.0))
    }

    /// Début (`end` faux) ou fin de la ligne.
    pub fn line_edge(&self, from: &Pos, end: bool) -> Option<Pos> {
        let (i, _) = self.line_of(&from.block, from.offset)?;
        let l = &self.lines[i];
        let s = if end { l.stops.last() } else { l.stops.first() }?;
        Some(Pos::new(&l.block, s.0))
    }
}
