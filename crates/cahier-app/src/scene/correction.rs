//! La fenêtre « Correction automatique » : la liste, l'ajout, la suppression, la désactivation et
//! la réimportation depuis Word.

use super::dialogs::{DialogKind, FieldKind};
use super::{Action, Scene, Ui};
use crate::App;
use crate::canvas::{Font, R};
use crate::proofing::table::Source;
use crate::theme;

#[derive(Clone, Debug, PartialEq)]
pub enum AutoAction {
    Add,
    Delete,
    /// Ligne choisie : ses deux colonnes passent dans les champs.
    Select(String, String),
    Toggle(String),
    ToggleAll,
    ToggleCapitals,
    Import,
    Close,
}

const ROW: f32 = 24.0;

impl App {
    fn auto_fields(&self) -> Option<(String, String)> {
        let d = self.dialog.as_ref()?;
        if d.kind != DialogKind::AutoCorrect {
            return None;
        }
        let value = |i: usize| match &d.fields.get(i)?.kind {
            FieldKind::Text(v) => Some(v.clone()),
            _ => None,
        };
        Some((value(0)?, value(1)?))
    }

    fn set_auto_fields(&mut self, from: &str, to: &str) {
        let Some(d) = &mut self.dialog else { return };
        for (f, v) in d.fields.iter_mut().zip([from, to]) {
            f.kind = FieldKind::Text(v.into());
        }
        d.cursor = 0;
        d.fresh = true;
        d.error = None;
    }

    /// Entrée dans cette fenêtre : ajouter. `false` : une autre fenêtre est ouverte.
    pub(crate) fn auto_enter(&mut self) -> bool {
        if self.auto_fields().is_none() {
            return false;
        }
        self.auto_action(AutoAction::Add);
        true
    }

    pub(crate) fn auto_action(&mut self, action: AutoAction) {
        let Some((from, to)) = self.auto_fields() else {
            return;
        };
        let result = match action {
            AutoAction::Add => self.autocorrect.add(&from, &to).map(|()| {
                self.set_auto_fields("", "");
                if let Some(d) = &mut self.dialog {
                    d.focus = 0;
                }
            }),
            AutoAction::Delete => self
                .autocorrect
                .delete(from.trim())
                .map(|()| self.set_auto_fields("", "")),
            AutoAction::Select(a, b) => {
                self.set_auto_fields(&a, &b);
                Ok(())
            }
            AutoAction::Toggle(a) => self.autocorrect.toggle(&a),
            AutoAction::ToggleAll => self.autocorrect.set_on(!self.autocorrect.on()),
            AutoAction::ToggleCapitals => {
                self.autocorrect.set_capitals(!self.autocorrect.capitals())
            }
            AutoAction::Import => {
                self.autocorrect.import();
                Ok(())
            }
            AutoAction::Close => {
                self.dialog = None;
                Ok(())
            }
        };
        if let (Err(e), Some(d)) = (result, &mut self.dialog) {
            d.error = Some(e);
        }
        self.editor.set_autocorrect(self.autocorrect.compiled());
    }

    pub(crate) fn autocorrect_box(&mut self, s: &mut Scene) {
        let Some((from, to)) = self.auto_fields() else {
            return;
        };
        let Some(d) = &self.dialog else { return };
        let (focus, cursor, fresh, error) = (d.focus, d.cursor, d.fresh, d.error.clone());
        let all = R::new(0.0, 0.0, self.width, self.height);
        s.c.rect(all, [17, 22, 31, 60]);
        s.hit(all, Action::Ui(Ui::Nothing), "voile", "");
        let (w, h) = (520.0, (self.height - 80.0).clamp(360.0, 560.0));
        let r = R::new(
            ((self.width - w) / 2.0).round(),
            ((self.height - h) / 2.0).max(8.0).round(),
            w,
            h,
        );
        s.c.shadow(r, 8.0);
        s.c.round(r, 8.0, theme::PAPER);
        s.c.frame(r, 8.0, theme::RULE);
        s.c.text(
            "Correction automatique",
            r.x + 20.0,
            r.y + 28.0,
            Font::new(theme::HEADING, 15.0).bold(),
            theme::NAVY,
        );
        let font = Font::new(theme::UI, 12.5);
        let auto = |a| Action::Ui(Ui::Auto(a));
        let check = |s: &mut Scene, q: R, on: bool| {
            if on {
                s.c.round(q, 3.0, theme::NAVY);
                s.c.icon("check", q.x + 2.0, q.y + 2.0, 10.0, theme::PAPER);
            } else {
                s.c.round(q, 3.0, theme::PAPER);
                s.c.frame(q, 3.0, theme::SLATE);
            }
        };

        let q = R::new(r.right() - 142.0, r.y + 21.0, 14.0, 14.0);
        check(s, q, self.autocorrect.on());
        s.c.text(
            "Pendant la frappe",
            q.right() + 8.0,
            q.y + 7.0,
            font,
            theme::INK,
        );
        s.hit(
            R::new(q.x, q.y - 5.0, 124.0, 24.0),
            auto(AutoAction::ToggleAll),
            "auto:activer",
            "",
        );

        let q = R::new(r.x + 20.0, r.y + 46.0, 14.0, 14.0);
        check(s, q, self.autocorrect.capitals());
        s.c.text(
            "Majuscule en début de phrase",
            q.right() + 8.0,
            q.y + 7.0,
            font,
            theme::INK,
        );
        s.hit(
            R::new(q.x, q.y - 5.0, 208.0, 24.0),
            auto(AutoAction::ToggleCapitals),
            "auto:majuscule",
            "",
        );

        // Les deux champs, au-dessus de leurs colonnes.
        let columns = [(r.x + 46.0, 150.0), (r.x + 204.0, w - 224.0)];
        for (i, ((x, cw), (label, value))) in columns
            .into_iter()
            .zip([("Remplacer", &from), ("Par", &to)])
            .enumerate()
        {
            s.c.text(label, x, r.y + 80.0, font, theme::SLATE);
            let q = R::new(x, r.y + 90.0, cw, 28.0);
            let focused = focus == i;
            s.c.round(q, 4.0, theme::PAPER);
            s.c.frame(q, 4.0, if focused { theme::NAVY } else { theme::RULE });
            s.c.push_clip(q.inset(1.0));
            let before: String = value
                .chars()
                .take(if focused { cursor } else { 0 })
                .collect();
            let offset = s.c.text.width(&before, font);
            let shift = (offset - (q.w - 20.0)).max(0.0);
            if focused && fresh && !value.is_empty() {
                let tw = s.c.text.width(value, font);
                s.c.rect(
                    R::new(q.x + 8.0 - shift, q.y + 5.0, tw, 18.0),
                    theme::SELECTION,
                );
            }
            s.c.text(value, q.x + 8.0 - shift, q.y + 14.0, font, theme::INK);
            if focused {
                let x = q.x + 8.0 - shift + offset;
                s.c.rect(R::new(x, q.y + 6.0, s.c.hairline(), 16.0), theme::INK);
            }
            s.c.pop_clip();
            s.hit(q, Action::Ui(Ui::Field(i)), format!("champ:{label}"), "");
        }

        // La liste, filtrée par « Remplacer ».
        let list = R::new(r.x + 20.0, r.y + 126.0, w - 40.0, h - 126.0 - 76.0);
        let rows = self.autocorrect.rows(&from);
        let content = rows.len() as f32 * ROW;
        let scroll = self.menu_scroll.min((content - list.h).max(0.0));
        s.c.frame(list, 4.0, theme::RULE);
        s.c.push_clip(list.inset(1.0));
        let first = (scroll / ROW) as usize;
        for (i, row) in rows.iter().enumerate().skip(first) {
            let line = R::new(list.x, list.y + i as f32 * ROW - scroll, list.w, ROW);
            if line.y >= list.bottom() {
                break;
            }
            // Seule la partie visible se clique.
            let top = line.y.max(list.y);
            let height = line.bottom().min(list.bottom()) - top;
            if row.from == from {
                s.c.rect(R::new(line.x, top, line.w, height), theme::PRESSED);
            } else if s.hovered(R::new(line.x, top, line.w, height)) {
                s.c.rect(R::new(line.x, top, line.w, height), theme::HOVER);
            }
            let color = if row.enabled {
                theme::INK
            } else {
                theme::DISABLED
            };
            let cy = line.y + ROW / 2.0;
            let q = R::new(line.x + 6.0, line.y + 5.0, 14.0, 14.0);
            check(s, q, row.enabled);
            s.c.text_clipped(row.from, columns[0].0, cy, 148.0, font, color);
            s.c.text_clipped(row.to, columns[1].0, cy, w - 224.0 - 60.0, font, color);
            let source = match row.source {
                Source::Mine => "À moi",
                Source::Student => "Élève",
                Source::Word => "Word",
            };
            s.c.text(
                source,
                line.right() - 44.0,
                cy,
                Font::new(theme::UI, 10.5),
                theme::SLATE,
            );
            s.hit(
                R::new(line.x + 24.0, top, line.w - 24.0, height),
                auto(AutoAction::Select(row.from.into(), row.to.into())),
                format!("auto:ligne:{}", row.from),
                "",
            );
            s.hit(
                R::new(line.x, top, 24.0, height),
                auto(AutoAction::Toggle(row.from.into())),
                format!("auto:case:{}", row.from),
                "",
            );
        }
        s.c.pop_clip();
        if content > list.h {
            let k = list.h / content;
            let thumb = (list.h * k).max(24.0);
            let at = scroll / (content - list.h) * (list.h - thumb);
            s.c.round(
                R::new(list.right() - 5.0, list.y + at, 3.0, thumb),
                1.5,
                theme::DISABLED,
            );
        }
        self.menu_scroll = scroll;

        let note = if self.autocorrect.importing() {
            Some(("Lecture de Word…".to_string(), theme::SLATE))
        } else {
            error.map(|e| (e, theme::ROSE))
        };
        if let Some((text, color)) = note {
            s.c.text_clipped(&text, r.x + 20.0, r.bottom() - 58.0, w - 40.0, font, color);
        }
        let y = r.bottom() - 44.0;
        s.push_button(
            R::new(r.x + 20.0, y, 160.0, 30.0),
            "Réimporter de Word",
            false,
            auto(AutoAction::Import),
            "auto:importer",
        );
        let buttons = [
            ("Supprimer", AutoAction::Delete, false, "auto:supprimer"),
            ("Ajouter", AutoAction::Add, false, "auto:ajouter"),
            ("Fermer", AutoAction::Close, true, "annuler"),
        ];
        let mut x = r.right() - 20.0 - 3.0 * 96.0 + 8.0;
        for (label, action, primary, name) in buttons {
            s.push_button(R::new(x, y, 88.0, 30.0), label, primary, auto(action), name);
            x += 96.0;
        }
    }
}
