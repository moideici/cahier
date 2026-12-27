//! Bande : la plus petite chose que la pagination ne coupe pas (une ligne, une ligne de tableau,
//! une image). Et comment les bandes se posent les unes sous les autres.

use std::rc::Rc;

use crate::DisplayItem;
use crate::frame::Frame;
use crate::query::LineBox;

#[derive(Clone, Default)]
pub struct Strip {
    pub height: f32,
    /// Bas de la bande qui peut dépasser en pied de page : le supplément d’un interligne
    /// multiple, que Word ne compte pas pour la dernière ligne.
    pub hang: f32,
    /// Espace avant et après le paragraphe.
    pub before: f32,
    pub after: f32,
    pub items: Vec<DisplayItem>,
    pub lines: Vec<LineBox>,
    /// Images flottantes (coordonnées de la page) ; `true` : derrière le texte.
    pub floats: Vec<(DisplayItem, bool)>,
    /// Objets ancrés au paragraphe : abscisses depuis la colonne, ordonnées depuis le haut de la
    /// bande ; `true` : derrière le texte.
    pub anchored: Vec<(DisplayItem, bool)>,
    /// Reste sur la même page que la bande suivante.
    pub glue: bool,
    pub page_break_before: bool,
    /// `page` ou `column` : saut après cette bande.
    pub break_after: Option<&'static str>,
    pub frame: Option<Rc<Frame>>,
    pub frame_first: bool,
    pub frame_last: bool,
    pub notes: Vec<String>,
    /// Ligne d'en-tête de tableau à répéter en haut de page.
    pub repeat: Option<Rc<Strip>>,
}

impl Strip {
    pub fn pad_top(&self) -> f32 {
        self.frame.as_ref().map_or(0.0, |f| f.pad_top())
    }
    pub fn pad_bottom(&self) -> f32 {
        self.frame.as_ref().map_or(0.0, |f| f.pad_bottom())
    }
}

/// Espace entre deux bandes : Word prend le plus grand de « après » et « avant ».
pub fn gap(previous: &Strip, next: &Strip) -> f32 {
    previous.after.max(next.before)
}

/// Pose les bandes d'une colonne : cadres dessous, contenu dessus. `dy` est déjà dans les
/// ordonnées, `dx` est le bord gauche de la colonne.
pub fn draw_column(
    placed: &[(Strip, f32)],
    dx: f32,
    items: &mut Vec<DisplayItem>,
    lines: &mut Vec<LineBox>,
) {
    let mut i = 0;
    while i < placed.len() {
        let (first, y) = &placed[i];
        let mut j = i + 1;
        if let Some(frame) = &first.frame {
            while j < placed.len() && placed[j].0.frame.as_ref().is_some_and(|f| f.id == frame.id) {
                j += 1;
            }
            let (last, last_y) = &placed[j - 1];
            let top = y - if first.frame_first {
                0.0
            } else {
                frame.pad_top()
            };
            let bottom = last_y
                + last.height
                + if last.frame_last {
                    0.0
                } else {
                    frame.pad_bottom()
                };
            frame.draw(dx, top, bottom, items);
        }
        i = j;
    }
    let anchored = |behind: bool| {
        placed.iter().flat_map(move |(s, y)| {
            s.anchored
                .iter()
                .filter(move |a| a.1 == behind)
                .map(move |a| a.0.moved(dx, *y))
        })
    };
    items.extend(anchored(true));
    for (strip, y) in placed {
        items.extend(strip.items.iter().map(|it| it.moved(dx, *y)));
        lines.extend(strip.lines.iter().map(|l| l.moved(dx, *y)));
    }
    items.extend(anchored(false));
}

/// Empile des bandes sans pagination (case de tableau, en-tête, zone de texte, note).
/// Rend la hauteur et les bandes posées à partir de `top`.
pub fn stack(strips: Vec<Strip>, top: f32) -> (f32, Vec<(Strip, f32)>) {
    let mut y = top;
    let mut out: Vec<(Strip, f32)> = Vec::with_capacity(strips.len());
    let mut after = 0.0;
    for s in strips {
        y += match out.last() {
            Some((p, _)) => gap(p, &s),
            None => s.before,
        };
        after = s.after;
        let h = s.height;
        out.push((s, y));
        y += h;
    }
    (y + after - top, out)
}
