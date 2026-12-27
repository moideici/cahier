//! Boîtes de dialogue : des champs, et une commande du registre à la validation.

use cahier_core::{BlockKind, Inline};
use std::path::Path;

use serde_json::{Value, json};

use super::ribbon::number;
use super::{Action, Scene, Ui};
use crate::canvas::{Font, R};
use crate::theme;
use crate::{App, Modifiers, Pending};

#[derive(Clone, Debug, PartialEq)]
pub enum DialogKind {
    Replace,
    Font,
    Paragraph,
    PageSetup,
    Link,
    Comment,
    Image,
    Table,
    Header,
    Footer,
    Footnote,
    Endnote,
    Caption,
    /// Texte de remplacement d’une image.
    AltText,
    /// Largeur, hauteur et angle d’une image.
    PictureSize,
    SectionTitle,
    LessonHeader,
    AutoCorrect,
    /// « Atteindre » une page.
    GoTo,
    /// Zoom personnalisé.
    Zoom,
    Statistics,
    Unsaved(Pending),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Ok,
    Cancel,
    Discard,
    FindNext,
    ReplaceOne,
    ReplaceAll,
    Browse,
}

pub enum FieldKind {
    Text(String),
    Check(bool),
    Choice(&'static [(&'static str, &'static str)], usize),
}

pub struct Field {
    pub label: &'static str,
    pub kind: FieldKind,
}

impl Field {
    fn text(label: &'static str, value: impl Into<String>) -> Field {
        Field {
            label,
            kind: FieldKind::Text(value.into()),
        }
    }
    fn value(&self) -> &str {
        match &self.kind {
            FieldKind::Text(v) => v,
            FieldKind::Choice(list, i) => list[*i].1,
            FieldKind::Check(_) => "",
        }
    }
    fn checked(&self) -> bool {
        matches!(self.kind, FieldKind::Check(true))
    }
    fn number(&self) -> Option<f64> {
        self.value().trim().replace(',', ".").parse().ok()
    }
}

pub struct Dialog {
    pub kind: DialogKind,
    pub title: &'static str,
    pub fields: Vec<Field>,
    pub focus: usize,
    /// Position du curseur dans le champ, en caractères.
    pub cursor: usize,
    /// Le champ vient d'être atteint : la première frappe le remplace.
    pub fresh: bool,
    pub error: Option<String>,
}

const ALIGN: &[(&str, &str)] = &[
    ("Gauche", "left"),
    ("Centré", "center"),
    ("Droite", "right"),
    ("Justifié", "justify"),
];
const ORIENTATION: &[(&str, &str)] = &[("Portrait", "portrait"), ("Paysage", "landscape")];
const SIZE: &[(&str, &str)] = &[("A4", "A4"), ("A5", "A5"), ("Lettre", "letter")];

/// Millimètres affichés, points dans le document.
fn mm(points: f64) -> String {
    number((points * 25.4 / 72.0 * 10.0).round() / 10.0)
}

impl App {
    pub fn open_dialog(&mut self, kind: DialogKind) {
        let current_page = self.caret_page().0;
        let zoom = self.zoom;
        let (par, marks, _) = self.current_format();
        let selected = self.editor.copy().plain();
        let page = &self.editor.doc.sections[self.editor.section_index()].page;
        let pt = |v: Option<f64>| number((v.unwrap_or(0.0) * 100.0).round() / 100.0);
        let check = |label, on| Field {
            label,
            kind: FieldKind::Check(on),
        };
        let choice = |label, list: &'static [(&'static str, &'static str)], value: &str| Field {
            label,
            kind: FieldKind::Choice(list, list.iter().position(|c| c.1 == value).unwrap_or(0)),
        };
        let (title, fields) = match &kind {
            DialogKind::Replace => (
                "Rechercher et remplacer",
                vec![
                    Field::text("Rechercher", self.search.query.clone()),
                    Field::text("Remplacer par", ""),
                    check("Respecter la casse", false),
                    check("Mot entier", false),
                ],
            ),
            DialogKind::Font => (
                "Police",
                vec![
                    Field::text("Police", marks.font.clone().unwrap_or_default()),
                    Field::text("Taille", number(marks.size.unwrap_or(11.0))),
                    Field::text("Espacement (pt)", pt(marks.spacing)),
                    check("Gras", marks.b == Some(true)),
                    check("Italique", marks.i == Some(true)),
                    check("Petites majuscules", marks.small_caps == Some(true)),
                    check("Majuscules", marks.caps == Some(true)),
                ],
            ),
            DialogKind::Paragraph => (
                "Paragraphe",
                vec![
                    choice("Alignement", ALIGN, par.align.as_deref().unwrap_or("left")),
                    Field::text("Retrait à gauche (pt)", pt(par.indent_left)),
                    Field::text("Retrait à droite (pt)", pt(par.indent_right)),
                    Field::text("Première ligne (pt)", pt(par.indent_first)),
                    Field::text("Espace avant (pt)", pt(par.space_before)),
                    Field::text("Espace après (pt)", pt(par.space_after)),
                    Field::text(
                        "Interligne",
                        match par.line {
                            Some(cahier_core::model::LineSpacing::Multiple(v)) => number(v),
                            _ => "1".into(),
                        },
                    ),
                    check("Paragraphes solidaires", par.keep_next == Some(true)),
                    check("Saut de page avant", par.page_break_before == Some(true)),
                ],
            ),
            DialogKind::PageSetup => (
                "Mise en page",
                vec![
                    Field::text("Marge haute (mm)", mm(page.margins[0])),
                    Field::text("Marge basse (mm)", mm(page.margins[2])),
                    Field::text("Marge gauche (mm)", mm(page.margins[3])),
                    Field::text("Marge droite (mm)", mm(page.margins[1])),
                    choice(
                        "Orientation",
                        ORIENTATION,
                        page.orientation.as_deref().unwrap_or("portrait"),
                    ),
                    choice("Format", SIZE, page.size.as_str().unwrap_or("A4")),
                ],
            ),
            DialogKind::Link => (
                "Insérer un lien",
                vec![
                    Field::text("Texte à afficher", selected.clone()),
                    Field::text("Adresse", marks.link.as_deref().unwrap_or("https://")),
                ],
            ),
            DialogKind::Comment => ("Nouveau commentaire", vec![Field::text("Commentaire", "")]),
            DialogKind::Image => (
                "Insérer une image",
                vec![
                    Field::text("Fichier", ""),
                    Field::text("Texte de remplacement", ""),
                ],
            ),
            DialogKind::Table => (
                "Insérer un tableau",
                vec![
                    Field::text("Nombre de colonnes", "3"),
                    Field::text("Nombre de lignes", "2"),
                ],
            ),
            DialogKind::Header => ("En-tête", vec![Field::text("Texte", "")]),
            DialogKind::Footer => ("Pied de page", vec![Field::text("Texte", "")]),
            DialogKind::Footnote => (
                "Note de bas de page",
                vec![Field::text("Texte de la note", "")],
            ),
            DialogKind::Endnote => ("Note de fin", vec![Field::text("Texte de la note", "")]),
            DialogKind::Caption => {
                // Sur une image : sa légende, déjà écrite ou numérotée.
                let text = match self.picture_texts() {
                    Some((_, caption)) if !caption.is_empty() => caption,
                    _ => self.next_caption(),
                };
                ("Légende", vec![Field::text("Légende", text)])
            }
            DialogKind::AltText => (
                "Texte de remplacement",
                vec![Field::text(
                    "Décrire l’image",
                    self.picture_texts().unwrap_or_default().0,
                )],
            ),
            DialogKind::PictureSize => {
                let (w, h, rot) = self.picture_size().unwrap_or_default();
                let cm = |pt: f64| number((pt / 72.0 * 254.0).round() / 100.0);
                (
                    "Taille de l’image",
                    vec![
                        Field::text("Largeur (cm)", cm(w)),
                        Field::text("Hauteur (cm)", cm(h)),
                        Field::text("Angle (degrés)", number(rot)),
                        check("Garder les proportions", true),
                    ],
                )
            }
            DialogKind::SectionTitle => (
                "Section numérotée",
                vec![Field::text("Titre", selected.clone())],
            ),
            DialogKind::LessonHeader => {
                let now = cahier_core::format::now_iso();
                (
                    "En-tête de leçon",
                    vec![
                        Field::text("Matière — chapitre", ""),
                        Field::text("Date", format!("{} / {}", &now[8..10], &now[5..7])),
                    ],
                )
            }
            DialogKind::AutoCorrect => (
                "Correction automatique",
                vec![Field::text("Remplacer", ""), Field::text("Par", "")],
            ),
            DialogKind::Unsaved(_) => ("Enregistrer les modifications ?", Vec::new()),
            DialogKind::GoTo => (
                "Atteindre",
                vec![Field::text("Numéro de page", current_page.to_string())],
            ),
            DialogKind::Zoom => (
                "Zoom",
                vec![Field::text("Pourcentage", number(zoom.into()))],
            ),
            DialogKind::Statistics => ("Statistiques", Vec::new()),
        };
        self.menu_scroll = 0.0;
        let cursor = fields.first().map_or(0, |f| f.value().chars().count());
        let kind_is_replaced = kind != DialogKind::Caption;
        self.search_focus = false;
        self.menu = None;
        self.dialog = Some(Dialog {
            kind,
            title,
            fields,
            focus: 0,
            cursor,
            // L'adresse garde son début « https:// », la légende son numéro : on écrit à la suite.
            fresh: kind_is_replaced,
            error: None,
        });
    }

    /// « Tableau 2 — » après un tableau, « Figure 3 — » sinon : le numéro suit les légendes
    /// déjà là, comme Insérer une légende de Word.
    fn next_caption(&self) -> String {
        let doc = &self.editor.doc;
        let at = self.editor.selection().focus.block.clone();
        let (mut label, mut counts) = ("Figure", (0, 0));
        let mut reached = false;
        for block in doc.sections.iter().flat_map(|s| s.blocks.iter()) {
            match &block.kind {
                BlockKind::Table { .. } if !reached => label = "Tableau",
                BlockKind::Image(_) if !reached => label = "Figure",
                _ => {}
            }
            if block.style.as_deref() == Some("caption") {
                let text: String = block
                    .content()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| match x {
                        Inline::Text { text, .. } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect();
                counts.0 += usize::from(text.starts_with("Figure "));
                counts.1 += usize::from(text.starts_with("Tableau "));
            }
            reached |= block.id == at;
        }
        let n = if label == "Figure" {
            counts.0
        } else {
            counts.1
        };
        format!("{label} {} — ", n + 1)
    }

    pub(crate) fn focus_field(&mut self, i: usize) {
        let Some(d) = &mut self.dialog else { return };
        let Some(f) = d.fields.get_mut(i) else { return };
        if let FieldKind::Check(on) = &mut f.kind {
            *on = !*on;
        }
        d.focus = i;
        d.cursor = f.value().chars().count();
        d.fresh = !f.value().ends_with("://");
    }

    pub(crate) fn choose(&mut self, i: usize, j: usize) {
        if let Some(d) = &mut self.dialog
            && let Some(f) = d.fields.get_mut(i)
            && let FieldKind::Choice(_, at) = &mut f.kind
        {
            *at = j;
            d.focus = i;
        }
    }

    pub(crate) fn dialog_text(&mut self, text: &str) {
        let Some(d) = &mut self.dialog else { return };
        // La liste suit ce qu'on tape, depuis son début.
        if d.kind == DialogKind::AutoCorrect && d.focus == 0 {
            self.menu_scroll = 0.0;
        }
        let Some(f) = d.fields.get_mut(d.focus) else {
            return;
        };
        match &mut f.kind {
            FieldKind::Text(v) => {
                if d.fresh {
                    v.clear();
                    d.cursor = 0;
                }
                let at = v.char_indices().nth(d.cursor).map_or(v.len(), |c| c.0);
                v.insert_str(at, text);
                d.cursor += text.chars().count();
                d.fresh = false;
                d.error = None;
            }
            FieldKind::Check(on) if text == " " => *on = !*on,
            _ => {}
        }
    }

    pub(crate) fn dialog_key(&mut self, key: &str, mods: Modifiers) {
        if key == "Entrée" && self.auto_enter() {
            return;
        }
        if key == "Entrée" {
            let replace = self
                .dialog
                .as_ref()
                .is_some_and(|d| d.kind == DialogKind::Replace);
            self.dialog_button(if replace {
                Button::FindNext
            } else {
                Button::Ok
            });
            return;
        }
        if mods.ctrl && key == "V" {
            if let Some(t) = self.host.clipboard_text() {
                self.dialog_text(&t.replace(['\r', '\n'], " "));
            }
            return;
        }
        let Some(d) = &mut self.dialog else { return };
        let count = d.fields.len();
        if count == 0 {
            return;
        }
        if key == "Tab" {
            let next = (d.focus + if mods.shift { count - 1 } else { 1 }) % count;
            d.focus = next;
            d.cursor = d.fields[next].value().chars().count();
            d.fresh = !d.fields[next].value().ends_with("://");
            return;
        }
        match &mut d.fields[d.focus].kind {
            FieldKind::Text(v) => {
                let len = v.chars().count();
                let byte = |v: &str, n| v.char_indices().nth(n).map_or(v.len(), |c| c.0);
                match key {
                    "Retour arrière" if d.cursor > 0 => {
                        d.cursor -= 1;
                        v.remove(byte(v, d.cursor));
                    }
                    "Suppr" if d.cursor < len => {
                        v.remove(byte(v, d.cursor));
                    }
                    "Gauche" => d.cursor = d.cursor.saturating_sub(1),
                    "Droite" => d.cursor = (d.cursor + 1).min(len),
                    "Origine" => d.cursor = 0,
                    "Fin" => d.cursor = len,
                    _ => return,
                }
                d.fresh = false;
            }
            FieldKind::Choice(list, at) => match key {
                "Gauche" => *at = at.saturating_sub(1),
                "Droite" => *at = (*at + 1).min(list.len() - 1),
                _ => {}
            },
            FieldKind::Check(_) => {}
        }
    }

    pub(crate) fn dialog_button(&mut self, button: Button) {
        let Some(mut d) = self.dialog.take() else {
            return;
        };
        match (button, d.kind.clone()) {
            (Button::Cancel, _) => {}
            (Button::Discard, DialogKind::Unsaved(pending)) => self.proceed(pending),
            (Button::Ok, DialogKind::Unsaved(pending)) => {
                if self.save() {
                    self.proceed(pending);
                } else {
                    self.dialog = Some(d);
                }
            }
            (Button::Browse, DialogKind::Image) => {
                if let Some(p) = self.host.pick_open(true) {
                    d.fields[0].kind = FieldKind::Text(p.display().to_string());
                }
                self.dialog = Some(d);
            }
            (Button::FindNext | Button::ReplaceOne | Button::ReplaceAll, DialogKind::Replace) => {
                let (query, by) = (
                    d.fields[0].value().to_string(),
                    d.fields[1].value().to_string(),
                );
                let (match_case, whole_word) = (d.fields[2].checked(), d.fields[3].checked());
                self.search.query.clone_from(&query);
                self.search.match_case = match_case;
                self.search.whole_word = whole_word;
                if button == Button::ReplaceAll {
                    self.act(
                        "edit.replace_all",
                        &json!({"query": query, "replace": by, "match_case": match_case, "whole_word": whole_word}),
                    );
                    d.error = self.message.clone();
                } else {
                    if button == Button::ReplaceOne
                        && self.search.results.contains(self.editor.selection())
                    {
                        if by.is_empty() {
                            self.act("text.delete_backward", &Value::Null);
                        } else {
                            self.act("text.insert", &json!({"text": by}));
                        }
                    }
                    let at = self.editor.selection().focus.clone();
                    self.run_search();
                    // Le premier résultat après le curseur, sinon le premier du document.
                    let order: Vec<String> = self
                        .editor
                        .doc
                        .leaves()
                        .iter()
                        .map(|b| b.id.clone())
                        .collect();
                    let rank = |id: &str, offset| (order.iter().position(|x| x == id), offset);
                    let here = rank(&at.block, at.offset);
                    let next = self
                        .search
                        .results
                        .iter()
                        .position(|s| {
                            rank(&s.focus.block, s.focus.offset) > here
                                && *s != *self.editor.selection()
                        })
                        .unwrap_or(0);
                    if self.search.results.is_empty() {
                        d.error = Some("Aucun résultat".into());
                    } else {
                        self.go_to_result(next);
                    }
                }
                self.dialog = Some(d);
            }
            (Button::Ok, _) => {
                if let Err(e) = self.validate(&d) {
                    d.error = Some(e);
                    self.dialog = Some(d);
                }
            }
            _ => self.dialog = Some(d),
        }
    }

    /// Exécute la commande du dialogue ; l'erreur reste affichée dans la boîte.
    fn validate(&mut self, d: &Dialog) -> Result<(), String> {
        let f = &d.fields;
        let text = |i: usize| f[i].value().trim().to_string();
        let need = |i: usize| {
            let t = text(i);
            if t.is_empty() {
                Err(format!("Remplir « {} »", f[i].label))
            } else {
                Ok(t)
            }
        };
        let num = |i: usize| {
            f[i].number()
                .ok_or_else(|| format!("« {} » doit être un nombre", f[i].label))
        };
        let run =
            |app: &mut App, id: &str, p: Value| app.command(id, &p).map_err(|e| e.to_string());
        match d.kind {
            DialogKind::Font => {
                let marks = json!({
                    "font": need(0)?, "size": num(1)?, "spacing": num(2)?,
                    "b": f[3].checked(), "i": f[4].checked(),
                    "smallCaps": f[5].checked(), "caps": f[6].checked(),
                });
                run(self, "format.set", json!({"marks": marks}))
            }
            DialogKind::Paragraph => {
                let par = json!({
                    "align": f[0].value(),
                    "indentLeft": num(1)?, "indentRight": num(2)?, "indentFirst": num(3)?,
                    "spaceBefore": num(4)?, "spaceAfter": num(5)?,
                    "line": num(6)?.clamp(0.5, 10.0),
                    "keepNext": f[7].checked(), "pageBreakBefore": f[8].checked(),
                });
                run(self, "para.set", json!({"par": par}))
            }
            DialogKind::PageSetup => {
                let pt = |mm: f64| (mm * 72.0 / 25.4 * 10.0).round() / 10.0;
                let (top, bottom, left, right) = (num(0)?, num(1)?, num(2)?, num(3)?);
                if [top, bottom, left, right]
                    .iter()
                    .any(|m| !(0.0..=100.0).contains(m))
                {
                    return Err("Les marges vont de 0 à 100 mm".into());
                }
                let margins = [pt(top), pt(right), pt(bottom), pt(left)];
                run(self, "page.margins", json!({"margins": margins}))?;
                run(
                    self,
                    "page.orientation",
                    json!({"orientation": f[4].value()}),
                )?;
                run(self, "page.size", json!({"size": f[5].value()}))
            }
            DialogKind::Link => {
                let url = need(1)?;
                let mut p = json!({"url": url});
                let shown = text(0);
                if !shown.is_empty() && shown != self.editor.copy().plain() {
                    p["text"] = shown.into();
                }
                run(self, "insert.link", p)
            }
            DialogKind::Comment => run(self, "insert.comment", json!({"text": need(0)?})),
            DialogKind::Image => {
                let path = need(0)?;
                let prepared = crate::picture::prepare_file(Path::new(path.trim_matches('"')))?;
                self.insert_picture(prepared, Some(&text(1)));
                Ok(())
            }
            DialogKind::Table => {
                let (cols, rows) = (num(0)? as u64, num(1)? as u64);
                if !(1..=63).contains(&cols) || !(1..=500).contains(&rows) {
                    return Err("1 à 63 colonnes, 1 à 500 lignes".into());
                }
                run(self, "insert.table", json!({"rows": rows, "cols": cols}))
            }
            DialogKind::Header => run(self, "insert.header", json!({"text": need(0)?})),
            DialogKind::Footer => run(self, "insert.footer", json!({"text": need(0)?})),
            DialogKind::Footnote => run(self, "refs.footnote", json!({"text": need(0)?})),
            DialogKind::Endnote => run(self, "refs.endnote", json!({"text": need(0)?})),
            // Une image habillée emporte sa légende ; sinon c'est un paragraphe, comme Word.
            DialogKind::Caption => match self.picture_captioned() {
                true => {
                    self.set_image(&json!({"caption": text(0)}));
                    Ok(())
                }
                false => run(self, "refs.caption", json!({"text": need(0)?})),
            },
            DialogKind::AltText => {
                self.set_image(&json!({"alt": text(0)}));
                Ok(())
            }
            DialogKind::PictureSize => {
                let (w0, h0, _) = self.picture_size().ok_or("Aucune image choisie")?;
                let pt = |v: f64| v / 2.54 * 72.0;
                let (mut w, mut h) = (pt(num(0)?), pt(num(1)?));
                if f[3].checked() {
                    // Celle des deux qu’on a changée entraîne l’autre.
                    if (w - w0).abs() > 0.5 {
                        h = w * h0 / w0;
                    } else if (h - h0).abs() > 0.5 {
                        w = h * w0 / h0;
                    }
                }
                if !(w >= 4.0 && h >= 4.0) {
                    return Err("Dimensions trop petites".into());
                }
                self.set_image(&json!({"width": w, "height": h, "rot": num(2)?}));
                Ok(())
            }
            DialogKind::SectionTitle => run(self, "insert.section_title", json!({"text": text(0)})),
            DialogKind::LessonHeader => run(
                self,
                "insert.lesson_header",
                json!({"subject": need(0)?, "date": text(1)}),
            ),
            DialogKind::GoTo => {
                let page = num(0)?;
                if page < 1.0 {
                    return Err("Les pages commencent à 1".into());
                }
                run(self, "view.go_to", json!({"page": page as u64}))
            }
            DialogKind::Zoom => {
                let percent = num(0)?;
                if !(10.0..=500.0).contains(&percent) {
                    return Err("Le zoom va de 10 à 500 %".into());
                }
                run(
                    self,
                    "view.zoom",
                    json!({"percent": percent.round() as u64}),
                )
            }
            DialogKind::Replace
            | DialogKind::Unsaved(_)
            | DialogKind::AutoCorrect
            | DialogKind::Statistics => Ok(()),
        }
    }

    pub(crate) fn dialog_box(&mut self, s: &mut Scene) {
        let Some(d) = &self.dialog else { return };
        if d.kind == DialogKind::AutoCorrect {
            return self.autocorrect_box(s);
        }
        let statistics = d.kind == DialogKind::Statistics;
        let rows = if statistics {
            self.statistics()
        } else {
            Vec::new()
        };
        let Some(d) = &self.dialog else { return };
        let all = R::new(0.0, 0.0, self.width, self.height);
        s.c.rect(all, [17, 22, 31, 60]);
        s.hit(all, Action::Ui(Ui::Nothing), "voile", "");
        let replace = d.kind == DialogKind::Replace;
        let unsaved = matches!(d.kind, DialogKind::Unsaved(_));
        let w = if replace { 500.0 } else { 440.0 };
        let fields: f32 = d
            .fields
            .iter()
            .map(|f| {
                if matches!(f.kind, FieldKind::Check(_)) {
                    26.0
                } else {
                    36.0
                }
            })
            .sum();
        let extra = if unsaved { 24.0 } else { 0.0 } + rows.len() as f32 * 26.0;
        let h = 56.0 + fields + extra + 68.0;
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
            d.title,
            r.x + 20.0,
            r.y + 28.0,
            Font::new(theme::HEADING, 15.0).bold(),
            theme::NAVY,
        );
        let font = Font::new(theme::UI, 12.5);
        let mut y = r.y + 56.0;
        if unsaved {
            let name = format!(
                "« {} » a changé depuis le dernier enregistrement.",
                self.document_name()
            );
            s.c.text_clipped(&name, r.x + 20.0, y + 8.0, w - 40.0, font, theme::INK);
        }
        for (label, value) in &rows {
            s.c.text(label, r.x + 20.0, y + 12.0, font, theme::SLATE);
            let tw = s.c.text.width(value, font);
            s.c.text(value, r.right() - 20.0 - tw, y + 12.0, font, theme::INK);
            y += 26.0;
        }
        for (i, f) in d.fields.iter().enumerate() {
            let focused = d.focus == i;
            match &f.kind {
                FieldKind::Check(on) => {
                    let q = R::new(r.x + 176.0, y + 4.0, 16.0, 16.0);
                    if *on {
                        s.c.round(q, 3.0, theme::NAVY);
                        s.c.icon("check", q.x + 2.0, q.y + 2.0, 12.0, theme::PAPER);
                    } else {
                        s.c.round(q, 3.0, theme::PAPER);
                        s.c.frame(q, 3.0, theme::SLATE);
                    }
                    if focused {
                        s.c.frame(q.inset(-2.0), 4.0, theme::NAVY);
                    }
                    let tw =
                        s.c.text(f.label, q.right() + 10.0, y + 12.0, font, theme::INK);
                    let hit = R::new(q.x, y, 26.0 + tw, 24.0);
                    s.hit(
                        hit,
                        Action::Ui(Ui::Field(i)),
                        format!("champ:{}", f.label),
                        "",
                    );
                    y += 26.0;
                }
                FieldKind::Text(v) => {
                    s.c.text(f.label, r.x + 20.0, y + 14.0, font, theme::SLATE);
                    let browse = d.kind == DialogKind::Image && i == 0;
                    let q = R::new(
                        r.x + 176.0,
                        y,
                        w - 196.0 - if browse { 96.0 } else { 0.0 },
                        28.0,
                    );
                    s.c.round(q, 4.0, theme::PAPER);
                    s.c.frame(q, 4.0, if focused { theme::NAVY } else { theme::RULE });
                    s.c.push_clip(q.inset(1.0));
                    let before: String =
                        v.chars().take(if focused { d.cursor } else { 0 }).collect();
                    let offset = s.c.text.width(&before, font);
                    let shift = (offset - (q.w - 20.0)).max(0.0);
                    if focused && d.fresh && !v.is_empty() {
                        let tw = s.c.text.width(v, font);
                        s.c.rect(
                            R::new(q.x + 8.0 - shift, q.y + 5.0, tw, 18.0),
                            theme::SELECTION,
                        );
                    }
                    s.c.text(v, q.x + 8.0 - shift, q.y + 14.0, font, theme::INK);
                    if focused {
                        let x = q.x + 8.0 - shift + offset;
                        s.c.rect(R::new(x, q.y + 6.0, s.c.hairline(), 16.0), theme::INK);
                    }
                    s.c.pop_clip();
                    s.hit(
                        q,
                        Action::Ui(Ui::Field(i)),
                        format!("champ:{}", f.label),
                        "",
                    );
                    if browse {
                        let b = R::new(q.right() + 8.0, y, 88.0, 28.0);
                        s.push_button(
                            b,
                            "Parcourir",
                            false,
                            Action::Ui(Ui::Button(Button::Browse)),
                            "parcourir",
                        );
                    }
                    y += 36.0;
                }
                FieldKind::Choice(list, at) => {
                    s.c.text(f.label, r.x + 20.0, y + 14.0, font, theme::SLATE);
                    let cw = (w - 196.0) / list.len() as f32;
                    let whole = R::new(r.x + 176.0, y, w - 196.0, 28.0);
                    s.c.round(whole, 4.0, theme::PAPER);
                    for (j, (label, _)) in list.iter().enumerate() {
                        let q = R::new(whole.x + j as f32 * cw, y, cw, 28.0);
                        if *at == j {
                            s.c.round(q.inset(2.0), 3.0, theme::PRESSED);
                        } else if s.hovered(q) {
                            s.c.round(q.inset(2.0), 3.0, theme::HOVER);
                        }
                        s.c.text_center(label, q.x + cw / 2.0, y + 14.0, font, theme::INK);
                        s.hit(
                            q,
                            Action::Ui(Ui::Choice(i, j)),
                            format!("choix:{label}"),
                            "",
                        );
                    }
                    s.c.frame(whole, 4.0, if focused { theme::NAVY } else { theme::RULE });
                    y += 36.0;
                }
            }
        }
        if let Some(e) = &d.error {
            s.c.text_clipped(
                e,
                r.x + 20.0,
                r.bottom() - 58.0,
                w - 40.0,
                font,
                theme::ROSE,
            );
        }
        let buttons: Vec<(&str, Button, bool, f32, &str)> = if replace {
            vec![
                ("Fermer", Button::Cancel, false, 80.0, "annuler"),
                (
                    "Remplacer tout",
                    Button::ReplaceAll,
                    false,
                    120.0,
                    "remplacer-tout",
                ),
                ("Remplacer", Button::ReplaceOne, false, 96.0, "remplacer"),
                ("Suivant", Button::FindNext, true, 88.0, "ok"),
            ]
        } else if unsaved {
            vec![
                ("Annuler", Button::Cancel, false, 88.0, "annuler"),
                (
                    "Ne pas enregistrer",
                    Button::Discard,
                    false,
                    140.0,
                    "ignorer",
                ),
                ("Enregistrer", Button::Ok, true, 108.0, "ok"),
            ]
        } else if statistics {
            vec![("Fermer", Button::Cancel, true, 88.0, "annuler")]
        } else {
            vec![
                ("Annuler", Button::Cancel, false, 88.0, "annuler"),
                ("OK", Button::Ok, true, 88.0, "ok"),
            ]
        };
        let total: f32 = buttons.iter().map(|b| b.3 + 8.0).sum::<f32>() - 8.0;
        let mut x = r.right() - 20.0 - total;
        for (label, b, primary, bw, name) in buttons {
            let q = R::new(x, r.bottom() - 44.0, bw, 30.0);
            s.push_button(q, label, primary, Action::Ui(Ui::Button(b)), name);
            x += bw + 8.0;
        }
    }
}
