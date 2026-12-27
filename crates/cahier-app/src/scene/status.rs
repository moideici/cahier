//! La barre d'état, comme celle de Word : on coche au clic droit ce qu'elle affiche, chaque
//! élément fait au clic ce que fait celui de Word, et le choix est mémorisé.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use cahier_core::{Inline, Pos, Selection, inline};
use cahier_layout::Zone;
use serde_json::json;

use super::dialogs::DialogKind;
use super::menus::MenuId;
use super::{Action, Scene, Ui, cmd};
use crate::App;
use crate::canvas::{Font, R};
use crate::theme;

const FILE: &str = "barre.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusItem {
    Page,
    Section,
    Line,
    Column,
    Words,
    Characters,
    Spelling,
    Language,
    Overtype,
    CapsLock,
    Views,
    ZoomSlider,
    Zoom,
}

impl StatusItem {
    pub const ALL: [StatusItem; 13] = [
        StatusItem::Page,
        StatusItem::Section,
        StatusItem::Line,
        StatusItem::Column,
        StatusItem::Words,
        StatusItem::Characters,
        StatusItem::Spelling,
        StatusItem::Language,
        StatusItem::Overtype,
        StatusItem::CapsLock,
        StatusItem::Views,
        StatusItem::ZoomSlider,
        StatusItem::Zoom,
    ];

    /// Identifiant dans `barre.json` et pour la commande `view.status_bar`.
    pub fn id(self) -> &'static str {
        match self {
            StatusItem::Page => "page",
            StatusItem::Section => "section",
            StatusItem::Line => "line",
            StatusItem::Column => "column",
            StatusItem::Words => "words",
            StatusItem::Characters => "characters",
            StatusItem::Spelling => "spelling",
            StatusItem::Language => "language",
            StatusItem::Overtype => "overtype",
            StatusItem::CapsLock => "capsLock",
            StatusItem::Views => "views",
            StatusItem::ZoomSlider => "zoomSlider",
            StatusItem::Zoom => "zoom",
        }
    }

    pub fn from_id(id: &str) -> Option<StatusItem> {
        StatusItem::ALL.into_iter().find(|i| i.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            StatusItem::Page => "Page",
            StatusItem::Section => "Section",
            StatusItem::Line => "Ligne",
            StatusItem::Column => "Colonne",
            StatusItem::Words => "Nombre de mots",
            StatusItem::Characters => "Caractères",
            StatusItem::Spelling => "Vérification orthographique",
            StatusItem::Language => "Langue",
            StatusItem::Overtype => "Insertion / refrappe",
            StatusItem::CapsLock => "Verrouillage majuscules",
            StatusItem::Views => "Modes d’affichage",
            StatusItem::ZoomSlider => "Curseur de zoom",
            StatusItem::Zoom => "Zoom",
        }
    }

    fn by_default(self) -> bool {
        matches!(
            self,
            StatusItem::Page
                | StatusItem::Words
                | StatusItem::Spelling
                | StatusItem::Language
                | StatusItem::Views
                | StatusItem::ZoomSlider
                | StatusItem::Zoom
        )
    }
}

/// Le choix de la personne : seuls les écarts au défaut comptent.
#[derive(Default)]
pub struct Status {
    file: PathBuf,
    chosen: BTreeMap<String, bool>,
}

impl Status {
    pub(crate) fn load(dir: &Path) -> Status {
        let file = dir.join(FILE);
        let chosen = fs::read(&file)
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or_default();
        Status { file, chosen }
    }

    pub fn shows(&self, item: StatusItem) -> bool {
        self.chosen
            .get(item.id())
            .copied()
            .unwrap_or_else(|| item.by_default())
    }

    fn set(&mut self, item: StatusItem, show: bool) -> Result<(), String> {
        self.chosen.insert(item.id().into(), show);
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_vec_pretty(&self.chosen).map_err(|e| e.to_string())?;
        fs::write(&self.file, json).map_err(|e| e.to_string())
    }
}

/// Ce que comptent les Statistiques de Word.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub words: usize,
    /// Caractères, espaces non comprises.
    pub characters: usize,
    pub spaced: usize,
    pub paragraphs: usize,
}

impl Counts {
    fn add(&mut self, text: &str) {
        // La ponctuation française isolée n'est pas un mot.
        self.words += text
            .split(|c: char| c.is_whitespace() || c == inline::OBJECT)
            .filter(|w| w.chars().any(char::is_alphanumeric))
            .count();
        let counted = |c: &char| *c != '\n' && *c != inline::OBJECT;
        self.spaced += text.chars().filter(counted).count();
        self.characters += text
            .chars()
            .filter(|c| counted(c) && !c.is_whitespace())
            .count();
        self.paragraphs += text
            .split('\n')
            .filter(|l| l.chars().any(|c| !c.is_whitespace() && c != inline::OBJECT))
            .count();
    }
}

/// 12345 → « 12 345 ».
pub(crate) fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out
}

/// Les éléments de droite, placés depuis le bord.
struct Right {
    zoom: Option<R>,
    /// Moins, piste, plus.
    slider: Option<(R, R, R)>,
    views: Option<R>,
    left: f32,
}

impl App {
    /// Ce que dit le document entier.
    pub(crate) fn document_counts(&self) -> Counts {
        let mut counts = Counts::default();
        for content in self.editor.doc.leaves().iter().filter_map(|b| b.content()) {
            let text: String = content
                .iter()
                .map(|x| match x {
                    Inline::Text { text, .. } => text.as_str(),
                    Inline::Break => "\n",
                    _ => "\u{fffc}",
                })
                .collect();
            counts.add(&text);
        }
        counts
    }

    /// La sélection, s'il y en a une.
    pub(crate) fn selection_counts(&self) -> Option<Counts> {
        if self.editor.selection().is_caret() || self.editor.selected_image().is_some() {
            return None;
        }
        let text = self.editor.copy().plain();
        let mut counts = Counts::default();
        counts.add(&text);
        (counts.spaced > 0).then_some(counts)
    }

    pub(crate) fn caret_page(&mut self) -> (usize, usize) {
        let layout = self.layout_now();
        let pages = layout.pages.len().max(1);
        let page = layout
            .caret(&self.editor.selection().focus)
            .map_or_else(|| self.page_in_view(), |c| c.page + 1);
        (page, pages)
    }

    /// Lignes du corps : (page, haut), sans doublon entre cases voisines.
    pub(crate) fn body_lines(&mut self) -> Vec<(usize, i64)> {
        let layout = self.layout_now();
        let mut lines: Vec<(usize, i64)> = layout
            .lines
            .iter()
            .filter(|l| !matches!(l.zone, Zone::Header(_) | Zone::Footer(_) | Zone::Frozen))
            .map(|l| (l.page, (l.top * 10.0).round() as i64))
            .collect();
        lines.sort_unstable();
        lines.dedup();
        lines
    }

    /// Ligne (dans la page) et colonne du curseur, à partir de 1. Rien hors du corps.
    fn line_column(&mut self) -> Option<(usize, usize)> {
        let focus = self.editor.selection().focus.clone();
        let layout = self.layout_now();
        let caret = layout.caret(&focus)?;
        let middle = (caret.top + caret.bottom) / 2.0;
        let line = layout.lines.iter().find(|l| {
            l.page == caret.page && l.block == focus.block && l.top <= middle && middle <= l.bottom
        })?;
        let start = line.stops.iter().map(|s| s.0).min().unwrap_or(0);
        let top = (line.top * 10.0).round() as i64;
        let number = self
            .body_lines()
            .iter()
            .filter(|l| l.0 == caret.page && l.1 < top)
            .count();
        Some((number + 1, focus.offset.saturating_sub(start) + 1))
    }

    /// « Atteindre » : le début de la page demandée, en haut de l'écran.
    pub(crate) fn go_to_page(&mut self, page: usize) {
        let layout = self.layout_now();
        let page = page.clamp(1, layout.pages.len().max(1)) - 1;
        let first = layout
            .lines
            .iter()
            .filter(|l| l.page == page)
            .filter(|l| !matches!(l.zone, Zone::Header(_) | Zone::Footer(_) | Zone::Frozen))
            .min_by(|a, b| a.top.total_cmp(&b.top).then(a.x0.total_cmp(&b.x0)));
        let pos = first.and_then(|l| match l.stops.iter().map(|s| s.0).min() {
            Some(offset) => Some(Pos::new(&l.block, offset)),
            None => layout.hit(page, l.x0 + 1.0, (l.top + l.bottom) / 2.0),
        });
        let Some(pos) = pos else {
            return;
        };
        if self.editor.in_margin() {
            self.act("margin.close", &json!({}));
        }
        self.editor.set_selection(Selection::caret(pos));
        self.reveal_at_top();
    }

    pub(crate) fn set_status_item(&mut self, item: StatusItem, show: bool) {
        // Un mode qu'on ne voit plus ne doit pas rester actif.
        if item == StatusItem::Overtype && !show {
            self.overtype = false;
        }
        if let Err(e) = self.status.set(item, show) {
            self.message = Some(format!("Barre d’état non mémorisée : {e}"));
        }
    }

    /// La valeur écrite à droite de l'entrée du menu, comme dans Word.
    pub(crate) fn status_value(&mut self, item: StatusItem) -> String {
        match item {
            StatusItem::Page => {
                let (page, pages) = self.caret_page();
                format!("{page} sur {pages}")
            }
            StatusItem::Section => (self.editor.section_index() + 1).to_string(),
            StatusItem::Line => self
                .line_column()
                .map_or_else(String::new, |p| p.0.to_string()),
            StatusItem::Column => self
                .line_column()
                .map_or_else(String::new, |p| p.1.to_string()),
            StatusItem::Words => thousands(self.document_counts().words),
            StatusItem::Characters => thousands(self.document_counts().spaced),
            StatusItem::Language => self.caret_language().into(),
            StatusItem::Overtype => if self.overtype {
                "Refrappe"
            } else {
                "Insertion"
            }
            .into(),
            StatusItem::CapsLock => if self.host.caps_lock() {
                "Activé"
            } else {
                "Désactivé"
            }
            .into(),
            StatusItem::Zoom => format!("{:.0} %", self.zoom),
            StatusItem::Spelling | StatusItem::Views | StatusItem::ZoomSlider => String::new(),
        }
    }

    fn status_right(&self) -> Right {
        let y = self.height - theme::STATUS_H;
        let mut x = self.width - 6.0;
        let zoom = self.status.shows(StatusItem::Zoom).then(|| {
            x -= 48.0;
            R::new(x, y + 3.0, 48.0, 22.0)
        });
        let slider = self.status.shows(StatusItem::ZoomSlider).then(|| {
            x -= 22.0;
            let plus = R::new(x, y + 3.0, 22.0, 22.0);
            x -= 102.0;
            let track = R::new(x, y + 4.0, 98.0, 20.0);
            x -= 26.0;
            (R::new(x, y + 3.0, 22.0, 22.0), track, plus)
        });
        let views = self.status.shows(StatusItem::Views).then(|| {
            x -= 98.0;
            R::new(x, y + 2.0, 88.0, 24.0)
        });
        Right {
            zoom,
            slider,
            views,
            left: x - 10.0,
        }
    }

    pub(crate) fn status_bar(&mut self, s: &mut Scene) {
        let y = self.height - theme::STATUS_H;
        let bar = R::new(0.0, y, self.width, theme::STATUS_H);
        s.c.rect(bar, theme::PAPER);
        s.c.rect(R::new(0.0, y, self.width, s.c.hairline()), theme::RULE);
        s.hit(bar, Action::Ui(Ui::Nothing), "état", "");
        let right = self.status_right();
        let cy = y + theme::STATUS_H / 2.0;
        let font = Font::new(theme::UI, 11.5);
        let mut x = 6.0;
        for item in StatusItem::ALL {
            if !self.status.shows(item) {
                continue;
            }
            let go = Action::Ui(Ui::Dialog(DialogKind::GoTo));
            let stats = Action::Ui(Ui::Dialog(DialogKind::Statistics));
            let (text, action, name, tip): (String, Action, String, &str) = match item {
                StatusItem::Page => {
                    let (page, pages) = self.caret_page();
                    (
                        format!("Page {page} sur {pages}"),
                        go,
                        "état:page".into(),
                        "Atteindre (F5)",
                    )
                }
                StatusItem::Section => (
                    format!("Section : {}", self.editor.section_index() + 1),
                    go,
                    "état:section".into(),
                    "Atteindre (F5)",
                ),
                StatusItem::Line | StatusItem::Column => {
                    let Some((line, column)) = self.line_column() else {
                        continue;
                    };
                    if item == StatusItem::Line {
                        (
                            format!("Ligne : {line}"),
                            go,
                            "état:ligne".into(),
                            "Atteindre (F5)",
                        )
                    } else {
                        (
                            format!("Colonne : {column}"),
                            go,
                            "état:colonne".into(),
                            "Atteindre (F5)",
                        )
                    }
                }
                StatusItem::Words => {
                    let all = self.document_counts().words;
                    let s = if all > 1 { "s" } else { "" };
                    let text = match self.selection_counts() {
                        Some(sel) => {
                            format!("{} sur {} mot{s}", thousands(sel.words), thousands(all))
                        }
                        None => format!("{} mot{s}", thousands(all)),
                    };
                    (text, stats, "état:mots".into(), "Statistiques")
                }
                StatusItem::Characters => {
                    let all = self.document_counts().spaced;
                    let s = if all > 1 { "s" } else { "" };
                    let text = match self.selection_counts() {
                        Some(sel) => format!(
                            "{} sur {} caractère{s}",
                            thousands(sel.spaced),
                            thousands(all)
                        ),
                        None => format!("{} caractère{s}", thousands(all)),
                    };
                    (text, stats, "état:caractères".into(), "Statistiques")
                }
                StatusItem::Spelling => (
                    String::new(),
                    cmd("review.spelling"),
                    "état:orthographe".into(),
                    "Orthographe (F7)",
                ),
                StatusItem::Language => (
                    self.caret_language().into(),
                    Action::Menu(MenuId::Language),
                    MenuId::Language.name(),
                    "Langue de vérification",
                ),
                StatusItem::Overtype => (
                    self.status_value(item),
                    cmd("view.overtype"),
                    "état:refrappe".into(),
                    "Insertion ou refrappe",
                ),
                StatusItem::CapsLock => {
                    if !self.host.caps_lock() {
                        continue;
                    }
                    (
                        "Verr. maj".into(),
                        Action::Ui(Ui::Nothing),
                        "état:majuscules".into(),
                        "",
                    )
                }
                StatusItem::Views | StatusItem::ZoomSlider | StatusItem::Zoom => continue,
            };
            let w = if item == StatusItem::Spelling {
                26.0
            } else {
                s.c.text.width(&text, font) + 16.0
            };
            if x + w > right.left {
                break;
            }
            let r = R::new(x, y + 2.0, w, 24.0);
            let open = item == StatusItem::Language && self.menu == Some(MenuId::Language);
            s.backdrop(r, item != StatusItem::CapsLock, open);
            if item == StatusItem::Spelling {
                s.c.icon("spell-check", r.x + 5.0, r.y + 4.0, 16.0, theme::SLATE);
            } else {
                s.c.text(&text, r.x + 8.0, cy, font, theme::SLATE);
            }
            s.hit(r, action, name, tip);
            x = r.right() + 4.0;
        }
        x += 14.0;
        let mut notes = Vec::new();
        if self.editor.in_equation() {
            notes.push("Équation");
        }
        if self.painter.is_some() {
            notes.push("Sélectionner le texte à mettre en forme");
        }
        for note in notes {
            let w = s.c.text.width(note, font);
            if x + w <= right.left {
                s.c.text(note, x, cy, font, theme::SLATE);
                x += w + 22.0;
            }
        }
        if let Some(m) = &self.message {
            let max = (right.left - x).max(0.0);
            if max > 24.0 {
                s.c.text_clipped(m, x, cy, max, font, theme::ROSE);
            }
        }
        if let Some(r) = right.views {
            let views = [
                (
                    "panel-left",
                    cmd("view.outline"),
                    "view.outline",
                    "Volet de navigation",
                    self.nav,
                ),
                (
                    "focus",
                    cmd("view.focus"),
                    "état:concentration",
                    "Concentration (Échap pour sortir)",
                    self.focus,
                ),
                (
                    "file-text",
                    Action::Cmd("view.focus", json!({"on": false})),
                    "état:mode-page",
                    "Page",
                    !self.focus,
                ),
            ];
            for (i, (icon, action, name, tip, on)) in views.into_iter().enumerate() {
                let q = R::new(r.x + i as f32 * 30.0, r.y, 28.0, 24.0);
                s.backdrop(q, true, on);
                s.c.icon(icon, q.x + 6.0, q.y + 4.0, 16.0, theme::SLATE);
                s.hit(q, action, name, tip);
            }
        }
        let button = |s: &mut Scene, r: R, icon: &str, id: &'static str, tip: &str| {
            s.backdrop(r, true, false);
            s.c.icon(icon, r.x + 4.0, r.y + 4.0, 14.0, theme::SLATE);
            s.hit(r, cmd(id), id, tip);
        };
        if let Some((minus, track, plus)) = right.slider {
            button(s, minus, "minus", "view.zoom_out", "Zoom arrière");
            s.c.rect(R::new(track.x, cy - 1.0, track.w, 2.0), theme::RULE);
            let at = track.x + slider_from_zoom(self.zoom) * track.w;
            // Repère à 100 %.
            s.c.rect(
                R::new(track.x + track.w / 2.0, cy - 4.0, s.c.hairline(), 8.0),
                theme::RULE,
            );
            s.c.round(R::new(at - 4.0, cy - 7.0, 8.0, 14.0), 3.0, theme::NAVY);
            s.hit(
                R::new(track.x - 4.0, y, track.w + 8.0, theme::STATUS_H),
                Action::Ui(Ui::ZoomSlider),
                "zoom",
                "",
            );
            button(s, plus, "plus", "view.zoom_in", "Zoom avant");
        }
        if let Some(label) = right.zoom {
            s.backdrop(label, true, self.menu == Some(MenuId::Zoom));
            s.c.text_center(
                &format!("{:.0} %", self.zoom),
                label.x + label.w / 2.0,
                cy,
                font,
                theme::INK,
            );
            s.hit(label, Action::Menu(MenuId::Zoom), "état:zoom", "Zoom");
        }
    }

    pub(crate) fn drag_zoom(&mut self, x: f32) {
        let Some((_, t, _)) = self.status_right().slider else {
            return;
        };
        let v = zoom_from_slider(((x - t.x) / t.w).clamp(0.0, 1.0));
        // Aimanté à 100 %.
        let v = if (v - 100.0).abs() < 8.0 { 100.0 } else { v };
        self.set_zoom(v);
    }

    fn page_in_view(&mut self) -> usize {
        let middle = self.doc_area().y + self.doc_area().h / 2.0;
        self.page_rects()
            .iter()
            .position(|r| r.bottom() >= middle)
            .map_or(1, |i| i + 1)
    }

    /// La boîte « Statistiques » de Word : (libellé, valeur), de la sélection s'il y en a une.
    pub(crate) fn statistics(&mut self) -> Vec<(&'static str, String)> {
        let selection = self.selection_counts();
        let c = selection.unwrap_or_else(|| self.document_counts());
        let mut rows = Vec::new();
        if selection.is_none() {
            rows.push(("Pages", thousands(self.layout_now().pages.len())));
        }
        rows.push(("Mots", thousands(c.words)));
        rows.push((
            "Caractères (espaces non comprises)",
            thousands(c.characters),
        ));
        rows.push(("Caractères (espaces comprises)", thousands(c.spaced)));
        rows.push(("Paragraphes", thousands(c.paragraphs)));
        if selection.is_none() {
            rows.push(("Lignes", thousands(self.body_lines().len())));
        }
        rows
    }
}

/// Curseur de zoom : 100 % au milieu, 10 % à gauche, 500 % à droite.
fn slider_from_zoom(z: f32) -> f32 {
    if z <= 100.0 {
        (z - 10.0) / 180.0
    } else {
        0.5 + (z - 100.0) / 800.0
    }
}

fn zoom_from_slider(t: f32) -> f32 {
    if t <= 0.5 {
        10.0 + t * 180.0
    } else {
        100.0 + (t - 0.5) * 800.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_like_word() {
        let mut c = Counts::default();
        c.add("Le chat dort : oui.\n\u{fffc}");
        assert_eq!(
            (c.words, c.spaced, c.characters, c.paragraphs),
            (4, 19, 15, 1)
        );
        assert_eq!(thousands(1234567), "1\u{a0}234\u{a0}567");
    }
}
