//! Vérification du document : fautes par bloc, dictionnaire personnel, F7, correction
//! automatique et saisie semi-automatique.

pub mod external;
#[cfg(not(windows))]
pub mod hunspell;
pub mod speller;
pub mod table;
#[cfg(windows)]
pub mod windows;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use cahier_core::{Block, Inline, Pos, Selection};
use serde_json::json;

use crate::App;
use crate::canvas::R;
use crate::scene::menus::MenuId;
use speller::{Factory, Service};

const DICTIONARY: &str = "dictionnaire.txt";

#[derive(Clone, Debug, PartialEq)]
pub struct Mistake {
    pub block: String,
    pub from: usize,
    pub to: usize,
    pub word: String,
    pub lang: String,
    pub repeated: bool,
    pub replacement: Option<String>,
    pub grammar: bool,
    /// Propositions et explication d'une faute de grammaire.
    pub suggestions: Vec<String>,
    pub explanation: String,
    /// Rang de cette faute parmi celles du même mot dans le bloc (« Ignorer » n'en vise qu'une).
    pub nth: usize,
}

/// Ce que propose le menu d'une faute.
#[derive(Clone, Debug, PartialEq)]
pub enum SpellAction {
    Replace(String),
    Ignore,
    IgnoreAll,
    Add,
}

#[derive(Default)]
pub struct Proofing {
    pub(crate) service: Option<Service>,
    /// Dictionnaire de Cahier et mots de `CUSTOM.DIC`.
    words: HashSet<String>,
    own_words: Vec<String>,
    file: PathBuf,
    ignored: HashSet<String>,
    ignored_once: HashSet<(String, String, usize)>,
    /// La faute dont le menu est ouvert.
    pub(crate) target: Option<Mistake>,
    /// F7 : après une réponse, passer à la faute suivante.
    walking: bool,
    /// F7 attend la fin de la vérification.
    wanted: bool,
    /// Où la dernière frappe a laissé le curseur : le mot en cours n'est pas souligné.
    pub(crate) typing_at: Option<Pos>,
}

/// Un passage d'une seule langue : position, langue (vide : automatique), texte.
pub(crate) struct Segment {
    pub offset: usize,
    pub lang: String,
    pub text: String,
}

fn normal(word: &str) -> String {
    word.replace('\'', "’")
}

impl Mistake {
    /// Ce qui la désigne pour « Ignorer » : la grammaire et l'orthographe se comptent à part.
    fn key(&self) -> (String, String, usize) {
        let kind = if self.grammar { "¶" } else { "" };
        let word = format!("{kind}{}", normal(&self.word));
        (self.block.clone(), word, self.nth)
    }
}

/// Mots que Word ne vérifie pas : nombres, sigles en majuscules, adresses.
fn skipped(word: &str) -> bool {
    word.chars().any(|c| c.is_numeric())
        || (word.chars().count() > 1
            && word.chars().any(char::is_alphabetic)
            && !word.chars().any(char::is_lowercase))
        || word.contains('@')
        || word.contains("://")
        || word.starts_with("www.")
}

/// Lit un dictionnaire de mots, en UTF-16 (celui de Word) ou en UTF-8.
fn read_words(path: &Path) -> Vec<String> {
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    let text = match bytes.strip_prefix(&[0xFF, 0xFE]) {
        Some(rest) => {
            let units: Vec<u16> = rest
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
        None => String::from_utf8_lossy(&bytes).into_owned(),
    };
    text.lines()
        .map(|l| normal(l.trim().trim_start_matches('\u{feff}')))
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

impl Proofing {
    pub(crate) fn load(dir: &Path) -> Proofing {
        let file = dir.join(DICTIONARY);
        let own_words = read_words(&file);
        Proofing {
            words: own_words.iter().cloned().collect(),
            own_words,
            file,
            ..Default::default()
        }
    }

    /// Un mot en minuscules du dictionnaire vaut aussi avec une majuscule ; l'élision ne compte
    /// pas (« l’Untel »).
    fn in_dictionary(&self, word: &str) -> bool {
        let word = normal(word);
        let known = |w: &str| self.words.contains(w) || self.words.contains(&w.to_lowercase());
        known(&word)
            || word
                .split_once('’')
                .is_some_and(|(head, rest)| head.chars().count() <= 2 && known(rest))
    }

    fn accepts(&self, m: &Mistake) -> bool {
        if self.ignored_once.contains(&m.key()) {
            return true;
        }
        // Un mot répété ou une faute de grammaire ne dépendent pas du dictionnaire.
        !m.grammar
            && !m.repeated
            && (skipped(&m.word)
                || self.ignored.contains(&normal(&m.word))
                || self.in_dictionary(&m.word))
    }

    fn add_word(&mut self, word: &str) -> Result<(), String> {
        let word = normal(word);
        if self.words.insert(word.clone()) {
            self.own_words.push(word);
            if let Some(dir) = self.file.parent() {
                fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            fs::write(&self.file, self.own_words.join("\n") + "\n").map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

/// Longueurs, en caractères, du début et de la fin communs, sans recouvrement.
fn common_ends(a: &str, b: &str) -> (usize, usize) {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    (head, tail)
}

/// Les dictionnaires personnels de Word sous `%APPDATA%` ; aucun n'est écrit.
fn word_dictionaries(appdata: &Path) -> Vec<PathBuf> {
    let office = appdata.join("Microsoft/Office/16.0");
    let mut out = vec![
        appdata.join("Microsoft/UProof/CUSTOM.DIC"),
        office.join("RoamingCustom.dic"),
    ];
    // Selon le compte, Office le range sous un dossier à son nom.
    for entry in fs::read_dir(&office).into_iter().flatten().flatten() {
        out.push(entry.path().join("Proofing/RoamingCustom.dic"));
    }
    out
}

/// Jours et mois que la saisie semi-automatique propose, comme Word.
const COMPLETIONS: &[&str] = &[
    "lundi",
    "mardi",
    "mercredi",
    "jeudi",
    "vendredi",
    "samedi",
    "dimanche",
    "janvier",
    "février",
    "avril",
    "juillet",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

fn completion_of(word: &str) -> Option<String> {
    let lower = word.to_lowercase();
    // « sept » et « vend » sont des mots : Entrée doit y rester Entrée.
    if lower.chars().count() < 4 || matches!(lower.as_str(), "sept" | "vend") {
        return None;
    }
    let full = COMPLETIONS
        .iter()
        .find(|c| c.starts_with(&lower) && **c != lower)?;
    Some(full.chars().skip(lower.chars().count()).collect())
}

/// Une explication en lignes courtes pour un menu, quatre au plus.
pub(crate) fn note_lines(text: &str) -> Vec<String> {
    const WIDTH: usize = 46;
    const LINES: usize = 4;
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(l) if l.chars().count() + word.chars().count() < WIDTH => {
                l.push(' ');
                l.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    if lines.len() > LINES {
        lines.truncate(LINES);
        lines[LINES - 1].push('…');
    }
    lines
}

impl App {
    /// Branche un correcteur, qui travaille sur son fil.
    pub fn start_spelling(&mut self, factory: Factory) {
        self.proofing.service = Some(Service::start(factory));
    }

    /// Le vérificateur externe s'il y en a un, sinon le correcteur du système (Windows, ou
    /// Hunspell) ; et les mots des dictionnaires personnels de Word, lus seulement.
    pub fn start_system_spelling(&mut self) {
        #[cfg(windows)]
        self.start_spelling(external::factory(windows::factory()));
        #[cfg(not(windows))]
        self.start_spelling(external::factory(hunspell::factory()));
        if let Some(appdata) = std::env::var_os("APPDATA") {
            for path in word_dictionaries(Path::new(&appdata)) {
                self.import_dictionary(&path);
            }
        }
    }

    pub fn import_dictionary(&mut self, path: &Path) {
        self.proofing.words.extend(read_words(path));
    }

    /// Première ouverture : les entrées de correction automatique de Word.
    pub fn import_autocorrect_once(&mut self) {
        // Word n'existe que sous Windows : ailleurs, ne rien tenter ni signaler.
        if cfg!(windows) && self.autocorrect.imported() == 0 {
            self.autocorrect.import();
        }
    }

    /// Une réponse est attendue : la fenêtre doit revenir la lire.
    pub fn background_pending(&self) -> bool {
        self.autocorrect.importing() || self.proofing.service.as_ref().is_some_and(|s| s.pending())
    }

    /// Lit ce que les fils ont rendu ; `true` s'il faut redessiner.
    pub fn poll_background(&mut self) -> bool {
        let mut changed = false;
        if let Some(done) = self.autocorrect.poll() {
            self.message = Some(match done {
                Ok(n) => format!("{n} entrées de Word importées"),
                Err(e) => format!("Importation impossible : {e}"),
            });
            self.editor.set_autocorrect(self.autocorrect.compiled());
            changed = true;
        }
        if self.proofing.service.as_mut().is_some_and(Service::poll) {
            changed = true;
        }
        if changed {
            self.review_resume();
        }
        changed
    }

    /// Essais sans fenêtre : vérifie tout le document et attend les réponses.
    pub fn finish_checking(&mut self) {
        loop {
            self.document_mistakes();
            if let Some(m) = self.proofing.target.clone()
                && !m.grammar
                && let Some(s) = &mut self.proofing.service
            {
                s.suggestions(&m.lang, &m.word);
            }
            let Some(s) = &mut self.proofing.service else {
                return;
            };
            if !s.wait_one() {
                break;
            }
            while s.wait_one() {}
            self.review_resume();
        }
    }

    pub(crate) fn segments(&self, block: &Block) -> Vec<Segment> {
        let Some(content) = block.content() else {
            return Vec::new();
        };
        let sheet = &self.editor.doc.styles;
        let (_, base) = sheet.resolve_par(block);
        let mut out: Vec<Segment> = Vec::new();
        let mut at = 0;
        for x in content {
            let (text, lang) = match x {
                Inline::Text { text, marks } => {
                    let lang = marks.lang.clone().or_else(|| {
                        sheet
                            .resolve_marks(&base, marks)
                            .lang
                            .filter(|l| !l.starts_with("fr"))
                    });
                    (text.clone(), Some(lang.unwrap_or_default()))
                }
                Inline::Break => ("\n".into(), None),
                // Équation, image, champ : un signe d'objet garde les positions.
                _ => ("\u{fffc}".into(), None),
            };
            let n = text.chars().count();
            match out.last_mut() {
                Some(s) if lang.as_ref().is_none_or(|l| *l == s.lang) => s.text.push_str(&text),
                _ => out.push(Segment {
                    offset: at,
                    lang: lang.unwrap_or_default(),
                    text,
                }),
            }
            at += n;
        }
        out.retain(|s| s.lang != "zxx" && s.text.chars().any(char::is_alphabetic));
        out
    }

    /// Fautes connues d'un bloc ; ce qui ne l'est pas encore est demandé au correcteur.
    pub(crate) fn mistakes_in(&mut self, id: &str) -> Vec<Mistake> {
        let Some(block) = self.editor.doc.block(id) else {
            return Vec::new();
        };
        if self.proofing.service.is_none() {
            return Vec::new();
        }
        let segments = self.segments(block);
        let mut found = Vec::new();
        let Some(service) = &mut self.proofing.service else {
            return found;
        };
        for segment in segments {
            let Some(checked) = service.checked(&segment.lang, &segment.text) else {
                continue;
            };
            let chars: Vec<char> = segment.text.chars().collect();
            for issue in &checked.issues {
                let Some(word) = chars.get(issue.start..issue.start + issue.len) else {
                    continue;
                };
                found.push(Mistake {
                    block: id.into(),
                    from: segment.offset + issue.start,
                    to: segment.offset + issue.start + issue.len,
                    word: word.iter().collect(),
                    lang: checked.lang.clone(),
                    repeated: issue.repeated,
                    replacement: issue.replacement.clone(),
                    grammar: issue.grammar,
                    suggestions: issue.suggestions.clone(),
                    explanation: issue.explanation.clone(),
                    nth: 0,
                });
            }
        }
        found.sort_by_key(|m| (m.from, m.grammar));
        for i in 1..found.len() {
            found[i].nth = found[..i]
                .iter()
                .filter(|m| m.word == found[i].word && m.grammar == found[i].grammar)
                .count();
        }
        found.retain(|m| !self.proofing.accepts(m) && !(m.grammar && m.word.contains('\u{fffc}')));
        // Un passage n'a qu'un soulignement : l'orthographe d'abord.
        let spelled: Vec<(usize, usize)> = found
            .iter()
            .filter(|m| !m.grammar)
            .map(|m| (m.from, m.to))
            .collect();
        found.retain(|m| !m.grammar || !spelled.iter().any(|(a, b)| m.from < *b && *a < m.to));
        found
    }

    /// Fautes à souligner : pas le mot en train d'être tapé.
    pub(crate) fn underlined(&mut self, id: &str) -> Vec<Mistake> {
        let focus = self.editor.selection().focus.clone();
        let typing = self.proofing.typing_at.as_ref() == Some(&focus);
        let mut found = self.mistakes_in(id);
        found.retain(|m| {
            // La grammaire attend aussi que le curseur ait quitté le passage.
            let on_it =
                m.to == focus.offset || m.grammar && m.from < focus.offset && focus.offset < m.to;
            !(typing && m.block == focus.block && on_it)
        });
        found
    }

    /// Toutes les fautes du document, dans l'ordre du texte.
    pub fn document_mistakes(&mut self) -> Vec<Mistake> {
        let ids: Vec<String> = self
            .editor
            .doc
            .leaves()
            .iter()
            .filter(|b| b.content().is_some())
            .map(|b| b.id.clone())
            .collect();
        ids.iter().flat_map(|id| self.mistakes_in(id)).collect()
    }

    /// F7 et Alt+F7 : la faute suivante à partir du curseur, avec ses suggestions.
    pub(crate) fn review(&mut self, walking: bool) {
        if self.proofing.service.as_ref().is_none_or(|s| s.dead) {
            self.message = Some("Correcteur de Windows indisponible".into());
            return;
        }
        self.proofing.walking = walking;
        self.proofing.wanted = true;
        self.document_mistakes();
        self.message = Some("Vérification…".into());
        self.review_resume();
    }

    fn review_resume(&mut self) {
        if !self.proofing.wanted {
            return;
        }
        let mistakes = self.document_mistakes();
        if self.proofing.service.as_ref().is_some_and(|s| s.pending()) {
            return;
        }
        self.proofing.wanted = false;
        self.message = None;
        let order: Vec<String> = self
            .editor
            .doc
            .leaves()
            .iter()
            .map(|b| b.id.clone())
            .collect();
        let rank = |id: &str| order.iter().position(|x| x == id);
        let (start, _) = self.editor.doc.ordered(self.editor.selection());
        let here = (rank(&start.block), start.offset);
        // Après le curseur, sinon on reprend au début.
        let next = mistakes
            .iter()
            .find(|m| (rank(&m.block), m.from) >= here)
            .or_else(|| mistakes.first())
            .cloned();
        match next {
            Some(m) => self.show_mistake(m),
            None => {
                self.menu = None;
                self.proofing.walking = false;
                self.message = Some("Vérification terminée : aucune faute".into());
            }
        }
    }

    fn mistake_rect(&mut self, m: &Mistake) -> Option<R> {
        let selection = Selection {
            anchor: Pos::new(&m.block, m.from),
            focus: Pos::new(&m.block, m.to),
        };
        let rects = self.page_rects();
        let layout = self.layout_now();
        let k = self.ppt();
        let (page, s) = *layout.found(&selection).first()?;
        let r = rects.get(page)?;
        Some(R::new(r.x + s.x * k, r.y + s.y * k, s.w * k, s.h * k))
    }

    /// Sélectionne la faute et ouvre son menu.
    pub(crate) fn show_mistake(&mut self, m: Mistake) {
        self.editor.set_selection(Selection {
            anchor: Pos::new(&m.block, m.from),
            focus: Pos::new(&m.block, m.to),
        });
        self.reveal_caret();
        let anchor = self.mistake_rect(&m).unwrap_or_default();
        self.open_menu(MenuId::Spelling, anchor);
        if !m.grammar
            && let Some(s) = &mut self.proofing.service
        {
            s.suggestions(&m.lang, &m.word);
        }
        self.proofing.target = Some(m);
    }

    /// Clic droit sur un mot souligné. `false` : rien à corriger là.
    pub(crate) fn spelling_menu_at(&mut self, x: f32, y: f32) -> bool {
        if !self.doc_area().contains(x, y) {
            return false;
        }
        let Some(pos) = self.pos_at(x, y) else {
            return false;
        };
        let found = self
            .mistakes_in(&pos.block)
            .into_iter()
            .find(|m| m.from <= pos.offset && pos.offset <= m.to);
        let Some(m) = found else {
            return false;
        };
        self.proofing.walking = false;
        self.show_mistake(m);
        true
    }

    /// Une faute ouverte à la main ne fait pas partie d’une vérification F7.
    pub(crate) fn stop_walking(&mut self) {
        self.proofing.walking = false;
    }

    /// Suggestions de la faute ouverte ; `None` tant qu'elles se calculent.
    pub(crate) fn suggestions(&mut self) -> Option<Vec<String>> {
        let m = self.proofing.target.clone()?;
        if m.grammar {
            return Some(m.suggestions);
        }
        let service = self.proofing.service.as_mut()?;
        let mut list = service.suggestions(&m.lang, &m.word)?.clone();
        if let Some(r) = m.replacement {
            list.retain(|s| *s != r);
            list.insert(0, r);
        }
        list.truncate(7);
        Some(list)
    }

    pub(crate) fn spell_action(&mut self, action: SpellAction) {
        self.menu = None;
        let Some(m) = self.proofing.target.take() else {
            return;
        };
        let after = match action {
            SpellAction::Replace(with) => {
                // Un mot répété s'efface avec l'espace qui le précède.
                let from = if m.repeated && with.is_empty() {
                    m.from.saturating_sub(1)
                } else {
                    m.from
                };
                // En grammaire, seul ce qui change est réécrit : le reste garde sa mise en forme.
                let (start, end, new) = if m.grammar {
                    let (head, tail) = common_ends(&m.word, &with);
                    let new: String = with
                        .chars()
                        .skip(head)
                        .take(with.chars().count() - head - tail)
                        .collect();
                    (from + head, m.to - tail, new)
                } else {
                    (from, m.to, with.clone())
                };
                if let Err(e) = self.editor.replace_range(&m.block, start, end, &new) {
                    self.message = Some(e);
                }
                from + with.chars().count()
            }
            SpellAction::Ignore => {
                self.proofing.ignored_once.insert(m.key());
                m.to
            }
            SpellAction::IgnoreAll => {
                self.proofing.ignored.insert(normal(&m.word));
                m.to
            }
            SpellAction::Add => {
                if let Err(e) = self.proofing.add_word(&m.word) {
                    self.message = Some(format!("Dictionnaire : {e}"));
                }
                m.to
            }
        };
        self.editor
            .set_selection(Selection::caret(Pos::new(&m.block, after)));
        self.proofing.typing_at = None;
        if self.proofing.walking {
            self.review(true);
        }
    }

    /// Langue du passage au curseur, telle que la barre d'état la dit.
    pub(crate) fn caret_language(&mut self) -> &'static str {
        let focus = self.editor.selection().focus.clone();
        let marks = self.editor.caret_marks();
        let lang = match marks.lang {
            Some(l) => l,
            None => self
                .editor
                .doc
                .block(&focus.block)
                .and_then(|b| {
                    let s = self.segments(b);
                    let s = s.iter().rev().find(|s| s.offset <= focus.offset)?;
                    if !s.lang.is_empty() {
                        return Some(s.lang.clone());
                    }
                    let service = self.proofing.service.as_ref()?;
                    service.known_language("", &s.text).map(str::to_string)
                })
                .unwrap_or_else(|| "fr-FR".into()),
        };
        match lang.split('-').next() {
            Some("fr") => "Français",
            Some("en") => "Anglais",
            Some("it") => "Italien",
            Some("zxx") => "Sans vérification",
            _ => "Autre langue",
        }
    }

    /// Langues pour lesquelles Windows a un dictionnaire ; vide tant qu'on ne sait pas.
    pub(crate) fn has_dictionary(&self, lang: &str) -> bool {
        self.proofing
            .service
            .as_ref()
            .and_then(|s| s.languages.as_ref())
            .is_none_or(|l| speller::resolve(l, lang).is_some())
    }

    /// Choisir la langue : la sélection, sinon tout le paragraphe.
    pub(crate) fn set_language(&mut self, lang: &str) {
        self.menu = None;
        let before = self.editor.selection().clone();
        if before.is_caret() {
            let id = before.focus.block.clone();
            let len = self
                .editor
                .doc
                .block(&id)
                .and_then(Block::content)
                .map_or(0, |c| cahier_core::inline::len(c));
            if len > 0 && before.focus.math.is_none() {
                self.editor.set_selection(Selection {
                    anchor: Pos::new(&id, 0),
                    focus: Pos::new(&id, len),
                });
            }
        }
        self.act("format.language", &json!({"lang": lang}));
        if before.is_caret() {
            self.editor.set_selection(before);
        }
    }

    // ----- saisie semi-automatique -----

    /// Après une frappe : la fin du jour ou du mois commencé.
    pub(crate) fn update_completion(&mut self) {
        self.completion = None;
        let selection = self.editor.selection();
        if !selection.is_caret() || selection.focus.math.is_some() || !self.autocorrect.on() {
            return;
        }
        let at = selection.focus.offset;
        let Some(content) = self
            .editor
            .doc
            .block(&selection.focus.block)
            .and_then(Block::content)
        else {
            return;
        };
        let chars: Vec<char> = cahier_core::inline::plain(content).chars().collect();
        if chars.get(at).is_some_and(|c| c.is_alphabetic()) {
            return;
        }
        let at = at.min(chars.len());
        let start = chars[..at]
            .iter()
            .rposition(|c| !c.is_alphabetic())
            .map_or(0, |i| i + 1);
        let word: String = chars[start..at].iter().collect();
        self.completion = completion_of(&word).map(|rest| (selection.focus.clone(), word, rest));
    }

    /// La proposition encore valable au curseur.
    pub(crate) fn pending_completion(&self) -> Option<(String, String)> {
        let (at, word, rest) = self.completion.as_ref()?;
        let selection = self.editor.selection();
        (selection.is_caret() && selection.focus == *at).then(|| (word.clone(), rest.clone()))
    }

    /// Entrée : accepte la proposition.
    pub(crate) fn accept_completion(&mut self) -> bool {
        let Some((_, rest)) = self.pending_completion() else {
            return false;
        };
        self.completion = None;
        self.act("text.insert", &json!({"text": rest}));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completions() {
        assert_eq!(completion_of("lun"), None);
        assert_eq!(completion_of("Merc").as_deref(), Some("redi"));
        assert_eq!(completion_of("sept"), None);
        assert_eq!(completion_of("lundi"), None);
    }

    #[test]
    fn only_what_changes() {
        assert_eq!(
            common_ends("tes cahier rouge", "tes cahiers rouges"),
            (10, 0)
        );
        assert_eq!(common_ends("mange ,puis", "mange, puis"), (5, 4));
        assert_eq!(common_ends("les les", "les"), (3, 0));
    }

    #[test]
    fn word_dictionaries_are_found_and_read() {
        let dir = std::env::temp_dir().join(cahier_core::id::new('t'));
        let proofing = dir.join("Microsoft/Office/16.0/un-compte/Proofing");
        fs::create_dir_all(&proofing).unwrap();
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(
            "Valbrune\r\nAubry\r\n"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        fs::write(proofing.join("RoamingCustom.dic"), &bytes).unwrap();
        let words: Vec<String> = word_dictionaries(&dir)
            .iter()
            .flat_map(|p| read_words(p))
            .collect();
        assert_eq!(words, ["Valbrune", "Aubry"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn words_word_does_not_check() {
        assert!(skipped("ADN"));
        assert!(skipped("H2O"));
        assert!(!skipped("Paris"));
    }
}
