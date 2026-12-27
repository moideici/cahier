//! Le menu du clic droit, comme dans Word : ce qu'il propose dépend de l'endroit. Une entrée
//! qui ne pourrait rien faire n'y est pas.

use cahier_core::model::Image;
use cahier_core::{Inline, Pos, Selection, edit::wrap_of};
use serde_json::{Value, json};

use super::dialogs::DialogKind;
use super::menus::{ColorTarget, MenuId};
use super::status::StatusItem;
use super::{Action, Scene, Ui, cmd};
use crate::canvas::{Font, R};
use crate::picture::PictureAction;
use crate::proofing::{SpellAction, note_lines};
use crate::theme;
use crate::{App, Modifiers};

/// Ce qu'on a visé en ouvrant le menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Text,
    Picture,
    /// Marge haute ou basse, en-tête ou pied fermé : la commande qui l'ouvre.
    Margin(&'static str),
    /// La barre d'état : ce qu'elle affiche.
    StatusBar,
}

#[derive(Clone, Copy, Debug)]
pub struct Context {
    pub place: Place,
    pub x: f32,
    pub y: f32,
    /// Entrée choisie au clavier ou survolée.
    active: Option<usize>,
    /// Sous-menu ouvert, et son entrée choisie.
    open: Option<usize>,
    inner: Option<usize>,
    /// Ce que le presse-papiers permet, lu une fois à l'ouverture : (coller, texte).
    paste: (bool, bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkAction {
    Open,
    Edit,
    Remove,
}

struct Item {
    label: String,
    icon: &'static str,
    shortcut: String,
    action: Action,
    checked: bool,
    strong: bool,
    /// Ligne d'explication : petite, sans action.
    note: bool,
    /// Filet au-dessus.
    rule: bool,
    sub: Vec<Item>,
}

const ROW: f32 = 27.0;
const NOTE: f32 = 16.0;
const RULE: f32 = 9.0;
const MINI: f32 = 262.0;

fn item(icon: &'static str, label: impl Into<String>, action: Action) -> Item {
    Item {
        label: label.into(),
        icon,
        shortcut: String::new(),
        action,
        checked: false,
        strong: false,
        note: false,
        rule: false,
        sub: Vec::new(),
    }
}

fn with(id: &'static str, params: Value) -> Action {
    Action::Cmd(id, params)
}

fn picture(a: PictureAction) -> Action {
    Action::Ui(Ui::Picture(a))
}

fn parent(icon: &'static str, label: &str, sub: Vec<Item>) -> Item {
    let mut i = item(icon, label, Action::Ui(Ui::Nothing));
    i.sub = sub;
    i
}

fn ruled(mut list: Vec<Item>) -> Vec<Item> {
    if let Some(first) = list.first_mut() {
        first.rule = true;
    }
    list
}

fn line(i: &Item) -> f32 {
    if i.note { NOTE } else { ROW }
}

fn height(items: &[Item]) -> f32 {
    items
        .iter()
        .enumerate()
        .map(|(i, x)| line(x) + if x.rule && i > 0 { RULE } else { 0.0 })
        .sum::<f32>()
        + 8.0
}

fn row_top(items: &[Item], index: usize) -> f32 {
    let before: f32 = items
        .iter()
        .take(index + 1)
        .enumerate()
        .map(|(i, x)| {
            let rule = if x.rule && i > 0 { RULE } else { 0.0 };
            rule + if i < index { line(x) } else { 0.0 }
        })
        .sum();
    before + 4.0
}

impl App {
    /// Clic droit.
    pub(crate) fn context_menu(&mut self, x: f32, y: f32) -> Result<(), String> {
        if self.dialog.is_some() || self.tab == crate::scene::Tab::File {
            return Ok(());
        }
        self.menu = None;
        if y >= self.height - theme::STATUS_H {
            self.completion = None;
            self.open_context(Place::StatusBar, x, y);
            return Ok(());
        }
        if !self.doc_area().contains(x, y) {
            return Ok(());
        }
        self.completion = None;
        self.search_focus = false;
        let was_math = self.editor.in_equation();
        let mut place = Place::Text;
        if let Some(i) = self.image_at(x, y) {
            let target = cahier_core::edit::ImageRef {
                block: i.block,
                offset: i.offset,
            };
            if self.editor.selected_image().as_ref() != Some(&target) {
                self.cropping = false;
                self.editor.set_selection(target.selection());
            }
            place = Place::Picture;
        } else if !self.editor.in_margin()
            && let Some(command) = self.margin_at(x, y)
        {
            place = Place::Margin(command);
        } else if !self.spelling_menu_at(x, y) {
            self.proofing.target = None;
            // Comme Word : une sélection sous la souris reste, sinon le curseur y va.
            if !self.in_selection(x, y)
                && let Some(pos) = self.pos_at(x, y)
            {
                self.editor.set_selection(Selection::caret(pos));
            }
        }
        self.follow_context(was_math);
        self.open_context(place, x, y);
        Ok(())
    }

    /// Maj+F10 et la touche Menu : au curseur, ou sur l'image sélectionnée.
    pub(crate) fn context_at_caret(&mut self) {
        self.completion = None;
        self.proofing.target = None;
        let area = self.doc_area();
        let (place, x, y) = match self.placed_selected() {
            Some(i) => {
                let rects = self.page_rects();
                let k = self.ppt();
                let Some(r) = rects.get(i.page) else { return };
                (
                    Place::Picture,
                    r.x + i.rect.x * k + 12.0,
                    r.y + i.rect.y * k + 12.0,
                )
            }
            None => {
                self.reveal_caret();
                let Some(c) = self.caret_screen() else {
                    return;
                };
                if self.editor.selection().is_caret() {
                    // Sur une faute, ses corrections d'abord.
                    let p = self.editor.selection().focus.clone();
                    let found = self
                        .underlined(&p.block)
                        .into_iter()
                        .find(|m| m.from <= p.offset && p.offset <= m.to);
                    if let Some(m) = found {
                        self.stop_walking();
                        self.show_mistake(m);
                    }
                }
                (Place::Text, c.x, c.bottom() + 4.0)
            }
        };
        let x = x.clamp(area.x, area.right());
        let y = y.clamp(area.y, area.bottom());
        self.open_context(place, x, y);
    }

    fn open_context(&mut self, place: Place, x: f32, y: f32) {
        let text = self.host.clipboard_text().is_some_and(|t| !t.is_empty());
        let paste = (
            text || self.fragment.is_some() || self.host.clipboard_image().is_some(),
            text,
        );
        self.open_menu(MenuId::Context, R::new(x, y, 0.0, 0.0));
        self.context = Some(Context {
            place,
            x,
            y,
            active: None,
            open: None,
            inner: None,
            paste,
        });
    }

    fn in_selection(&mut self, x: f32, y: f32) -> bool {
        let selection = self.editor.selection().clone();
        if selection.is_caret() {
            return false;
        }
        let rects = self.page_rects();
        let layout = self.layout_now();
        let k = self.ppt();
        layout.selection(&selection).into_iter().any(|(page, s)| {
            rects.get(page).is_some_and(|r| {
                R::new(r.x + s.x * k, r.y + s.y * k, s.w * k, s.h * k).contains(x, y)
            })
        })
    }

    /// Le lien sous le curseur : adresse et étendue dans son paragraphe.
    fn link_here(&self) -> Option<(String, Selection)> {
        let (a, _) = self.editor.doc.ordered(self.editor.selection());
        let content = self.editor.doc.block(&a.block)?.content()?;
        let at = a.offset;
        let mut start = 0;
        let mut runs: Vec<(usize, usize, Option<&str>)> = Vec::new();
        for x in content {
            let end = start + x.len();
            let link = match x {
                Inline::Text { marks, .. } => marks.link.as_deref(),
                _ => None,
            };
            match runs.last_mut() {
                Some(last) if last.2 == link => last.1 = end,
                _ => runs.push((start, end, link)),
            }
            start = end;
        }
        let (from, to, link) = runs
            .into_iter()
            .find(|r| r.2.is_some() && r.0 <= at && at < r.1)?;
        Some((
            link?.to_string(),
            Selection {
                anchor: Pos::new(&a.block, from),
                focus: Pos::new(&a.block, to),
            },
        ))
    }

    pub(crate) fn link_action(&mut self, action: LinkAction) {
        self.menu = None;
        let Some((url, range)) = self.link_here() else {
            return;
        };
        match action {
            LinkAction::Open => match url.strip_prefix('#') {
                Some(block) => {
                    let pos = Pos::new(block, 0);
                    self.act("cursor.set", &json!({"focus": pos}));
                    self.reveal_at_top();
                }
                None if cahier_core::format::link_is_safe(&url) => self.host.open_url(&url),
                None => self.message = Some("Adresse refusée".into()),
            },
            LinkAction::Edit => {
                self.editor.set_selection(range);
                self.open_dialog(DialogKind::Link);
            }
            LinkAction::Remove => {
                self.editor.set_selection(range);
                self.act("format.unlink", &Value::Null);
            }
        }
    }

    fn key_of(&self, id: &str) -> String {
        self.shortcuts().of(id).unwrap_or("").to_string()
    }

    fn cmd_item(&self, icon: &'static str, label: &str, id: &'static str) -> Item {
        let mut i = item(icon, label, cmd(id));
        i.shortcut = self.key_of(id);
        i
    }

    fn clipboard_items(&mut self) -> Vec<Item> {
        let mut list = Vec::new();
        if !self.editor.selection().is_caret() {
            list.push(self.cmd_item("scissors", "Couper", "edit.cut"));
            list.push(self.cmd_item("copy", "Copier", "edit.copy"));
        }
        let (any, text) = self.context.map_or((false, false), |c| c.paste);
        if any {
            let mut paste = item("clipboard-paste", "Coller", cmd("edit.paste"));
            paste.shortcut = "Ctrl+V".into();
            list.push(paste);
        }
        if text {
            list.push(parent(
                "",
                "Options de collage",
                vec![
                    item(
                        "clipboard-paste",
                        "Garder la mise en forme",
                        cmd("edit.paste"),
                    ),
                    self.cmd_item("type", "Texte uniquement", "edit.paste_text"),
                ],
            ));
        }
        ruled(list)
    }

    fn spelling_items(&mut self) -> Vec<Item> {
        let Some(m) = self.proofing.target.clone() else {
            return Vec::new();
        };
        let spell = |a| Action::Ui(Ui::Spell(a));
        let mut list: Vec<Item> = note_lines(&m.explanation)
            .into_iter()
            .map(|l| {
                let mut i = item("", l, Action::None);
                i.note = true;
                i
            })
            .collect();
        if m.repeated {
            list.push(item(
                "",
                "Supprimer le mot répété",
                spell(SpellAction::Replace(String::new())),
            ));
        } else {
            match self.suggestions() {
                None => list.push(item("", "Recherche…", Action::None)),
                Some(s) if s.is_empty() => list.push(item("", "Aucune suggestion", Action::None)),
                Some(s) => list.extend(s.into_iter().take(5).map(|w| {
                    let mut i = item("", w.clone(), spell(SpellAction::Replace(w)));
                    i.strong = true;
                    i
                })),
            }
        }
        let ignore = if m.grammar {
            "Ignorer une fois"
        } else {
            "Ignorer"
        };
        let mut rest = vec![item("x", ignore, spell(SpellAction::Ignore))];
        if !m.grammar {
            rest.push(item("", "Ignorer tout", spell(SpellAction::IgnoreAll)));
        }
        if !m.repeated && !m.grammar {
            rest.push(item(
                "book-open",
                "Ajouter au dictionnaire",
                spell(SpellAction::Add),
            ));
        }
        list.extend(ruled(rest));
        list
    }

    fn picture_items(&mut self, img: &Image) -> Vec<Item> {
        let mut list = self.clipboard_items();
        let wrap = wrap_of(img).to_string();
        let wraps = [
            ("inline", "Aligné sur le texte"),
            ("square", "Carré"),
            ("topBottom", "Haut et bas"),
            ("behind", "Derrière le texte"),
            ("front", "Devant le texte"),
        ]
        .into_iter()
        .map(|(key, label)| {
            let mut i = item("", label, picture(PictureAction::Wrap(key)));
            i.checked = wrap == key;
            i
        })
        .collect();
        let align = [
            ("text-align-start", "À gauche", "left"),
            ("text-align-center", "Au centre", "center"),
            ("text-align-end", "À droite", "right"),
        ]
        .into_iter()
        .map(|(icon, label, a)| item(icon, label, picture(PictureAction::Align(a))))
        .collect();
        let turned = img.extra.contains_key("rot");
        let mut turns = vec![
            item(
                "rotate-cw",
                "90° à droite",
                picture(PictureAction::Turn(90)),
            ),
            item("", "90° à gauche", picture(PictureAction::Turn(-90))),
        ];
        if turned {
            turns.push(item("", "Redresser", picture(PictureAction::Turn(0))));
        }
        list.extend(ruled(vec![
            parent("text-wrap", "Habillage", wraps),
            parent("layers", "Aligner", align),
            parent("rotate-cw", "Rotation", turns),
            item("frame", "Rogner", picture(PictureAction::Crop)),
            item(
                "square-dashed",
                "Taille…",
                Action::Ui(Ui::Dialog(DialogKind::PictureSize)),
            ),
        ]));
        list.extend(ruled(vec![
            item(
                "captions",
                "Légende…",
                Action::Ui(Ui::Dialog(DialogKind::Caption)),
            ),
            item(
                "message-square",
                "Texte de remplacement…",
                Action::Ui(Ui::Dialog(DialogKind::AltText)),
            ),
        ]));
        list.extend(ruled(vec![
            item(
                "image",
                "Remplacer l’image…",
                picture(PictureAction::Replace),
            ),
            item(
                "file-output",
                "Enregistrer l’image…",
                picture(PictureAction::SaveAs),
            ),
            item("eraser", "Réinitialiser", picture(PictureAction::Reset)),
            item("layers", "Compresser", picture(PictureAction::Compress)),
        ]));
        let mut delete = item("x", "Supprimer", picture(PictureAction::Delete));
        delete.shortcut = "Suppr".into();
        list.extend(ruled(vec![delete]));
        list
    }

    fn table_items(&self) -> Vec<Item> {
        let insert = vec![
            item("", "Lignes au-dessus", cmd("table.row_above")),
            item("", "Lignes en dessous", cmd("table.row_below")),
            item("", "Colonnes à gauche", cmd("table.column_left")),
            item("", "Colonnes à droite", cmd("table.column_right")),
        ];
        let delete = vec![
            item("", "Lignes", cmd("table.delete_row")),
            item("", "Colonnes", cmd("table.delete_column")),
            item("", "Tableau", cmd("table.delete")),
        ];
        ruled(vec![
            parent("plus", "Insérer", insert),
            parent("minus", "Supprimer", delete),
            item(
                "table",
                "Fusionner avec la droite",
                cmd("table.merge_right"),
            ),
            item(
                "paint-bucket",
                "Trame de fond",
                Action::Menu(MenuId::Color(ColorTarget::Cell)),
            ),
            item("grid-2x2", "Bordures", Action::Menu(MenuId::CellBorders)),
            item("panel-top", "Ligne d’en-tête", cmd("table.header_row")),
        ])
    }

    fn math_items(&mut self) -> Vec<Item> {
        let mut list = self.clipboard_items();
        list.extend(ruled(vec![
            item("type", "Professionnel", cmd("equation.professional")),
            item("code", "Linéaire", cmd("equation.linear")),
            item("square", "En ligne ou hors texte", cmd("equation.display")),
        ]));
        if !self.editor.selection().is_caret() {
            list.push(item(
                "case-sensitive",
                "Texte normal",
                cmd("equation.normal_text"),
            ));
        }
        let matrix = vec![
            item("plus", "Insérer une ligne", cmd("equation.row_add")),
            item("plus", "Insérer une colonne", cmd("equation.column_add")),
            item("minus", "Supprimer la ligne", cmd("equation.row_delete")),
            item(
                "minus",
                "Supprimer la colonne",
                cmd("equation.column_delete"),
            ),
        ];
        if self.in_matrix() {
            list.extend(ruled(matrix));
        }
        let mut leave = item("x", "Sortir de l’équation", cmd("equation.toggle"));
        leave.shortcut = "Alt+=".into();
        list.extend(ruled(vec![leave]));
        list
    }

    /// Le curseur est-il dans une matrice ou un système ?
    fn in_matrix(&self) -> bool {
        use cahier_core::{BlockKind, NodeKind};
        let p = &self.editor.selection().focus;
        let (Some(at), Some(block)) = (&p.math, self.editor.doc.block(&p.block)) else {
            return false;
        };
        let root = match &block.kind {
            BlockKind::Math { m, .. } => Some(m),
            _ => block.content().and_then(|c| {
                let mut offset = 0;
                c.iter().find_map(|x| {
                    let here = offset;
                    offset += x.len();
                    match x {
                        Inline::Math { m } if here == p.offset => Some(m),
                        _ => None,
                    }
                })
            }),
        };
        let Some(mut seq) = root else { return false };
        for step in &at.path {
            let Some(node) = seq.node_at(step.at) else {
                return false;
            };
            if matches!(node.kind, NodeKind::Matrix | NodeKind::EqArray) {
                return true;
            }
            let Some(next) = node.args.get(step.arg) else {
                return false;
            };
            seq = next;
        }
        false
    }

    fn text_items(&mut self) -> Vec<Item> {
        if self.editor.in_equation() {
            return self.math_items();
        }
        let mut list = self.spelling_items();
        list.extend(self.clipboard_items());
        if self.editor.is_in_table() {
            list.extend(self.table_items());
        }
        let level = self
            .editor
            .doc
            .block(&self.editor.selection().focus.block)
            .and_then(|b| b.list.as_ref())
            .map(|l| l.level);
        if let Some(level) = level {
            let mut indent = vec![self.cmd_item(
                "list-indent-increase",
                "Augmenter le retrait",
                "para.indent",
            )];
            // Au premier niveau, il n'y a rien à remonter.
            if level > 0 {
                indent.push(self.cmd_item(
                    "list-indent-decrease",
                    "Diminuer le retrait",
                    "para.outdent",
                ));
            }
            indent.extend([
                item(
                    "list-ordered",
                    "Recommencer à 1",
                    cmd("para.restart_numbering"),
                ),
                item("list", "Puces", cmd("para.bullets")),
                item("list-ordered", "Numérotation", cmd("para.numbering")),
            ]);
            list.extend(ruled(indent));
        }
        let mut format = vec![
            item("type", "Police…", Action::Ui(Ui::Dialog(DialogKind::Font))),
            item(
                "pilcrow",
                "Paragraphe…",
                Action::Ui(Ui::Dialog(DialogKind::Paragraph)),
            ),
        ];
        format[0].shortcut = self.key_of("format.set");
        list.extend(ruled(format));
        let link = match self.link_here() {
            Some(_) => {
                let act = |a| Action::Ui(Ui::Link(a));
                vec![
                    item("link", "Ouvrir le lien", act(LinkAction::Open)),
                    item("pencil-line", "Modifier le lien…", act(LinkAction::Edit)),
                    item("x", "Supprimer le lien", act(LinkAction::Remove)),
                ]
            }
            None => {
                let mut i = item("link", "Lien…", Action::Ui(Ui::Dialog(DialogKind::Link)));
                i.shortcut = self.key_of("insert.link");
                vec![i]
            }
        };
        list.extend(ruled(link));
        if !self.editor.in_margin() {
            list.push(item(
                "message-square-plus",
                "Nouveau commentaire",
                Action::Ui(Ui::Dialog(DialogKind::Comment)),
            ));
        } else {
            list.extend(ruled(vec![
                item(
                    "hash",
                    "Numéro de page",
                    with("insert.field", json!({"field": "page"})),
                ),
                item(
                    "calendar",
                    "Date",
                    with("insert.field", json!({"field": "date"})),
                ),
                item("check", "Fermer l’en-tête et le pied", cmd("margin.close")),
            ]));
        }
        list
    }

    fn context_items(&mut self) -> Vec<Item> {
        let Some(context) = self.context else {
            return Vec::new();
        };
        match context.place {
            Place::Margin(command) => {
                let label = if command == "header.edit" {
                    "Modifier l’en-tête"
                } else {
                    "Modifier le pied de page"
                };
                vec![
                    item("pencil-line", label, cmd(command)),
                    item(
                        "hash",
                        "Numéro de page",
                        with(
                            "insert.page_number",
                            json!({"header": command == "header.edit"}),
                        ),
                    ),
                ]
            }
            Place::Picture => {
                let img = self
                    .editor
                    .selected_image()
                    .and_then(|r| self.editor.image(&r.block, r.offset))
                    .cloned();
                img.map_or_else(Vec::new, |i| self.picture_items(&i))
            }
            Place::Text => self.text_items(),
            Place::StatusBar => self.status_items(),
        }
    }

    /// « Personnaliser la barre d'état » : une case par élément, sa valeur à droite. Le menu
    /// reste ouvert, comme dans Word.
    fn status_items(&mut self) -> Vec<Item> {
        StatusItem::ALL
            .into_iter()
            .map(|which| {
                let mut i = item("", which.label(), Action::Ui(Ui::Status(which)));
                i.checked = self.status.shows(which);
                i.shortcut = self.status_value(which);
                i.rule = which == StatusItem::Views;
                i
            })
            .collect()
    }

    pub(crate) fn popup_context(&mut self, s: &mut Scene) {
        let Some(context) = self.context else {
            return;
        };
        let items = self.context_items();
        if items.is_empty() {
            return;
        }
        let bar = context.place == Place::Text && !self.editor.in_equation();
        let width = panel_width(s, &items).max(232.0);
        let tall = height(&items);
        let room = self.height - theme::TITLE_H - 6.0;
        let bar_h = if bar { 70.0 } else { 0.0 };
        let h = tall.min(room - bar_h);
        let x = context.x.min(self.width - width - 6.0).max(6.0);
        // Sans place dessous, le menu passe au-dessus du point, comme Word.
        let above = context.y - h - 20.0;
        let y = if context.y + h > self.height - 6.0 && above >= theme::TITLE_H + bar_h {
            above
        } else {
            context
                .y
                .min(self.height - h - 6.0)
                .max(theme::TITLE_H + bar_h)
        };
        if bar {
            self.mini_bar(s, x.min(self.width - MINI - 6.0).max(6.0), y - bar_h);
        }
        let r = R::new(x, y, width, h);
        let scroll = self.menu_scroll.min((tall - h).max(0.0));
        self.menu_scroll = scroll;
        draw_panel(s, r, &items, context.active.or(context.open), scroll, "");
        let Some(open) = context.open.filter(|i| items.get(*i).is_some()) else {
            return;
        };
        let parent = &items[open];
        if parent.sub.is_empty() {
            return;
        }
        let w = panel_width(s, &parent.sub);
        let h = height(&parent.sub).min(room);
        let x = if r.right() + w - 4.0 < self.width - 6.0 {
            r.right() - 4.0
        } else {
            (r.x - w + 4.0).max(6.0)
        };
        let y = (r.y + row_top(&items, open) - 4.0 - scroll)
            .min(self.height - h - 6.0)
            .max(theme::TITLE_H);
        draw_panel(
            s,
            R::new(x, y, w, h),
            &parent.sub,
            context.inner,
            0.0,
            "sous:",
        );
    }

    /// La mini barre de mise en forme de Word, au-dessus du menu.
    fn mini_bar(&mut self, s: &mut Scene, x: f32, y: f32) {
        let (_, marks, _) = self.current_format();
        let r = R::new(x, y, MINI, 64.0);
        s.c.shadow(r, 6.0);
        s.c.round(r, 6.0, theme::PAPER);
        s.c.frame(r, 6.0, theme::RULE);
        s.hit(r, Action::Ui(Ui::Nothing), "mini", "");
        let font = Font::new(theme::UI, 12.0);
        let combo = |s: &mut Scene, r: R, value: &str, menu: MenuId, name: &str| {
            s.c.frame(r, 4.0, theme::RULE);
            s.backdrop(r, true, false);
            s.c.text_clipped(
                value,
                r.x + 7.0,
                r.y + r.h / 2.0,
                r.w - 22.0,
                font,
                theme::INK,
            );
            s.chevron(r.right() - 14.0, r.y + r.h / 2.0, theme::SLATE);
            s.hit(r, Action::Menu(menu), name, "");
        };
        combo(
            s,
            R::new(x + 6.0, y + 6.0, 122.0, 24.0),
            marks.font.as_deref().unwrap_or(""),
            MenuId::Font,
            "mini:police",
        );
        let size = super::ribbon::number(marks.size.unwrap_or(11.0)).replace('.', ",");
        combo(
            s,
            R::new(x + 132.0, y + 6.0, 56.0, 24.0),
            &size,
            MenuId::Size,
            "mini:taille",
        );
        let button = |s: &mut Scene, at: f32, row: f32, icon: &str, action: Action, on: bool| {
            let r = R::new(at, row, 26.0, 24.0);
            s.backdrop(r, true, on);
            s.c.icon(icon, r.x + 5.0, r.y + 4.0, 16.0, theme::INK);
            let name = format!("mini:{icon}");
            s.hit(r, action, name, "");
        };
        button(
            s,
            x + 196.0,
            y + 6.0,
            "a-arrow-up",
            cmd("format.grow"),
            false,
        );
        button(
            s,
            x + 226.0,
            y + 6.0,
            "a-arrow-down",
            cmd("format.shrink"),
            false,
        );
        let second = [
            ("bold", cmd("format.bold"), marks.b == Some(true)),
            ("italic", cmd("format.italic"), marks.i == Some(true)),
            ("underline", cmd("format.underline"), marks.is_underlined()),
            (
                "highlighter",
                Action::Menu(MenuId::Color(ColorTarget::Highlight)),
                false,
            ),
            (
                "baseline",
                Action::Menu(MenuId::Color(ColorTarget::Text)),
                false,
            ),
            ("list", cmd("para.bullets"), false),
            ("list-ordered", cmd("para.numbering"), false),
            ("remove-formatting", cmd("format.clear"), false),
        ];
        for (i, (icon, action, on)) in second.into_iter().enumerate() {
            button(s, x + 6.0 + i as f32 * 31.0, y + 34.0, icon, action, on);
        }
    }

    /// La souris choisit l'entrée qu'elle survole et ouvre son sous-menu.
    pub(crate) fn hover_context(&mut self, x: f32, y: f32) {
        let hit = self
            .targets()
            .into_iter()
            .rev()
            .find(|h| h.r.contains(x, y));
        let Some(name) = hit.map(|h| h.name) else {
            return;
        };
        let items = self.context_items();
        let Some(context) = &mut self.context else {
            return;
        };
        if let Some(label) = name.strip_prefix("sous:item:") {
            context.inner = context.open.and_then(|o| {
                items
                    .get(o)
                    .and_then(|p| p.sub.iter().position(|i| i.label == label))
            });
            context.active = None;
        } else if let Some(label) = name.strip_prefix("item:")
            && let Some(i) = items.iter().position(|i| i.label == label)
        {
            context.active = Some(i);
            context.open = (!items[i].sub.is_empty()).then_some(i);
            context.inner = None;
        }
    }

    /// Clic sur une entrée à sous-menu.
    pub(crate) fn open_sub(&mut self, index: usize) {
        if let Some(c) = &mut self.context {
            c.open = Some(index);
            c.active = Some(index);
            c.inner = None;
        }
    }

    /// Flèches, Entrée et Échap dans le menu. `true` : traité.
    pub(crate) fn context_key(&mut self, key: &str, _mods: Modifiers) -> bool {
        let items = self.context_items();
        let Some(mut c) = self.context else {
            return false;
        };
        let inside = c.open.filter(|_| c.inner.is_some());
        let list: &[Item] = match inside {
            Some(o) => items.get(o).map_or(&[], |p| &p.sub),
            None => &items,
        };
        let current = if inside.is_some() { c.inner } else { c.active };
        let step = |from: Option<usize>, by: isize| -> Option<usize> {
            let n = list.len() as isize;
            let start = from.map_or(if by > 0 { -1 } else { n }, |i| i as isize);
            (1..=n)
                .map(|k| (start + by * k).rem_euclid(n) as usize)
                .find(|i| list[*i].action != Action::None)
        };
        let mut activate = None;
        match key {
            "Bas" | "Haut" => {
                let next = step(current, if key == "Bas" { 1 } else { -1 });
                if inside.is_some() {
                    c.inner = next;
                } else {
                    c.active = next;
                    c.open = None;
                }
            }
            "Droite" | "Entrée" if inside.is_none() => {
                if let Some(i) = c.active {
                    if let Some(p) = items.get(i).filter(|p| !p.sub.is_empty()) {
                        c.open = Some(i);
                        c.inner = p.sub.iter().position(|x| x.action != Action::None);
                    } else if key == "Entrée" {
                        activate = items.get(i).map(|x| (x.action.clone(), x.label.clone()));
                    }
                }
            }
            "Entrée" => {
                activate = current
                    .and_then(|i| list.get(i))
                    .map(|x| (x.action.clone(), format!("sous:item:{}", x.label)));
            }
            "Gauche" | "Échap" if c.open.is_some() => {
                c.open = None;
                c.inner = None;
            }
            "Échap" => {
                self.menu = None;
                return true;
            }
            _ => return true,
        }
        self.context = Some(c);
        // La liste suit l'entrée choisie quand la fenêtre est basse.
        if let Some(i) = c.active {
            let bottom = row_top(&items, i) + ROW;
            let room = self.height - theme::TITLE_H - 76.0;
            self.menu_scroll = if bottom > room {
                bottom - room + 4.0
            } else {
                0.0
            };
        }
        if let Some((action, name)) = activate {
            let name = if name.starts_with("sous:") {
                name
            } else {
                format!("item:{name}")
            };
            // Le même chemin que le clic, depuis la place de l'entrée.
            let hit = self.targets().into_iter().rev().find(|h| h.name == name);
            let r = hit.map_or(self.menu_anchor, |h| h.r);
            self.press_action(action, r);
        }
        true
    }
}

fn panel_width(s: &mut Scene, items: &[Item]) -> f32 {
    let font = Font::new(theme::UI, 12.5);
    let small = Font::new(theme::UI, 11.0);
    items
        .iter()
        .map(|i| {
            let shortcut = if i.shortcut.is_empty() {
                0.0
            } else {
                s.c.text.width(&i.shortcut, small) + 18.0
            };
            let label = s.c.text.width(&i.label, font.bold());
            label + shortcut + 58.0
        })
        .fold(170.0, f32::max)
        .min(340.0)
}

fn draw_panel(
    s: &mut Scene,
    r: R,
    items: &[Item],
    active: Option<usize>,
    scroll: f32,
    prefix: &str,
) {
    s.c.shadow(r, 6.0);
    s.c.round(r, 6.0, theme::PAPER);
    s.c.frame(r, 6.0, theme::RULE);
    s.hit(r, Action::Ui(Ui::Nothing), "panneau", "");
    s.c.push_clip(r.inset(1.0));
    let mut y = r.y + 4.0 - scroll;
    for (index, i) in items.iter().enumerate() {
        if i.rule && index > 0 {
            s.c.rect(
                R::new(r.x + 32.0, y + RULE / 2.0, r.w - 40.0, s.c.hairline()),
                theme::RULE,
            );
            y += RULE;
        }
        let row = R::new(r.x + 4.0, y, r.w - 8.0, line(i));
        y += row.h;
        if row.bottom() < r.y || row.y > r.bottom() {
            continue;
        }
        if i.note {
            let small = Font::new(theme::UI, 11.0);
            s.c.text_clipped(
                &i.label,
                row.x + 29.0,
                row.y + NOTE / 2.0,
                row.w - 34.0,
                small,
                theme::SLATE,
            );
            continue;
        }
        let enabled = i.action != Action::None;
        if active == Some(index) && enabled {
            s.c.round(row, 4.0, theme::HOVER);
        }
        let color = if enabled { theme::INK } else { theme::SLATE };
        let cy = row.y + ROW / 2.0;
        if i.checked {
            s.c.icon("check", row.x + 7.0, cy - 7.0, 14.0, theme::NAVY);
        } else if !i.icon.is_empty() {
            s.c.icon(i.icon, row.x + 7.0, cy - 7.0, 14.0, theme::NAVY);
        }
        let mut font = Font::new(theme::UI, 12.5);
        font.bold = i.strong;
        s.c.text_clipped(&i.label, row.x + 29.0, cy, row.w - 40.0, font, color);
        if !i.shortcut.is_empty() {
            let small = Font::new(theme::UI, 11.0);
            let w = s.c.text.width(&i.shortcut, small);
            s.c.text(&i.shortcut, row.right() - w - 8.0, cy, small, theme::SLATE);
        }
        if !i.sub.is_empty() {
            s.c.icon(
                "chevron-right",
                row.right() - 17.0,
                cy - 5.0,
                10.0,
                theme::SLATE,
            );
        }
        // Seule la partie visible se clique.
        let top = row.y.max(r.y);
        let visible = R::new(row.x, top, row.w, row.bottom().min(r.bottom()) - top);
        let action = if i.sub.is_empty() {
            i.action.clone()
        } else {
            Action::Ui(Ui::Submenu(index))
        };
        s.hit(visible, action, format!("{prefix}item:{}", i.label), "");
    }
    s.c.pop_clip();
}
