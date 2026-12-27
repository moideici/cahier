//! « Fichier > Nouveau » : les modèles, chacun avec la vignette de sa première page.

use std::collections::HashMap;
use std::sync::Arc;

use cahier_core::template;
use vello_cpu::Pixmap;

use super::{Action, Scene, Ui};
use crate::App;
use crate::canvas::{Font, R};
use crate::theme;

/// Vignettes déjà tramées : modèle et largeur en pixels.
pub type Thumbnails = HashMap<(&'static str, u16), Arc<Pixmap>>;

const WIDTH: f32 = 148.0;
/// La proportion d'une page A4.
const HEIGHT: f32 = 209.0;
const GAP: f32 = 24.0;
const LABEL: f32 = 40.0;

impl App {
    /// Les cartes à partir de `(x, y)`, à la ligne quand la fenêtre est étroite. Rend leur bas.
    pub(crate) fn template_cards(&mut self, s: &mut Scene, x: f32, y: f32) -> f32 {
        let room = (self.width - x - 40.0).max(WIDTH);
        let columns = (((room + GAP) / (WIDTH + GAP)) as usize).max(1);
        let mut bottom = y;
        for (i, t) in template::TEMPLATES.iter().enumerate() {
            let card = R::new(
                x + (i % columns) as f32 * (WIDTH + GAP),
                y + (i / columns) as f32 * (HEIGHT + LABEL + 8.0),
                WIDTH,
                HEIGHT + LABEL,
            );
            bottom = bottom.max(card.bottom());
            let sheet = R::new(card.x, card.y, WIDTH, HEIGHT);
            s.c.rect(sheet, theme::PAPER);
            if s.c.drawing()
                && let Some(pix) = self.thumbnail(t.id, (WIDTH * s.c.scale).round() as u16)
            {
                s.c.image(&pix, sheet);
            }
            let hover = s.hovered(card);
            s.c.frame(sheet, 0.0, if hover { theme::NAVY } else { theme::RULE });
            let font = Font::new(theme::UI, 12.0);
            s.c.text_center(
                t.name,
                card.x + card.w / 2.0,
                sheet.bottom() + 18.0,
                font,
                theme::INK,
            );
            let name = match t.id {
                "blank" => "nouveau:vierge".into(),
                "lesson" => "nouveau:leçon".into(),
                id => format!("nouveau:{id}"),
            };
            s.hit(card, Action::Ui(Ui::New(t.id)), name, "");
        }
        bottom
    }

    fn thumbnail(&mut self, id: &'static str, width: u16) -> Option<Arc<Pixmap>> {
        if let Some(pix) = self.thumbnails.get(&(id, width)) {
            return Some(pix.clone());
        }
        let doc = template::create(id)?;
        let layout = self.layout.layout(&doc, &Default::default());
        let page = layout.pages.first()?;
        let pix = Arc::new(cahier_layout::render::page(
            page,
            f32::from(width) / page.width,
        ));
        self.thumbnails.insert((id, width), pix.clone());
        Some(pix)
    }
}
