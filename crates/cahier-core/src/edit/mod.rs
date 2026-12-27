//! Opérations d'édition sur un document, avec annulation et rétablissement.
//!
//! L'application et le MCP ne les appellent pas directement : ils passent par le registre
//! (`crate::command`), qui ouvre un pas d'annulation par commande.

mod blocks;
mod format;
mod images;
mod mathops;
mod text;

pub use images::{ImageRef, WRAPS, wrap_of};

use std::sync::Arc;

use crate::assist::{MathAssist, PlainAssist};
use crate::autocorrect::AutoCorrect;
use crate::inline::{self, Inline};
use crate::model::{Block, BlockKind, Document, Extra, Marks, Section};
use crate::position::{Pos, Root, Selection};
use crate::styles::StyleSheet;

pub use blocks::TableSide;
pub use text::{CaseMode, Fragment, Unit};

pub type EditResult<T = ()> = Result<T, String>;

const UNDO_LIMIT: usize = 1000;

/// État restauré par Annuler. Les blocs sont partagés : une copie ne coûte presque rien.
#[derive(Clone)]
struct Snapshot {
    sections: Vec<Section>,
    styles: StyleSheet,
    notes: Extra,
    annotations: Option<serde_json::Value>,
    title: String,
    selection: Selection,
}

pub struct Editor {
    pub doc: Document,
    pub(crate) selection: Selection,
    /// Mise en forme choisie au curseur, pour le prochain caractère tapé.
    pub(crate) pending: Option<Marks>,
    /// Équation en linéaire ou en professionnel : voir `cahier-math`.
    pub(crate) assist: Box<dyn MathAssist>,
    /// Correction automatique de la frappe (hors des maths, qui ont la leur).
    autocorrect: Arc<AutoCorrect>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Curseur après la dernière frappe : les frappes qui se suivent forment un seul pas.
    typing: Option<Pos>,
    revision: u64,
}

impl Editor {
    pub fn new(mut doc: Document) -> Editor {
        for s in &mut doc.sections {
            if s.blocks.is_empty() {
                s.blocks
                    .push(Block::paragraph("bodyText", Vec::new()).into());
            }
        }
        let selection = Selection::caret(doc.start());
        Editor {
            doc,
            selection,
            pending: None,
            assist: Box::new(PlainAssist),
            autocorrect: Arc::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            typing: None,
            revision: 0,
        }
    }

    pub fn set_math_assist(&mut self, assist: Box<dyn MathAssist>) {
        self.assist = assist;
    }

    pub fn set_autocorrect(&mut self, table: Arc<AutoCorrect>) {
        self.autocorrect = table;
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// Change à chaque modification du document, annulation comprise (« faut-il enregistrer,
    /// remettre en page ? »).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Marques qu'aurait le prochain caractère tapé (pour l'état des boutons).
    pub fn caret_marks(&self) -> Marks {
        if let Some(m) = &self.pending {
            return m.clone();
        }
        let (a, _) = self.doc.ordered(&self.selection);
        let offset = a.offset + usize::from(!self.selection.is_caret());
        self.doc
            .block(&a.block)
            .and_then(|b| b.content())
            .map(|c| crate::inline::marks_at(c, offset))
            .unwrap_or_default()
    }

    pub fn set_selection(&mut self, selection: Selection) {
        let s = Selection {
            anchor: self.doc.clamp(&selection.anchor),
            focus: self.doc.clamp(&selection.focus),
        };
        if s != self.selection {
            self.pending = None;
            self.typing = None;
            self.selection = s;
        }
    }

    /// Déplace le curseur ; `extend` garde l'ancre (Maj).
    pub fn move_to(&mut self, focus: Pos, extend: bool) {
        let anchor = if extend {
            self.selection.anchor.clone()
        } else {
            focus.clone()
        };
        self.set_selection(Selection { anchor, focus });
    }

    pub fn select_all(&mut self) {
        let leaves = self.doc.leaves_of(&self.selection.focus.block);
        if let (Some(a), Some(b)) = (leaves.first(), leaves.last()) {
            let s = Selection {
                anchor: Pos::new(&a.id, 0),
                focus: Pos::new(&b.id, crate::position::block_len(b)),
            };
            self.set_selection(s);
        }
    }

    /// Section qui contient le curseur.
    /// Le curseur est-il dans un en-tête ou un pied de page ?
    pub fn in_margin(&self) -> bool {
        matches!(
            self.doc.path(&self.selection.focus.block).map(|p| p.root),
            Some(Root::Header(_) | Root::Footer(_))
        )
    }

    /// Revient de l'en-tête ou du pied au début du texte de la section.
    pub fn leave_margin(&mut self) {
        if !self.in_margin() {
            return;
        }
        let section = self.section_index();
        let first = self
            .doc
            .leaves()
            .into_iter()
            .find(|b| {
                matches!(
                    self.doc.path(&b.id).map(|p| p.root),
                    Some(Root::Body(i)) if i == section
                )
            })
            .map(|b| b.id.clone());
        if let Some(id) = first {
            self.set_selection(Selection::caret(Pos::new(&id, 0)));
        }
    }

    pub fn section_index(&self) -> usize {
        match self.doc.path(&self.selection.focus.block).map(|p| p.root) {
            Some(Root::Body(i) | Root::Header(i) | Root::Footer(i)) => i,
            _ => 0,
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            sections: self.doc.sections.clone(),
            styles: self.doc.styles.clone(),
            notes: self.doc.notes.clone(),
            annotations: self.doc.annotations.clone(),
            title: self.doc.manifest.title.clone(),
            selection: self.selection.clone(),
        }
    }

    fn same_content(&self, s: &Snapshot) -> bool {
        self.doc.sections == s.sections
            && self.doc.styles == s.styles
            && self.doc.notes == s.notes
            && self.doc.annotations == s.annotations
            && self.doc.manifest.title == s.title
    }

    fn restore(&mut self, s: Snapshot) {
        self.doc.sections = s.sections;
        self.doc.styles = s.styles;
        self.doc.notes = s.notes;
        self.doc.annotations = s.annotations;
        self.doc.manifest.title = s.title;
        self.selection = s.selection;
    }

    fn push_undo(&mut self, s: Snapshot) {
        self.undo.push(s);
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.revision += 1;
        self.doc.manifest.modified = crate::format::now_iso();
    }

    /// Applique une modification en un pas d'annulation. En cas d'erreur, rien ne change.
    pub fn transact<T>(&mut self, f: impl FnOnce(&mut Editor) -> EditResult<T>) -> EditResult<T> {
        let before = self.snapshot();
        let pending = self.pending.clone();
        self.typing = None;
        match f(self) {
            Ok(v) => {
                if !self.same_content(&before) {
                    self.push_undo(before);
                }
                Ok(v)
            }
            Err(e) => {
                self.restore(before);
                self.pending = pending;
                Err(e)
            }
        }
    }

    /// Plusieurs commandes en **un seul** pas d'annulation (lot venu du MCP). En cas d'erreur,
    /// rien ne change, historique compris.
    pub fn batch<T, E>(&mut self, f: impl FnOnce(&mut Editor) -> Result<T, E>) -> Result<T, E> {
        let before = self.snapshot();
        let (pending, revision) = (self.pending.clone(), self.revision);
        // Les commandes du lot empilent à part : leur historique est jeté.
        let undo = std::mem::take(&mut self.undo);
        let redo = std::mem::take(&mut self.redo);
        self.typing = None;
        let result = f(self);
        self.undo = undo;
        self.redo = redo;
        self.typing = None;
        match result {
            Ok(v) => {
                if !self.same_content(&before) {
                    self.push_undo(before);
                }
                self.pending = pending;
                Ok(v)
            }
            Err(e) => {
                self.restore(before);
                (self.pending, self.revision) = (pending, revision);
                Err(e)
            }
        }
    }

    /// Frappe au clavier : regroupée par mots, et la correction automatique des maths forme un
    /// pas à part.
    pub fn type_text(&mut self, text: &str) -> EditResult {
        let joins = self.typing.as_ref() == Some(&self.selection.focus)
            && self.selection.is_caret()
            && !text.starts_with(char::is_whitespace)
            && !self.undo.is_empty();
        let before = self.snapshot();
        if let Err(e) = self.insert_text(text) {
            self.restore(before);
            return Err(e);
        }
        if joins {
            self.redo.clear();
            self.revision += 1;
        } else if !self.same_content(&before) {
            self.push_undo(before);
        }
        self.typing = Some(self.selection.focus.clone());
        let typed = self.snapshot();
        let math = self.selection.focus.math.is_some();
        let rewritten = if math {
            self.math_assist_step(text)
        } else {
            self.auto_format(text)
        };
        if rewritten {
            self.push_undo(typed);
            self.typing = None;
        }
        if !math && text.chars().count() == 1 {
            // Un pas à part : Ctrl+Z rend l'abréviation sans effacer ce qui l'a déclenchée.
            self.correct_word(true);
        }
        Ok(())
    }

    /// Correction automatique sur le mot qui précède le curseur : abréviation, puis majuscule de
    /// début de phrase, chacune son pas d'annulation. `typed` : le curseur suit le caractère qui
    /// vient de terminer le mot ; sinon le mot finit au curseur (Entrée, Tab).
    pub fn correct_word(&mut self, typed: bool) -> bool {
        if !self.selection.is_caret() || self.selection.focus.math.is_some() {
            return false;
        }
        let replaced = self.expand_abbreviation(typed);
        let p = self.selection.focus.clone();
        let Some(chars) = self.chars_of(&p.block) else {
            return replaced.is_some();
        };
        let start = replaced.or_else(|| self.autocorrect.finished_word(&chars, p.offset, typed));
        let capital = start.and_then(|at| Some((at, self.autocorrect.capital(&chars, at)?)));
        let Some((at, letter)) = capital else {
            return replaced.is_some();
        };
        self.rewrite(at, at + 1, letter, |lang| lang != "zxx") || replaced.is_some()
    }

    /// Un caractère par position ; les objets comptent pour un signe quelconque.
    fn chars_of(&self, block: &str) -> Option<Vec<char>> {
        let content = self.doc.block(block)?.content()?;
        Some(inline::plain(content).chars().collect())
    }

    /// Remplace l'abréviation ; rend la position du texte mis à sa place.
    fn expand_abbreviation(&mut self, typed: bool) -> Option<usize> {
        let p = self.selection.focus.clone();
        let chars = self.chars_of(&p.block)?;
        let (from, to, new) = if typed {
            self.autocorrect.after_typed(&chars, p.offset)
        } else {
            self.autocorrect.at_end(&chars, p.offset)
        }?;
        // La table est française : pas dans un passage d'une autre langue.
        self.rewrite(from, to, new, |lang| lang.starts_with("fr"))
            .then_some(from)
    }

    /// Remplace `from..to` dans le paragraphe du curseur, qui reste à sa place, en un pas
    /// d'annulation ; `allowed` juge la langue du passage.
    fn rewrite(&mut self, from: usize, to: usize, new: String, allowed: fn(&str) -> bool) -> bool {
        let p = self.selection.focus.clone();
        let Some(content) = self.doc.block(&p.block).and_then(|b| b.content()) else {
            return false;
        };
        let marks = inline::marks_at(content, to);
        if marks.lang.as_deref().is_some_and(|l| !allowed(l)) {
            return false;
        }
        let before = self.snapshot();
        let pending = self.pending.clone();
        let Ok(block) = self.block_mut(&p.block) else {
            return false;
        };
        let Some(content) = block.content_mut() else {
            return false;
        };
        let len = new.chars().count();
        inline::remove(content, from, to);
        inline::insert(content, from, vec![Inline::styled(new, marks)]);
        self.set_caret(Pos::new(&p.block, p.offset + len - (to - from)));
        self.pending = pending;
        self.push_undo(before);
        self.typing = None;
        true
    }

    /// La mise en forme automatique de Word en français, sur le caractère qu'on vient de taper :
    /// guillemets, apostrophe, espace insécable avant `; : ! ?`, `->`, début de liste. Ctrl+Z
    /// rend le texte tel que tapé.
    fn auto_format(&mut self, typed: &str) -> bool {
        let p = self.selection.focus.clone();
        let Some(block) = self.doc.block(&p.block) else {
            return false;
        };
        let BlockKind::Paragraph { content } = &block.kind else {
            return false;
        };
        // Un caractère par position ; les objets comptent pour un signe quelconque.
        let chars: Vec<char> = content
            .iter()
            .flat_map(|x| match x {
                Inline::Text { text, .. } => text.chars().collect::<Vec<_>>(),
                _ => vec!['\u{FFFC}'],
            })
            .collect();
        let at = p.offset;
        if typed.chars().count() != 1 || at == 0 || at > chars.len() {
            return false;
        }
        let c = chars[at - 1];
        let before = at.checked_sub(2).map(|i| chars[i]);
        // Signe de liste en début de paragraphe, suivi d'une espace.
        let plain = block
            .style
            .as_deref()
            .is_none_or(|s| s == "normal" || s == "bodyText");
        if c == ' ' && plain && block.list.is_none() && at <= 3 {
            let marker: String = chars[..at - 1].iter().collect();
            let list = match marker.as_str() {
                "-" | "*" => Some("bullet"),
                "1." | "1)" => Some("number"),
                "a)" | "a." => Some("letter"),
                _ => None,
            };
            if let Some(list) = list {
                let block = p.block.clone();
                let Ok(b) = self.block_mut(&block) else {
                    return false;
                };
                if let Some(content) = b.content_mut() {
                    inline::remove(content, 0, at);
                }
                self.set_caret(Pos::new(&block, 0));
                return self.toggle_list(list).is_ok();
            }
        }
        let opens = before.is_none_or(|b| b.is_whitespace() || "([{«\u{2019}-–—".contains(b));
        let (from, new) = match c {
            '\'' => (at - 1, "\u{2019}".to_string()),
            '"' if opens => (at - 1, "«\u{a0}".to_string()),
            '"' if before == Some(' ') || before == Some('\u{a0}') => (at - 2, "\u{a0}»".into()),
            '"' => (at - 1, "\u{a0}»".to_string()),
            ';' | ':' | '!' | '?' if before == Some(' ') => (at - 2, format!("\u{a0}{c}")),
            '>' if before == Some('-') => (at - 2, "→".to_string()),
            _ => return false,
        };
        let block = p.block.clone();
        // Le texte neuf garde la mise en forme de ce qu'il remplace.
        let marks = inline::marks_at(content, at);
        let Ok(b) = self.block_mut(&block) else {
            return false;
        };
        let Some(content) = b.content_mut() else {
            return false;
        };
        inline::remove(content, from, at);
        let len = new.chars().count();
        inline::insert(content, from, vec![Inline::styled(new, marks)]);
        self.set_caret(Pos::new(&block, from + len));
        true
    }

    pub fn undo(&mut self) -> bool {
        let Some(s) = self.undo.pop() else {
            return false;
        };
        let now = self.snapshot();
        self.restore(s);
        self.redo.push(now);
        self.after_history();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(s) = self.redo.pop() else {
            return false;
        };
        let now = self.snapshot();
        self.restore(s);
        self.undo.push(now);
        self.after_history();
        true
    }

    fn after_history(&mut self) {
        self.pending = None;
        self.typing = None;
        self.revision += 1;
    }
}
