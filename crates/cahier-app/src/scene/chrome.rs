//! Autour du document : barre de titre, volet de navigation, barre de défilement, barre d'état,
//! page « Fichier » et bandeau de récupération.

use cahier_core::BlockKind;

use super::{Action, Scene, Ui, cmd};
use crate::App;
use crate::canvas::{Font, R};
use crate::theme::{self, Rgba};

const WHITE_DIM: Rgba = [255, 255, 255, 170];
const WHITE_HOVER: Rgba = [255, 255, 255, 30];

/// Le logo sur fond bleu nuit (`design/logo/cahier-inverse.svg`) : un cahier, son dos rose, son
/// étiquette. `size` est le côté du carré qui le contient.
fn logo(s: &mut Scene, x: f32, y: f32, size: f32) {
    let u = size / 256.0;
    // Chaque bord sur un pixel : net à 100 % comme à 150 %.
    let part = |s: &mut Scene, px: f32, py: f32, w: f32, h: f32, radius: f32, c: Rgba| {
        s.c.round(R::new(x + px * u, y + py * u, w * u, h * u), radius * u, c);
    };
    part(s, 36.0, 16.0, 184.0, 224.0, 24.0, theme::PAPER);
    part(s, 68.0, 16.0, 20.0, 224.0, 0.0, theme::ROSE);
    part(s, 108.0, 56.0, 92.0, 56.0, 8.0, theme::NAVY);
}

impl App {
    pub(crate) fn title_bar(&mut self, s: &mut Scene) {
        let w = self.width;
        let h = theme::TITLE_H;
        s.c.rect(R::new(0.0, 0.0, w, h), theme::NAVY);
        s.hit(
            R::new(0.0, 0.0, w, h),
            Action::Ui(Ui::TitleBar),
            "titre",
            "",
        );
        logo(s, 10.0, (h - 20.0) / 2.0, 20.0);
        s.c.text(
            "Cahier",
            34.0,
            h / 2.0,
            Font::new(theme::HEADING, 15.0).bold(),
            theme::PAPER,
        );
        let mut x = 100.0;
        for (icon, id, tip, enabled) in [
            ("save", "file.save", "Enregistrer (Ctrl+S)", true),
            (
                "undo-2",
                "edit.undo",
                "Annuler (Ctrl+Z)",
                self.editor.can_undo(),
            ),
            (
                "redo-2",
                "edit.redo",
                "Rétablir (Ctrl+Y)",
                self.editor.can_redo(),
            ),
        ] {
            let r = R::new(x, 6.0, 28.0, 28.0);
            if enabled && s.hovered(r) {
                s.c.round(r, 4.0, WHITE_HOVER);
            }
            let color = if enabled {
                theme::PAPER
            } else {
                [255, 255, 255, 80]
            };
            s.c.icon(icon, r.x + 6.0, r.y + 6.0, 16.0, color);
            let action = if enabled { cmd(id) } else { Action::None };
            s.hit(r, action, id, tip);
            x += 30.0;
        }
        let name = self.document_name();
        let state = if self.dirty() {
            "Non enregistré"
        } else if self.path.is_some() {
            "Enregistré"
        } else {
            ""
        };
        let font = Font::new(theme::UI, 12.5);
        let small = Font::new(theme::UI, 11.5);
        let nw = s.c.text.width(&name, font).min(w / 3.0);
        let sw = if state.is_empty() {
            0.0
        } else {
            s.c.text.width(state, small) + 14.0
        };
        let start = (w - nw - sw) / 2.0;
        s.c.text_clipped(&name, start, h / 2.0, w / 3.0, font, theme::PAPER);
        if !state.is_empty() {
            s.c.text(state, start + nw + 14.0, h / 2.0, small, WHITE_DIM);
        }
        for (i, (icon, ui, name)) in [
            ("minus", Ui::Minimize, "Réduire"),
            (
                if self.maximized { "copy" } else { "square" },
                Ui::Maximize,
                "Agrandir",
            ),
            ("x", Ui::CloseWindow, "Fermer"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = R::new(w - 46.0 * (3 - i) as f32, 0.0, 46.0, h);
            if s.hovered(r) {
                let fill = if i == 2 { theme::ROSE } else { WHITE_HOVER };
                s.c.rect(r, fill);
            }
            s.c.icon(icon, r.x + 16.0, r.y + 13.0, 14.0, theme::PAPER);
            s.hit(r, Action::Ui(ui), format!("fenêtre:{name}"), "");
        }
    }

    fn thumb(&mut self) -> Option<(R, R)> {
        let (_, content) = self.content_size();
        let area = self.doc_area();
        if content <= area.h {
            return None;
        }
        let track = R::new(area.right() - 12.0, area.y + 2.0, 10.0, area.h - 4.0);
        let h = (track.h * area.h / content).max(32.0);
        let y = track.y + (track.h - h) * self.scroll.1 / (content - area.h);
        Some((track, R::new(track.x + 2.0, y, 6.0, h)))
    }

    pub(crate) fn scrollbar(&mut self, s: &mut Scene) {
        if let Some((_, thumb)) = self.thumb() {
            let hover = s.hovered(thumb.inset(-3.0));
            s.c.round(
                thumb,
                3.0,
                if hover { theme::SLATE } else { theme::DISABLED },
            );
            s.hit(thumb, Action::Ui(Ui::ScrollThumb), "défilement", "");
        }
    }

    pub(crate) fn drag_scrollbar(&mut self, y: f32) {
        let Some((track, thumb)) = self.thumb() else {
            return;
        };
        let (_, content) = self.content_size();
        let room = (track.h - thumb.h).max(1.0);
        self.scroll.1 = (y - track.y) / room * (content - self.doc_area().h);
        self.clamp_scroll();
    }

    /// Titres du document : (bloc, niveau, texte).
    pub(crate) fn headings(&self) -> Vec<(String, usize, String)> {
        self.editor
            .doc
            .leaves()
            .iter()
            .filter_map(|b| {
                let level = b.style.as_deref()?.strip_prefix("heading")?.parse().ok()?;
                let BlockKind::Paragraph { content } = &b.kind else {
                    return None;
                };
                let text =
                    cahier_core::inline::plain(content).replace(cahier_core::inline::OBJECT, "…");
                (!text.trim().is_empty()).then(|| (b.id.clone(), level, text))
            })
            .collect()
    }

    pub(crate) fn nav_pane(&mut self, s: &mut Scene) {
        if !self.nav {
            return;
        }
        let area = self.doc_area();
        let pane = R::new(0.0, area.y, theme::NAV_W, area.h);
        s.c.rect(pane, theme::PAPER);
        s.c.rect(
            R::new(
                pane.right() - s.c.hairline(),
                pane.y,
                s.c.hairline(),
                pane.h,
            ),
            theme::RULE,
        );
        s.hit(pane, Action::Ui(Ui::Nothing), "volet", "");
        s.c.text(
            "Navigation",
            14.0,
            pane.y + 20.0,
            Font::new(theme::HEADING, 14.0).bold(),
            theme::NAVY,
        );
        let close = R::new(pane.right() - 34.0, pane.y + 8.0, 24.0, 24.0);
        s.backdrop(close, true, false);
        s.c.icon("x", close.x + 5.0, close.y + 5.0, 14.0, theme::SLATE);
        s.hit(
            close,
            Action::Ui(Ui::NavClose),
            "volet:fermer",
            "Fermer le volet",
        );
        let field = R::new(12.0, pane.y + 40.0, pane.w - 24.0, 30.0);
        s.c.frame(
            field,
            4.0,
            if self.search_focus {
                theme::NAVY
            } else {
                theme::RULE
            },
        );
        s.c.icon("search", field.x + 8.0, field.y + 8.0, 14.0, theme::SLATE);
        let font = Font::new(theme::UI, 12.5);
        let cy = field.y + 15.0;
        let typed = if self.search.query.is_empty() {
            if !self.search_focus {
                s.c.text("Rechercher", field.x + 30.0, cy, font, theme::DISABLED);
            }
            0.0
        } else {
            s.c.text_clipped(
                &self.search.query,
                field.x + 30.0,
                cy,
                field.w - 40.0,
                font,
                theme::INK,
            );
            s.c.text.width(&self.search.query, font).min(field.w - 40.0)
        };
        if self.search_focus {
            s.c.rect(
                R::new(field.x + 30.0 + typed, field.y + 7.0, s.c.hairline(), 16.0),
                theme::INK,
            );
        }
        s.hit(field, Action::Ui(Ui::SearchField), "volet:recherche", "");
        let mut x = 12.0;
        for (label, results) in [("Titres", false), ("Résultats", true)] {
            let w = s.c.text.width(label, font.bold()) + 16.0;
            let r = R::new(x, pane.y + 78.0, w, 26.0);
            let on = self.nav_results == results;
            s.backdrop(r, true, false);
            let f = if on { font.bold() } else { font };
            s.c.text_center(
                label,
                x + w / 2.0,
                r.y + 13.0,
                f,
                if on { theme::NAVY } else { theme::SLATE },
            );
            if on {
                s.c.rect(
                    R::new(x + 8.0, r.bottom() - 2.0, w - 16.0, 2.0),
                    theme::NAVY,
                );
            }
            s.hit(
                r,
                Action::Ui(Ui::NavTab(results)),
                format!("volet:{label}"),
                "",
            );
            x += w + 4.0;
        }
        let list = R::new(
            8.0,
            pane.y + 112.0,
            pane.w - 16.0,
            (pane.h - 118.0).max(0.0),
        );
        let rows = (list.h / 28.0) as usize;
        if self.nav_results {
            let n = self.search.results.len();
            if n == 0 {
                let text = if self.search.query.is_empty() {
                    ""
                } else {
                    "Aucun résultat"
                };
                s.c.text(text, list.x + 8.0, list.y + 14.0, font, theme::SLATE);
                return;
            }
            let from = self.search.index.saturating_sub(rows.saturating_sub(2));
            let count = format!("Résultat {} sur {n}", self.search.index + 1);
            s.c.text(
                &count,
                list.x + 8.0,
                list.y + 10.0,
                Font::new(theme::MONO, 9.0),
                theme::SLATE,
            );
            for (row, i) in (from..n).take(rows.saturating_sub(1)).enumerate() {
                let r = R::new(list.x, list.y + 24.0 + row as f32 * 28.0, list.w, 28.0);
                s.backdrop(r, true, i == self.search.index);
                let sel = &self.search.results[i];
                let context = self
                    .editor
                    .doc
                    .block(&sel.focus.block)
                    .and_then(|b| b.content())
                    .map(|c| {
                        let plain: Vec<char> = cahier_core::inline::plain(c)
                            .replace(cahier_core::inline::OBJECT, "…")
                            .chars()
                            .collect();
                        let start = sel.anchor.offset.min(sel.focus.offset).saturating_sub(10);
                        let cut: String = plain.iter().skip(start).take(48).collect();
                        if start > 0 { format!("…{cut}") } else { cut }
                    })
                    .unwrap_or_default();
                s.c.text_clipped(
                    &context.replace(['\n', '\t'], " "),
                    r.x + 8.0,
                    r.y + 14.0,
                    r.w - 16.0,
                    font,
                    theme::INK,
                );
                s.hit(r, Action::Ui(Ui::Result(i)), format!("résultat:{i}"), "");
            }
        } else {
            let headings = self.headings();
            if headings.is_empty() {
                s.c.text(
                    "Aucun titre",
                    list.x + 8.0,
                    list.y + 14.0,
                    font,
                    theme::SLATE,
                );
            }
            let focus = &self.editor.selection().focus.block;
            let order: Vec<&str> = self
                .editor
                .doc
                .leaves()
                .iter()
                .map(|b| b.id.as_str())
                .collect();
            let at = order.iter().position(|id| id == focus);
            let current = headings
                .iter()
                .rposition(|h| order.iter().position(|id| *id == h.0) <= at);
            let from = current.unwrap_or(0).saturating_sub(rows.saturating_sub(1));
            for (row, (i, (block, level, text))) in headings
                .iter()
                .enumerate()
                .skip(from)
                .take(rows)
                .enumerate()
            {
                let r = R::new(list.x, list.y + row as f32 * 28.0, list.w, 28.0);
                s.backdrop(r, true, Some(i) == current);
                let indent = 8.0 + (*level as f32 - 1.0) * 14.0;
                let f = if *level == 1 { font.bold() } else { font };
                let color = if *level <= 2 { theme::NAVY } else { theme::INK };
                s.c.text_clipped(text, r.x + indent, r.y + 14.0, r.w - indent - 6.0, f, color);
                s.hit(
                    r,
                    Action::Ui(Ui::Heading(block.clone())),
                    format!("titre:{text}"),
                    "",
                );
            }
        }
    }

    pub(crate) fn recovery_bar(&mut self, s: &mut Scene) {
        if self.recovery.is_none() {
            return;
        }
        let area = self.doc_area();
        let r = R::new(area.x, area.y, area.w, 42.0);
        s.c.rect(r, theme::hex(cahier_core::charter::ROSE_PALE));
        s.c.rect(R::new(r.x, r.y, 4.0, r.h), theme::ROSE);
        s.hit(r, Action::Ui(Ui::Nothing), "bandeau", "");
        s.c.text(
            "Un document non enregistré a été retrouvé.",
            r.x + 18.0,
            r.y + 21.0,
            Font::new(theme::UI, 12.5),
            theme::INK,
        );
        let ignore = R::new(r.right() - 100.0, r.y + 7.0, 84.0, 28.0);
        s.push_button(
            ignore,
            "Supprimer",
            false,
            Action::Ui(Ui::Recover(false)),
            "récupération:supprimer",
        );
        let accept = R::new(ignore.x - 108.0, r.y + 7.0, 100.0, 28.0);
        s.push_button(
            accept,
            "Récupérer",
            true,
            Action::Ui(Ui::Recover(true)),
            "récupération:ouvrir",
        );
    }

    /// L'onglet « Fichier » : une page entière, comme dans Word.
    pub(crate) fn backstage(&mut self, s: &mut Scene) {
        let (w, h) = (self.width, self.height);
        let top = theme::TITLE_H;
        s.c.rect(R::new(0.0, top, w, h - top), theme::PAPER);
        s.hit(
            R::new(0.0, top, w, h - top),
            Action::Ui(Ui::Nothing),
            "fichier",
            "",
        );
        let side = R::new(0.0, top, 208.0, h - top);
        s.c.rect(side, theme::NAVY);
        let items: [(&str, &str, Action, &str); 8] = [
            (
                "chevron-right",
                "Retour",
                Action::Ui(Ui::Back),
                "fichier:retour",
            ),
            ("file-plus", "Nouveau", cmd("file.new"), "file.new"),
            ("folder-open", "Ouvrir", cmd("file.open"), "file.open"),
            ("save", "Enregistrer", cmd("file.save"), "file.save"),
            (
                "save-all",
                "Enregistrer sous",
                cmd("file.save_as"),
                "file.save_as",
            ),
            (
                "file-output",
                "Exporter en PDF",
                cmd("file.export_pdf"),
                "file.export_pdf",
            ),
            ("file-text", "Imprimer", Action::None, "imprimer"),
            ("x", "Fermer", cmd("file.close"), "file.close"),
        ];
        for (i, (icon, label, action, name)) in items.into_iter().enumerate() {
            let r = R::new(8.0, top + 12.0 + i as f32 * 40.0, side.w - 16.0, 36.0);
            let enabled = action != Action::None;
            if enabled && s.hovered(r) {
                s.c.round(r, 4.0, WHITE_HOVER);
            }
            let color = if enabled {
                theme::PAPER
            } else {
                [255, 255, 255, 80]
            };
            if i > 0 {
                s.c.icon(icon, r.x + 10.0, r.y + 10.0, 16.0, color);
            } else {
                s.c.icon("undo-2", r.x + 10.0, r.y + 10.0, 16.0, color);
            }
            s.c.text(
                label,
                r.x + 38.0,
                r.y + 18.0,
                Font::new(theme::UI, 13.0),
                color,
            );
            s.hit(r, action, name, "");
        }
        logo(s, 18.0, h - 40.0, 24.0);
        s.c.text(
            "Cahier",
            46.0,
            h - 28.0,
            Font::new(theme::HEADING, 15.0).bold(),
            theme::PAPER,
        );
        let x = side.right() + 40.0;
        let title = Font::new(theme::HEADING, 22.0).bold();
        s.c.text("Nouveau", x, top + 40.0, title, theme::NAVY);
        let below = self.template_cards(s, x, top + 68.0);
        s.c.text("Récents", x, below + 46.0, title, theme::NAVY);
        let recents = self.state.recents();
        if recents.is_empty() {
            s.c.text(
                "Aucun document récent",
                x,
                below + 80.0,
                Font::new(theme::UI, 12.5),
                theme::SLATE,
            );
        }
        let width = (w - x - 40.0).min(640.0);
        for (i, path) in recents.iter().enumerate() {
            let r = R::new(x - 8.0, below + 66.0 + i as f32 * 44.0, width, 40.0);
            if r.bottom() > h {
                break;
            }
            s.backdrop(r, true, false);
            s.c.icon("file-text", r.x + 10.0, r.y + 11.0, 18.0, theme::NAVY);
            let name = path
                .file_stem()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let folder = path
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            s.c.text_clipped(
                &name,
                r.x + 40.0,
                r.y + 13.0,
                r.w - 50.0,
                Font::new(theme::UI, 13.0),
                theme::INK,
            );
            s.c.text_clipped(
                &folder,
                r.x + 40.0,
                r.y + 29.0,
                r.w - 50.0,
                Font::new(theme::UI, 11.0),
                theme::SLATE,
            );
            let action = Action::Cmd("file.open", serde_json::json!({"path": path}));
            s.hit(r, action, format!("récent:{name}"), "");
        }
    }
}
