//! Registre de commandes : toute action de l'interface, du clavier, de la palette et du MCP
//! passe par ici (`docs/contrats.md`).
//!
//! Une commande du cœur est exécutée tout de suite. Une commande qui dépend de la fenêtre, de la
//! géométrie ou du système (zoom, ligne du dessus, ouvrir un fichier…) est seulement validée ici :
//! `Effect::App` demande à l'application de la faire.

use std::fmt;
use std::sync::OnceLock;

use serde_json::{Map, Value, json};

use crate::assist::MathKey;
use crate::edit::{CaseMode, EditResult, Editor, Fragment, TableSide, Unit};
use crate::inline::Inline;
use crate::math::{MathNode, NodeKind, Seq};
use crate::model::{Block, BlockKind, Borders, Columns, Image, LineSpacing, Marks, PageSetup};
use crate::position::{Pos, Selection};
use crate::styles::Style;

/// Qui peut appeler la commande (`docs/2-decisions.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Document,
    Preference,
    View,
    Person,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Str,
    Num,
    Int,
    Bool,
    Obj,
    List,
}

#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub name: &'static str,
    pub kind: Kind,
    pub required: bool,
}

type Handler = fn(&mut Editor, &Args) -> EditResult<Value>;

#[derive(Clone, Copy)]
enum Run {
    /// Un pas d'annulation.
    Tx(Handler),
    /// Gère elle-même l'historique, ou ne modifie pas le document.
    Raw(Handler),
    /// Exécutée par l'application.
    App,
}

pub struct Command {
    pub id: &'static str,
    /// Nom Word en français.
    pub label: &'static str,
    /// Onglet du ruban, ou chaîne vide (clavier et palette seulement).
    pub tab: &'static str,
    pub group: &'static str,
    pub class: Class,
    pub params: &'static [Param],
    /// Noms internes Word (`Bold`) ou noms de `raccourcis.json` : d'où viennent les raccourcis.
    pub word: &'static [&'static str],
    run: Run,
}

/// Ce qu'une commande a produit.
#[derive(Debug, PartialEq)]
pub enum Effect {
    Done(Value),
    /// À exécuter par l'application.
    App,
}

#[derive(Debug, PartialEq)]
pub enum CommandError {
    Unknown(String),
    Forbidden(&'static str),
    Params(String),
    Failed(String),
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CommandError::Unknown(id) => write!(f, "commande inconnue : {id}"),
            CommandError::Forbidden(id) => write!(f, "commande réservée à l’application : {id}"),
            CommandError::Params(s) => write!(f, "paramètres : {s}"),
            CommandError::Failed(s) => f.write_str(s),
        }
    }
}
impl std::error::Error for CommandError {}

/// Paramètres validés.
pub struct Args<'a>(&'a Map<String, Value>);

impl Args<'_> {
    fn has(&self, k: &str) -> bool {
        self.0.contains_key(k)
    }
    /// Position d’une image en ligne, si c’en est une.
    fn offset(&self) -> Option<usize> {
        self.0
            .get("offset")
            .and_then(Value::as_u64)
            .map(|n| n as usize)
    }
    fn str(&self, k: &str) -> &str {
        self.0.get(k).and_then(Value::as_str).unwrap_or("")
    }
    fn opt_str(&self, k: &str) -> Option<String> {
        self.0.get(k).and_then(Value::as_str).map(Into::into)
    }
    fn num(&self, k: &str, default: f64) -> f64 {
        self.0.get(k).and_then(Value::as_f64).unwrap_or(default)
    }
    fn int(&self, k: &str, default: usize) -> usize {
        self.0
            .get(k)
            .and_then(Value::as_u64)
            .map_or(default, |n| n as usize)
    }
    fn bool(&self, k: &str) -> bool {
        self.0.get(k).and_then(Value::as_bool).unwrap_or(false)
    }
    fn get<T: serde::de::DeserializeOwned>(&self, k: &str) -> EditResult<T> {
        let v = self.0.get(k).cloned().unwrap_or(Value::Null);
        serde_json::from_value(v).map_err(|e| format!("« {k} » : {e}"))
    }
    /// Couleur `#RRGGBB` ou `@jeton` ; absente : retour à la couleur du style.
    fn color(&self, k: &str) -> EditResult<Option<String>> {
        match self.opt_str(k) {
            Some(c) if !crate::format::valid_color(&c) => Err(format!("couleur invalide : {c}")),
            c => Ok(c),
        }
    }
}

const fn p(name: &'static str, kind: Kind) -> Param {
    Param {
        name,
        kind,
        required: true,
    }
}
const fn o(name: &'static str, kind: Kind) -> Param {
    Param {
        name,
        kind,
        required: false,
    }
}

fn done() -> EditResult<Value> {
    Ok(Value::Null)
}
fn ok(r: EditResult) -> EditResult<Value> {
    r.map(|()| Value::Null)
}

fn toggle(ed: &mut Editor, on: fn(&Marks) -> bool, set: fn(&mut Marks, bool)) -> EditResult<Value> {
    let value = !ed.selection_marks().iter().all(on);
    ok(ed.format_marks(|m| set(m, value)))
}

fn resize(ed: &mut Editor, up: bool) -> EditResult<Value> {
    // Les paliers de la liste de tailles de Word.
    const SIZES: [f64; 16] = [
        8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 24.0, 26.0, 28.0, 36.0, 48.0,
        72.0,
    ];
    let now = ed
        .selection_marks()
        .first()
        .and_then(|m| m.size)
        .unwrap_or(11.0);
    let next = if up {
        SIZES
            .iter()
            .copied()
            .find(|s| *s > now)
            .unwrap_or(now + 10.0)
    } else {
        SIZES
            .iter()
            .rev()
            .copied()
            .find(|s| *s < now)
            .unwrap_or(now - 1.0)
    };
    ok(ed.format_marks(|m| m.size = Some(next.clamp(1.0, 1638.0))))
}

fn mv(ed: &mut Editor, a: &Args, to: Option<Pos>) -> EditResult<Value> {
    if let Some(p) = to {
        ed.move_to(p, a.bool("extend"));
    }
    done()
}

fn paragraph_edge(ed: &mut Editor, a: &Args, down: bool) -> EditResult<Value> {
    let focus = ed.selection().focus.clone();
    let leaves = ed.doc.leaves_of(&focus.block);
    let i = leaves.iter().position(|b| b.id == focus.block).unwrap_or(0);
    let to = if down {
        match leaves.get(i + 1) {
            Some(b) => Pos::new(&b.id, 0),
            None => Pos::new(&focus.block, crate::position::block_len(leaves[i])),
        }
    } else if focus.offset > 0 {
        Pos::new(&focus.block, 0)
    } else {
        Pos::new(&leaves[i.saturating_sub(1)].id, 0)
    };
    mv(ed, a, Some(to))
}

fn set_align(ed: &mut Editor, a: &Args) -> EditResult<Value> {
    let align = a.str("align").to_string();
    if !["left", "center", "right", "justify", "distribute"].contains(&align.as_str()) {
        return Err("alignement inconnu".into());
    }
    ok(ed.for_paragraphs(|b| b.par.align = Some(align.clone())))
}

fn structure(a: &Args) -> EditResult<MathNode> {
    let kind = NodeKind::from_code(a.str("kind"))
        .ok_or_else(|| format!("structure inconnue : {}", a.str("kind")))?;
    let mut n = MathNode::new(kind);
    if kind == NodeKind::Matrix {
        let (rows, cols) = (a.int("rows", 2).clamp(1, 20), a.int("cols", 2).clamp(1, 20));
        n.cols = cols;
        n.args = vec![Seq::default(); rows * cols];
    } else if a.has("rows") && matches!(kind, NodeKind::EqArray) {
        n.args = vec![Seq::default(); a.int("rows", 2).clamp(1, 20)];
    }
    for key in ["chr", "begChr", "endChr", "sepChr", "type", "pos", "limLoc"] {
        if let Some(v) = a.opt_str(key) {
            n.props.insert(key.into(), v.into());
        }
    }
    for key in ["degHide", "subHide", "supHide"] {
        if a.bool(key) {
            n.props.insert(key.into(), true.into());
        }
    }
    if let Some(name) = a.opt_str("name")
        && kind == NodeKind::Func
    {
        let mut marks = Map::new();
        marks.insert("sty".into(), "p".into());
        n.args[0] = Seq(vec![crate::math::MathItem::Run { text: name, marks }]);
    }
    Ok(n)
}

fn image_ext(ext: &str) -> EditResult<String> {
    let ext = ext.to_ascii_lowercase();
    if !["png", "jpg", "jpeg", "gif", "bmp", "webp", "svg"].contains(&ext.as_str()) {
        return Err("format d’image non pris en charge".into());
    }
    Ok(ext)
}

fn insert_image(ed: &mut Editor, a: &Args) -> EditResult<Value> {
    let data = crate::base64::decode(a.str("data")).ok_or("image illisible")?;
    let ext = image_ext(a.str("ext"))?;
    let (w, h) = (a.num("width", 0.0), a.num("height", 0.0));
    if !(w > 0.0 && h > 0.0 && w <= 5000.0 && h <= 5000.0) {
        return Err("dimensions d’image invalides".into());
    }
    let max = ed.doc.sections[ed.section_index()].page.text_width();
    let k = (max / w).min(1.0);
    let src = ed.doc.add_media(data, &ext);
    let image = Image {
        src,
        width: (w * k * 10.0).round() / 10.0,
        height: (h * k * 10.0).round() / 10.0,
        alt: a.opt_str("alt"),
        ..Default::default()
    };
    let before = image_blocks(ed);
    ed.insert_blocks(vec![Block::new(BlockKind::Image(image))])?;
    // L’identifiant donné à l’insertion : l’application sélectionne l’image posée.
    let new = image_blocks(ed).into_iter().find(|id| !before.contains(id));
    Ok(json!({"block": new}))
}

fn image_blocks(ed: &Editor) -> Vec<String> {
    ed.doc
        .leaves()
        .iter()
        .filter(|b| matches!(b.kind, BlockKind::Image(_)))
        .map(|b| b.id.clone())
        .collect()
}

fn insert_link(ed: &mut Editor, a: &Args) -> EditResult<Value> {
    let url = a.str("url").to_string();
    if !crate::format::link_is_safe(&url) {
        return Err("lien refusé : https, http, mailto ou #bloc".into());
    }
    let marks = Marks {
        link: Some(url.clone()),
        style: Some("hyperlink".into()),
        ..Default::default()
    };
    if ed.selection().is_caret() || a.has("text") {
        let text = a.opt_str("text").unwrap_or(url);
        ok(ed.insert_inline(vec![Inline::styled(text, marks)]))
    } else {
        ok(ed.format_marks(|m| {
            m.link.clone_from(&marks.link);
            m.style.clone_from(&marks.style);
        }))
    }
}

fn callout(ed: &mut Editor, a: &Args) -> EditResult<Value> {
    let (style, title) = match a.str("kind") {
        "definition" => ("definition", "Définition"),
        "formula" => ("formula", "Formule à retenir"),
        "warning" => ("warning", "Attention"),
        "exercise" => ("exercise", "Exercice"),
        "solution" => ("solution", "Correction"),
        "quote" => ("quote", ""),
        k => return Err(format!("encadré inconnu : {k}")),
    };
    // Sur un paragraphe qui a du texte : on l'encadre ; sinon on insère l'encadré du gabarit.
    let focus = ed.selection().focus.clone();
    let has_text = !ed.selection().is_caret()
        || ed
            .doc
            .block(&focus.block)
            .and_then(Block::content)
            .is_some_and(|c| !c.is_empty());
    if has_text {
        return ok(ed.apply_style(style));
    }
    let block = if title.is_empty() {
        Block::paragraph(style, Vec::new())
    } else {
        crate::template::callout(style, &a.opt_str("title").unwrap_or(title.into()), "")
    };
    let id_len = crate::position::block_len(&block);
    ed.insert_blocks(vec![block])?;
    // Le curseur va dans le corps de l'encadré, après l'étiquette.
    let p = ed.selection().focus.clone();
    let leaves = ed.doc.leaves_of(&p.block);
    let i = leaves.iter().position(|b| b.id == p.block).unwrap_or(0);
    if let Some(b) = leaves[..=i]
        .iter()
        .rev()
        .find(|b| b.style.as_deref() == Some(style))
    {
        let to = Pos::new(&b.id, id_len);
        ed.set_selection(Selection::caret(to));
    }
    done()
}

fn section_title(ed: &mut Editor, a: &Args) -> EditResult<Value> {
    let number = ed
        .doc
        .leaves()
        .iter()
        .filter_map(|b| b.content())
        .filter(|c| {
            matches!(c.first(), Some(Inline::Text { marks, .. }) if marks.style.as_deref() == Some("sectionNumber"))
        })
        .count()
        + 1;
    let marks = Marks {
        style: Some("sectionNumber".into()),
        ..Default::default()
    };
    let block = Block::paragraph(
        "heading2",
        vec![
            Inline::styled(format!("{number:02}  "), marks),
            Inline::text(a.str("text")),
        ],
    );
    let len = crate::position::block_len(&block);
    ed.insert_blocks(vec![block])?;
    let p = ed.selection().focus.clone();
    let leaves = ed.doc.leaves_of(&p.block);
    let i = leaves.iter().position(|b| b.id == p.block).unwrap_or(0);
    if let Some(b) = leaves[..=i]
        .iter()
        .rev()
        .find(|b| b.style.as_deref() == Some("heading2"))
    {
        let to = Pos::new(&b.id, len);
        ed.set_selection(Selection::caret(to));
    }
    done()
}

fn margins(ed: &mut Editor, a: &Args) -> EditResult<Value> {
    // Préréglages de Word, en points ; « cours » est la marge du gabarit.
    let preset = match a.str("preset") {
        "" => None,
        "course" => Some([61.2; 4]),
        "normal" => Some([70.9; 4]),
        "narrow" => Some([36.0; 4]),
        "moderate" => Some([72.0, 54.0, 72.0, 54.0]),
        "wide" => Some([72.0, 144.0, 72.0, 144.0]),
        k => return Err(format!("marges inconnues : {k}")),
    };
    let m = match preset {
        Some(m) => m,
        None => a.get::<[f64; 4]>("margins")?,
    };
    ok(ed.set_page(a.bool("all"), |p| p.margins = m))
}

macro_rules! commands {
    ($($id:literal, $label:literal, $tab:literal, $group:literal, $class:ident, [$($param:expr),*], [$($word:literal),*], $run:expr;)*) => {
        &[$(Command {
            id: $id,
            label: $label,
            tab: $tab,
            group: $group,
            class: Class::$class,
            params: &[$($param),*],
            word: &[$($word),*],
            run: $run,
        }),*]
    };
}

use Kind::{Bool, Int, List, Num, Obj, Str};
use Run::{App, Raw, Tx};

static COMMANDS: &[Command] = commands! {
    // ----- édition -----
    "edit.undo", "Annuler", "Accueil", "Annulation", Document, [], ["EditUndo"], Raw(|e, _| Ok(e.undo().into()));
    "edit.redo", "Rétablir", "Accueil", "Annulation", Document, [], ["EditRedoOrRepeat", "EditRedo"], Raw(|e, _| Ok(e.redo().into()));
    "text.insert", "Saisir", "", "", Document, [p("text", Str)], [], Raw(|e, a| ok(e.type_text(a.str("text"))));
    "text.delete_backward", "Retour arrière", "", "", Document, [o("word", Bool)], [], Tx(|e, a| {
        if e.math_key(MathKey::Backspace) { return done(); }
        ok(e.delete_backward(if a.bool("word") { Unit::Word } else { Unit::Char }))
    });
    "text.delete_forward", "Supprimer", "", "", Document, [o("word", Bool)], ["EditClear"], Tx(|e, a| {
        if e.math_key(MathKey::Delete) { return done(); }
        ok(e.delete_forward(if a.bool("word") { Unit::Word } else { Unit::Char }))
    });
    "text.delete_word_backward", "Supprimer le mot précédent", "", "", Document, [], ["DeleteBackWord"], Tx(|e, _| ok(e.delete_backward(Unit::Word)));
    "text.delete_word_forward", "Supprimer le mot", "", "", Document, [], ["DeleteWord"], Tx(|e, _| ok(e.delete_forward(Unit::Word)));
    "text.split_paragraph", "Nouveau paragraphe", "", "", Document, [], [], Tx(|e, _| {
        if e.math_key(MathKey::Enter) { return done(); }
        ok(e.split_paragraph())
    });
    "text.line_break", "Saut de ligne manuel", "", "", Document, [], ["Insérer : saut de ligne manuel"], Tx(|e, _| ok(e.insert_inline(vec![Inline::Break])));
    "text.tab", "Tabulation", "", "", Document, [o("back", Bool)], [], Tx(|e, a| {
        let key = if a.bool("back") { MathKey::BackTab } else { MathKey::Tab };
        if e.math_key(key) {
            return done();
        }
        if e.is_in_table() {
            return ok(e.table_tab(a.bool("back")));
        }
        // Une tabulation n'a pas de sens dans une équation.
        if e.in_equation() {
            return done();
        }
        let p = e.selection().focus.clone();
        let item = e.doc.block(&p.block).is_some_and(|b| b.list.is_some());
        if item && p.offset == 0 || a.bool("back") {
            ok(e.indent(if a.bool("back") { -1 } else { 1 }))
        } else {
            ok(e.insert_text("\t"))
        }
    });
    "edit.cut", "Couper", "Accueil", "Presse-papiers", Document, [], ["EditCut"], Tx(|e, _| {
        let f = e.copy();
        e.delete_selection()?;
        serde_json::to_value(f).map_err(|x| x.to_string())
    });
    "edit.copy", "Copier", "Accueil", "Presse-papiers", View, [], ["EditCopy"], Raw(|e, _| serde_json::to_value(e.copy()).map_err(|x| x.to_string()));
    "edit.paste", "Coller", "Accueil", "Presse-papiers", Document, [o("fragment", Obj), o("text", Str)], ["EditPaste"], Tx(|e, a| {
        if a.has("fragment") {
            ok(e.paste(&a.get::<Fragment>("fragment")?))
        } else if a.has("text") {
            ok(e.insert_text(a.str("text")))
        } else {
            Err("rien à coller".into())
        }
    });
    "edit.paste_text", "Conserver le texte uniquement", "Accueil", "Presse-papiers", Document, [p("text", Str)], ["PasteTextOnly"], Tx(|e, a| ok(e.insert_text(a.str("text"))));
    "edit.select_all", "Sélectionner tout", "Accueil", "Édition", View, [], ["EditSelectAll"], Raw(|e, _| { e.select_all(); done() });
    "edit.find", "Rechercher", "Accueil", "Édition", View, [p("query", Str), o("match_case", Bool), o("whole_word", Bool)], [], Raw(|e, a| serde_json::to_value(e.find(a.str("query"), a.bool("match_case"), a.bool("whole_word"))).map_err(|x| x.to_string()));
    "edit.replace_all", "Remplacer tout", "Accueil", "Édition", Document, [p("query", Str), p("replace", Str), o("match_case", Bool), o("whole_word", Bool)], ["EditReplace"], Tx(|e, a| e.replace_all(a.str("query"), a.str("replace"), a.bool("match_case"), a.bool("whole_word")).map(Into::into));

    // ----- curseur -----
    "cursor.set", "Placer le curseur", "", "", View, [p("focus", Obj), o("anchor", Obj)], [], Raw(|e, a| {
        let focus: Pos = a.get("focus")?;
        let anchor = if a.has("anchor") { a.get("anchor")? } else { focus.clone() };
        e.set_selection(Selection { anchor, focus });
        done()
    });
    "cursor.left", "Caractère précédent", "", "", View, [o("extend", Bool)], ["CharLeft"], Raw(|e, a| { let to = e.doc.prev_pos(&e.selection().focus); mv(e, a, to) });
    "cursor.right", "Caractère suivant", "", "", View, [o("extend", Bool)], ["CharRight"], Raw(|e, a| { let to = e.doc.next_pos(&e.selection().focus); mv(e, a, to) });
    "cursor.word_left", "Mot précédent", "", "", View, [o("extend", Bool)], ["WordLeft"], Raw(|e, a| { let to = e.word_pos(&e.selection().focus, false); mv(e, a, to) });
    "cursor.word_right", "Mot suivant", "", "", View, [o("extend", Bool)], ["WordRight"], Raw(|e, a| { let to = e.word_pos(&e.selection().focus, true); mv(e, a, to) });
    "cursor.paragraph_up", "Paragraphe précédent", "", "", View, [o("extend", Bool)], ["ParaUp"], Raw(|e, a| paragraph_edge(e, a, false));
    "cursor.paragraph_down", "Paragraphe suivant", "", "", View, [o("extend", Bool)], ["ParaDown"], Raw(|e, a| paragraph_edge(e, a, true));
    "cursor.document_start", "Début du document", "", "", View, [o("extend", Bool)], ["StartOfDocument"], Raw(|e, a| { let to = e.doc.start(); mv(e, a, Some(to)) });
    "cursor.document_end", "Fin du document", "", "", View, [o("extend", Bool)], ["EndOfDocument"], Raw(|e, a| { let to = e.doc.end(); mv(e, a, Some(to)) });
    // Ces quatre dépendent de la mise en page.
    "cursor.up", "Ligne précédente", "", "", View, [o("extend", Bool)], ["LineUp"], App;
    "cursor.down", "Ligne suivante", "", "", View, [o("extend", Bool)], ["LineDown"], App;
    "cursor.line_start", "Début de ligne", "", "", View, [o("extend", Bool)], ["StartOfLine"], App;
    "cursor.line_end", "Fin de ligne", "", "", View, [o("extend", Bool)], ["EndOfLine"], App;
    "cursor.page_up", "Écran précédent", "", "", View, [o("extend", Bool)], ["PageUp"], App;
    "cursor.page_down", "Écran suivant", "", "", View, [o("extend", Bool)], ["PageDown"], App;

    // ----- police -----
    "format.font", "Police", "Accueil", "Police", Document, [p("name", Str)], ["Font"], Tx(|e, a| {
        let name = a.str("name").to_string();
        if !crate::format::valid_font(&name) { return Err("nom de police invalide".into()); }
        ok(e.format_marks(|m| m.font = Some(name.clone())))
    });
    "format.size", "Taille de police", "Accueil", "Police", Document, [p("size", Num)], [], Tx(|e, a| {
        let size = a.num("size", 11.0);
        if !(1.0..=1638.0).contains(&size) { return Err("taille de 1 à 1638".into()); }
        ok(e.format_marks(|m| m.size = Some(size)))
    });
    "format.grow", "Augmenter la taille de police", "Accueil", "Police", Document, [], ["GrowFont"], Tx(|e, _| resize(e, true));
    "format.shrink", "Diminuer la taille de police", "Accueil", "Police", Document, [], ["ShrinkFont"], Tx(|e, _| resize(e, false));
    "format.bold", "Gras", "Accueil", "Police", Document, [], ["Bold"], Tx(|e, _| toggle(e, |m| m.b == Some(true), |m, v| m.b = Some(v)));
    "format.italic", "Italique", "Accueil", "Police", Document, [], ["Italic"], Tx(|e, _| toggle(e, |m| m.i == Some(true), |m, v| m.i = Some(v)));
    "format.underline", "Souligné", "Accueil", "Police", Document, [o("style", Str)], ["Underline"], Tx(|e, a| match a.opt_str("style") {
        Some(s) => ok(e.format_marks(|m| m.u = Some(s.clone().into()))),
        None => toggle(e, Marks::is_underlined, |m, v| m.u = Some(v.into())),
    });
    "format.strikethrough", "Barré", "Accueil", "Police", Document, [], ["Barré"], Tx(|e, _| toggle(e, |m| m.s == Some(true), |m, v| m.s = Some(v)));
    "format.subscript", "Indice", "Accueil", "Police", Document, [], ["Subscript"], Tx(|e, _| toggle(e, |m| m.va.as_deref() == Some("sub"), |m, v| m.va = Some(if v { "sub" } else { "base" }.into())));
    "format.superscript", "Exposant", "Accueil", "Police", Document, [], ["Superscript"], Tx(|e, _| toggle(e, |m| m.va.as_deref() == Some("sup"), |m, v| m.va = Some(if v { "sup" } else { "base" }.into())));
    "format.small_caps", "Petites majuscules", "Accueil", "Police", Document, [], [], Tx(|e, _| toggle(e, |m| m.small_caps == Some(true), |m, v| m.small_caps = Some(v)));
    "format.caps", "Majuscules", "Accueil", "Police", Document, [], [], Tx(|e, _| toggle(e, |m| m.caps == Some(true), |m, v| m.caps = Some(v)));
    "format.hidden", "Masqué", "Accueil", "Police", Document, [], [], Tx(|e, _| toggle(e, |m| m.hidden == Some(true), |m, v| m.hidden = Some(v)));
    "format.letter_spacing", "Espacement des caractères", "Accueil", "Police", Document, [p("points", Num)], [], Tx(|e, a| {
        let v = a.num("points", 0.0).clamp(-20.0, 100.0);
        ok(e.format_marks(|m| m.spacing = Some(v)))
    });
    "format.color", "Couleur de police", "Accueil", "Police", Document, [o("color", Str)], [], Tx(|e, a| { let c = a.color("color")?; ok(e.format_marks(|m| m.color.clone_from(&c))) });
    "format.highlight", "Couleur de surbrillance du texte", "Accueil", "Police", Document, [o("color", Str)], ["Highlight"], Tx(|e, a| { let c = a.color("color")?; ok(e.format_marks(|m| m.hl.clone_from(&c))) });
    "format.case", "Modifier la casse", "Accueil", "Police", Document, [p("mode", Str)], ["ChangeCase"], Tx(|e, a| ok(e.change_case(match a.str("mode") {
        "upper" => CaseMode::Upper,
        "lower" => CaseMode::Lower,
        "title" => CaseMode::Title,
        "sentence" => CaseMode::Sentence,
        "toggle" => CaseMode::Toggle,
        m => return Err(format!("casse inconnue : {m}")),
    })));
    "format.clear", "Effacer toute la mise en forme", "Accueil", "Police", Document, [], ["ResetChar"], Tx(|e, _| ok(e.clear_formatting()));
    "format.set", "Police", "Accueil", "Police", Document, [p("marks", Obj)], ["FormatFont"], Tx(|e, a| {
        let marks: Marks = a.get("marks")?;
        ok(e.format_marks(|m| m.overlay(&marks)))
    });
    "format.unlink", "Supprimer le lien", "", "", Document, [], [], Tx(|e, _| ok(e.format_marks(|m| {
        m.link = None;
        if m.style.as_deref() == Some("hyperlink") {
            m.style = None;
        }
    })));
    "format.copy", "Reproduire la mise en forme (copier)", "Accueil", "Presse-papiers", View, [], ["CopyFormat"], Raw(|e, _| serde_json::to_value(e.selection_marks().first().cloned().unwrap_or_default()).map_err(|x| x.to_string()));
    "format.paste", "Reproduire la mise en forme (appliquer)", "Accueil", "Presse-papiers", Document, [p("marks", Obj)], ["PasteFormat"], Tx(|e, a| {
        let marks: Marks = a.get("marks")?;
        ok(e.format_marks(|m| { let link = m.link.take(); *m = marks.clone(); m.link = link; }))
    });

    // ----- paragraphe -----
    "para.align", "Aligner le texte", "Accueil", "Paragraphe", Document, [p("align", Str)], [], Tx(set_align);
    "para.align_left", "Aligner à gauche", "Accueil", "Paragraphe", Document, [], ["LeftPara"], Tx(|e, _| ok(e.for_paragraphs(|b| b.par.align = Some("left".into()))));
    "para.align_center", "Centrer", "Accueil", "Paragraphe", Document, [], ["CenterPara"], Tx(|e, _| ok(e.for_paragraphs(|b| b.par.align = Some("center".into()))));
    "para.align_right", "Aligner à droite", "Accueil", "Paragraphe", Document, [], ["RightPara"], Tx(|e, _| ok(e.for_paragraphs(|b| b.par.align = Some("right".into()))));
    "para.align_justify", "Justifier", "Accueil", "Paragraphe", Document, [], ["JustifyPara"], Tx(|e, _| ok(e.for_paragraphs(|b| b.par.align = Some("justify".into()))));
    "para.bullets", "Puces", "Accueil", "Paragraphe", Document, [], [], Tx(|e, _| ok(e.toggle_list("bullet")));
    "para.numbering", "Numérotation", "Accueil", "Paragraphe", Document, [], [], Tx(|e, _| ok(e.toggle_list("number")));
    "para.lettering", "Liste a-b-c", "Accueil", "Paragraphe", Document, [], [], Tx(|e, _| ok(e.toggle_list("letter")));
    "para.indent", "Augmenter le retrait", "Accueil", "Paragraphe", Document, [], ["Indent"], Tx(|e, _| ok(e.indent(1)));
    "para.outdent", "Diminuer le retrait", "Accueil", "Paragraphe", Document, [], ["UnIndent"], Tx(|e, _| ok(e.indent(-1)));
    "para.restart_numbering", "Recommencer à 1", "Accueil", "Paragraphe", Document, [o("start", Int)], [], Tx(|e, a| {
        let start = a.int("start", 1) as u32;
        ok(e.for_paragraphs(|b| if let Some(l) = &mut b.list { l.restart = Some(start) }))
    });
    "para.sort", "Trier", "Accueil", "Paragraphe", Document, [o("descending", Bool)], [], Tx(|e, a| ok(e.sort_paragraphs(a.bool("descending"))));
    "para.line_spacing", "Interligne", "Accueil", "Paragraphe", Document, [p("multiple", Num)], [], Tx(|e, a| {
        let v = a.num("multiple", 1.0).clamp(0.5, 10.0);
        ok(e.for_paragraphs(|b| b.par.line = Some(LineSpacing::Multiple(v))))
    });
    "para.line_single", "Interligne simple", "", "", Document, [], ["Espace entre paragraphes|Ctrl+1"], Tx(|e, _| ok(e.for_paragraphs(|b| b.par.line = Some(LineSpacing::Multiple(1.0)))));
    "para.line_one_half", "Interligne 1,5", "", "", Document, [], ["SpacePara15"], Tx(|e, _| ok(e.for_paragraphs(|b| b.par.line = Some(LineSpacing::Multiple(1.5)))));
    "para.line_double", "Interligne double", "", "", Document, [], ["SpacePara2"], Tx(|e, _| ok(e.for_paragraphs(|b| b.par.line = Some(LineSpacing::Multiple(2.0)))));
    "para.spacing", "Espacement", "Mise en page", "Paragraphe", Document, [o("before", Num), o("after", Num)], [], Tx(|e, a| ok(e.for_paragraphs(|b| {
        if a.has("before") { b.par.space_before = Some(a.num("before", 0.0).clamp(0.0, 1584.0)); }
        if a.has("after") { b.par.space_after = Some(a.num("after", 0.0).clamp(0.0, 1584.0)); }
    })));
    "para.indents", "Retrait", "Mise en page", "Paragraphe", Document, [o("left", Num), o("right", Num), o("first", Num)], [], Tx(|e, a| ok(e.for_paragraphs(|b| {
        if a.has("left") { b.par.indent_left = Some(a.num("left", 0.0).clamp(-500.0, 500.0)); }
        if a.has("right") { b.par.indent_right = Some(a.num("right", 0.0).clamp(-500.0, 500.0)); }
        if a.has("first") { b.par.indent_first = Some(a.num("first", 0.0).clamp(-500.0, 500.0)); }
    })));
    "para.shading", "Trame de fond", "Accueil", "Paragraphe", Document, [o("color", Str)], [], Tx(|e, a| { let c = a.color("color")?; ok(e.for_paragraphs(|b| b.par.shading.clone_from(&c))) });
    "para.borders", "Bordures", "Accueil", "Paragraphe", Document, [o("borders", Obj)], [], Tx(|e, a| {
        let borders: Option<Borders> = a.get("borders")?;
        ok(e.for_paragraphs(|b| b.par.border.clone_from(&borders)))
    });
    "para.set", "Paragraphe", "Accueil", "Paragraphe", Document, [p("par", Obj)], [], Tx(|e, a| {
        let par: crate::model::ParProps = a.get("par")?;
        ok(e.for_paragraphs(|b| b.par.overlay(&par)))
    });

    // ----- styles -----
    "style.apply", "Styles", "Accueil", "Styles", Document, [p("style", Str)], [], Tx(|e, a| ok(e.apply_style(a.str("style"))));
    "style.normal", "Style Normal", "", "", Document, [], ["NormalStyle"], Tx(|e, _| ok(e.apply_style("bodyText")));
    "style.heading1", "Titre 1 - Thème", "", "", Document, [], ["ApplyHeading1"], Tx(|e, _| ok(e.apply_style("heading1")));
    "style.heading2", "Titre 2 - Chapitre", "", "", Document, [], ["Style|Ctrl+Alt+2"], Tx(|e, _| ok(e.apply_style("heading2")));
    "style.heading3", "Titre 3 - Section", "", "", Document, [], ["ApplyHeading3"], Tx(|e, _| ok(e.apply_style("heading3")));
    "style.define", "Créer un style", "Accueil", "Styles", Document, [p("id", Str), p("style", Obj)], [], Tx(|e, a| { let s: Style = a.get("style")?; ok(e.define_style(a.str("id"), s)) });

    // ----- insertion -----
    "insert.blank_page", "Page vierge", "Insertion", "Pages", Document, [], [], Tx(|e, _| {
        e.insert_page_break()?;
        ok(e.insert_page_break())
    });
    "insert.page_break", "Saut de page", "Insertion", "Pages", Document, [], ["InsertPageBreak"], Tx(|e, _| ok(e.insert_page_break()));
    "insert.table", "Tableau", "Insertion", "Tableaux", Document, [p("rows", Int), p("cols", Int)], [], Tx(|e, a| ok(e.insert_table(a.int("rows", 2), a.int("cols", 2))));
    "insert.image", "Images", "Insertion", "Illustrations", Document, [p("data", Str), p("ext", Str), p("width", Num), p("height", Num), o("alt", Str)], [], Tx(insert_image);
    "image.set", "Format de l’image", "Format de l’image", "", Document, [p("block", Str), o("offset", Int), p("props", Obj)], [], Tx(|e, a| {
        let props: Map<String, Value> = a.get("props")?;
        let r = e.image_set(a.str("block"), a.offset(), &props)?;
        Ok(json!({"block": r.block, "offset": r.offset}))
    });
    "image.replace", "Remplacer l’image", "Format de l’image", "Ajuster", Document, [p("block", Str), o("offset", Int), p("data", Str), p("ext", Str), o("width", Num), o("height", Num)], [], Tx(|e, a| {
        let data = crate::base64::decode(a.str("data")).ok_or("image illisible")?;
        let ext = image_ext(a.str("ext"))?;
        let ratio = (a.has("width") && a.has("height")).then(|| a.num("height", 0.0) / a.num("width", 1.0));
        let src = e.doc.add_media(data, &ext);
        ok(e.image_replace(a.str("block"), a.offset(), src, ratio))
    });
    "image.move", "Déplacer l’image", "Format de l’image", "", Document, [p("block", Str), o("offset", Int), p("to", Obj)], [], Tx(|e, a| {
        let to: Pos = a.get("to")?;
        ok(e.image_move(a.str("block"), a.offset(), &to))
    });
    "image.delete", "Supprimer l’image", "Format de l’image", "", Document, [p("block", Str), o("offset", Int)], [], Tx(|e, a| ok(e.image_delete(a.str("block"), a.offset())));
    "insert.link", "Lien", "Insertion", "Liens", Document, [p("url", Str), o("text", Str)], [], Tx(insert_link);
    "insert.comment", "Commentaire", "Insertion", "Commentaires", Document, [p("text", Str), o("author", Str)], [], Tx(|e, a| e.add_comment(a.str("text"), if a.has("author") { a.str("author") } else { "moi" }).map(Into::into));
    "insert.header", "En-tête", "Insertion", "En-tête et pied de page", Document, [p("text", Str)], [], Tx(|e, a| ok(e.set_margin_text(true, vec![Inline::text(a.str("text"))])));
    "insert.footer", "Pied de page", "Insertion", "En-tête et pied de page", Document, [p("text", Str)], [], Tx(|e, a| ok(e.set_margin_text(false, vec![Inline::text(a.str("text"))])));
    "insert.page_number", "Numéro de page", "Insertion", "En-tête et pied de page", Document, [o("total", Bool), o("header", Bool)], [], Tx(|e, a| {
        let mut content = vec![Inline::text("\tPage "), Inline::Field("page".into())];
        if a.bool("total") {
            content.extend([Inline::text(" / "), Inline::Field("pages".into())]);
        }
        ok(e.set_margin_text(a.bool("header"), content))
    });
    "header.edit", "Modifier l’en-tête", "Insertion", "En-tête et pied de page", Document, [], [], Tx(|e, _| ok(e.edit_margin(true)));
    "footer.edit", "Modifier le pied de page", "Insertion", "En-tête et pied de page", Document, [], [], Tx(|e, _| ok(e.edit_margin(false)));
    "margin.close", "Fermer l’en-tête et le pied de page", "Insertion", "En-tête et pied de page", Document, [], [], Tx(|e, _| { e.leave_margin(); ok(Ok(())) });
    "insert.field", "QuickPart", "Insertion", "Texte", Document, [p("field", Str)], [], Tx(|e, a| match a.str("field") {
        f @ ("page" | "pages" | "date") => ok(e.insert_inline(vec![Inline::Field(f.into())])),
        f => Err(format!("champ inconnu : {f}")),
    });
    "insert.date", "Date et heure", "Insertion", "Texte", Document, [o("text", Str)], [], Tx(|e, a| {
        if a.has("text") {
            ok(e.insert_text(a.str("text")))
        } else {
            let d = crate::format::now_iso();
            ok(e.insert_text(&format!("{}/{}/{}", &d[8..10], &d[5..7], &d[..4])))
        }
    });
    "insert.symbol", "Symbole", "Insertion", "Symboles", Document, [p("char", Str)], [], Tx(|e, a| ok(e.insert_text(a.str("char"))));
    "insert.horizontal_line", "Ligne horizontale", "Accueil", "Paragraphe", Document, [], [], Tx(|e, _| {
        let mut b = Block::paragraph("bodyText", Vec::new());
        b.par.border = Some(Borders {
            bottom: Some(crate::model::Border { style: "single".into(), width: 0.75, color: "@ink".into(), space: Some(1.0) }),
            ..Default::default()
        });
        ok(e.insert_blocks(vec![b, Block::paragraph("bodyText", Vec::new())]))
    });
    "insert.code", "Code", "Insertion", "Texte", Document, [o("language", Str), o("text", Str)], [], Tx(|e, a| ok(e.insert_blocks(vec![Block::new(BlockKind::Code { language: a.str("language").into(), text: a.str("text").into() })])));
    "insert.callout", "Encadré", "Insertion", "Cours", Document, [p("kind", Str), o("title", Str)], [], Tx(callout);
    "insert.section_title", "Section numérotée", "Insertion", "Cours", Document, [o("text", Str)], [], Tx(section_title);
    "insert.lesson_header", "En-tête de leçon", "Insertion", "Cours", Document, [p("subject", Str), p("date", Str)], [], Tx(|e, a| {
        // Le curseur se retrouve sous l’en-tête, pas dedans.
        let header = crate::template::lesson_header(a.str("subject"), a.str("date"));
        ok(e.insert_blocks(vec![header, Block::paragraph("bodyText", Vec::new())]))
    });

    // ----- tableau -----
    "table.row_above", "Insérer au-dessus", "Disposition du tableau", "Lignes et colonnes", Document, [], [], Tx(|e, _| ok(e.table_insert_row(TableSide::Before)));
    "table.row_below", "Insérer en dessous", "Disposition du tableau", "Lignes et colonnes", Document, [], [], Tx(|e, _| ok(e.table_insert_row(TableSide::After)));
    "table.column_left", "Insérer à gauche", "Disposition du tableau", "Lignes et colonnes", Document, [], [], Tx(|e, _| ok(e.table_insert_column(TableSide::Before)));
    "table.column_right", "Insérer à droite", "Disposition du tableau", "Lignes et colonnes", Document, [], [], Tx(|e, _| ok(e.table_insert_column(TableSide::After)));
    "table.delete_row", "Supprimer les lignes", "Disposition du tableau", "Lignes et colonnes", Document, [], [], Tx(|e, _| ok(e.table_delete_row()));
    "table.delete_column", "Supprimer les colonnes", "Disposition du tableau", "Lignes et colonnes", Document, [], [], Tx(|e, _| ok(e.table_delete_column()));
    "table.delete", "Supprimer le tableau", "Disposition du tableau", "Lignes et colonnes", Document, [], [], Tx(|e, _| ok(e.table_delete()));
    "table.merge_right", "Fusionner les cellules", "Disposition du tableau", "Fusionner", Document, [], [], Tx(|e, _| ok(e.table_merge_right()));
    "table.header_row", "Ligne d’en-tête", "Création de tableau", "Options de style de tableau", Document, [], [], Tx(|e, _| ok(e.table_toggle_header()));
    "table.cell_fill", "Trame de fond", "Création de tableau", "Styles de tableau", Document, [o("color", Str)], [], Tx(|e, a| { let c = a.color("color")?; ok(e.table_cell(|cell| cell.fill.clone_from(&c))) });
    "table.cell_borders", "Bordures", "Création de tableau", "Bordures", Document, [o("borders", Obj)], [], Tx(|e, a| { let b: Option<Borders> = a.get("borders")?; ok(e.table_cell(|cell| cell.borders.clone_from(&b))) });

    // ----- mise en page et conception -----
    "page.margins", "Marges", "Mise en page", "Mise en page", Document, [o("preset", Str), o("margins", List), o("all", Bool)], [], Tx(margins);
    "page.orientation", "Orientation", "Mise en page", "Mise en page", Document, [p("orientation", Str), o("all", Bool)], [], Tx(|e, a| {
        let v = match a.str("orientation") {
            "portrait" => None,
            "landscape" => Some("landscape".to_string()),
            _ => return Err("portrait ou landscape".into()),
        };
        ok(e.set_page(a.bool("all"), |p: &mut PageSetup| p.orientation.clone_from(&v)))
    });
    "page.size", "Taille", "Mise en page", "Mise en page", Document, [p("size", Str), o("all", Bool)], [], Tx(|e, a| {
        let size = a.str("size").to_string();
        if !["A4", "A5", "letter"].contains(&size.as_str()) { return Err("A4, A5 ou letter".into()); }
        ok(e.set_page(a.bool("all"), |p| p.size = size.clone().into()))
    });
    "page.columns", "Colonnes", "Mise en page", "Mise en page", Document, [p("count", Int), o("gap", Num), o("all", Bool)], [], Tx(|e, a| {
        let count = a.int("count", 1).clamp(1, 4) as u8;
        let columns = (count > 1).then(|| Columns { count, gap: a.num("gap", 36.0).clamp(0.0, 200.0) });
        ok(e.set_page(a.bool("all"), |p| p.columns.clone_from(&columns)))
    });
    "page.section_break", "Sauts de section (page suivante)", "Mise en page", "Mise en page", Document, [], [], Tx(|e, _| ok(e.insert_section_break()));
    "design.page_color", "Couleur de page", "Conception", "Arrière-plan de page", Document, [o("color", Str)], [], Tx(|e, a| {
        let c = a.color("color")?.unwrap_or_else(|| crate::charter::PAPER.into());
        e.doc.styles.theme.colors.insert("page".into(), c);
        done()
    });
    "doc.title", "Titre du document", "Fichier", "Informations", Document, [p("title", Str)], [], Tx(|e, a| { e.doc.manifest.title = a.str("title").chars().take(200).collect(); done() });

    // ----- références et révision -----
    "refs.toc", "Table des matières", "Références", "Table des matières", Document, [o("levels", Int)], [], Tx(|e, a| ok(e.insert_blocks(vec![Block::new(BlockKind::Toc { levels: a.int("levels", 3).clamp(1, 9) as u8 })])));
    "refs.footnote", "Insérer une note de bas de page", "Références", "Notes de bas de page", Document, [p("text", Str)], [], Tx(|e, a| ok(e.insert_footnote(a.str("text"), false)));
    "refs.endnote", "Insérer une note de fin", "Références", "Notes de bas de page", Document, [p("text", Str)], [], Tx(|e, a| ok(e.insert_footnote(a.str("text"), true)));
    "refs.caption", "Insérer une légende", "Références", "Légendes", Document, [p("text", Str)], [], Tx(|e, a| ok(e.insert_blocks(vec![Block::paragraph("caption", vec![Inline::text(a.str("text"))])])));
    "review.delete_comment", "Supprimer le commentaire", "Révision", "Commentaires", Document, [p("id", Str)], [], Tx(|e, a| ok(e.delete_comment(a.str("id"))));

    "format.language", "Langue de vérification", "Révision", "Langue", Document, [p("lang", Str)], [], Tx(|e, a| {
        // Vide : langue automatique. « zxx » : ne pas vérifier.
        let lang = a.str("lang").to_string();
        if lang.len() > 16 || !lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(format!("langue invalide : {lang}"));
        }
        ok(e.format_marks(|m| m.lang = (!lang.is_empty()).then(|| lang.clone())))
    });
    "review.spelling", "Grammaire et orthographe", "Révision", "Vérification", View, [], ["Vérification", "ToolsProofing"], App;
    "review.next_error", "Faute d’orthographe suivante", "", "", View, [], ["Faute d'orthographe suivante", "NextMisspelling"], App;
    "review.autocorrect", "Correction automatique", "Révision", "Vérification", Person, [], [], App;

    // ----- équations -----
    "equation.toggle", "Équation", "Insertion", "Symboles", Document, [], ["EquationToggle"], Tx(|e, _| ok(e.insert_equation(None)));
    "equation.insert", "Insérer une équation", "Équation", "Outils", Document, [o("display", Bool), o("linear", Str)], [], Tx(|e, a| {
        e.insert_equation(a.has("display").then(|| a.bool("display")))?;
        if a.has("linear") {
            let m = e.assist.parse(a.str("linear"));
            e.fill_equation(m)?;
        }
        done()
    });
    "equation.structure", "Structures", "Équation", "Structures", Document, [p("kind", Str), o("chr", Str), o("begChr", Str), o("endChr", Str), o("sepChr", Str), o("type", Str), o("pos", Str), o("limLoc", Str), o("degHide", Bool), o("subHide", Bool), o("supHide", Bool), o("rows", Int), o("cols", Int), o("name", Str)], [], Tx(|e, a| ok(e.insert_structure(structure(a)?)));
    "equation.symbol", "Symboles", "Équation", "Symboles", Document, [p("char", Str)], [], Tx(|e, a| {
        if !e.in_equation() { e.insert_equation(None)?; }
        ok(e.insert_text(a.str("char")))
    });
    "equation.normal_text", "Texte normal", "Équation", "Conversions", Document, [], [], Tx(|e, _| ok(e.math_normal_text()));
    "equation.professional", "Professionnel", "Équation", "Conversions", Document, [], [], Tx(|e, _| ok(e.convert_equation(true)));
    "equation.linear", "Linéaire", "Équation", "Conversions", Document, [], [], Tx(|e, _| ok(e.convert_equation(false)));
    "equation.display", "Changer en mode hors texte ou en ligne", "Équation", "Outils", Document, [], [], Tx(|e, _| ok(e.toggle_equation_display()));
    "equation.row_add", "Insérer une ligne", "Équation", "Structures", Document, [], [], Tx(|e, _| ok(e.matrix_edit(false, false)));
    "equation.row_delete", "Supprimer la ligne", "Équation", "Structures", Document, [], [], Tx(|e, _| ok(e.matrix_edit(false, true)));
    "equation.column_add", "Insérer une colonne", "Équation", "Structures", Document, [], [], Tx(|e, _| ok(e.matrix_edit(true, false)));
    "equation.column_delete", "Supprimer la colonne", "Équation", "Structures", Document, [], [], Tx(|e, _| ok(e.matrix_edit(true, true)));

    // ----- application -----
    "file.new", "Nouveau", "Fichier", "", View, [o("template", Str)], ["FileNewDefault"], App;
    "file.open", "Ouvrir", "Fichier", "", Person, [o("path", Str)], ["FileOpen"], App;
    "file.save", "Enregistrer", "Fichier", "", View, [], ["FileSave"], App;
    "file.save_as", "Enregistrer sous", "Fichier", "", Person, [o("path", Str)], ["FileSaveAs"], App;
    "file.close", "Fermer", "Fichier", "", View, [], ["DocClose"], App;
    "file.export_pdf", "Exporter en PDF", "Fichier", "", Person, [o("path", Str)], [], App;
    "view.zoom_in", "Zoom avant", "", "", View, [], ["ViewZoomIn"], App;
    "view.zoom_out", "Zoom arrière", "", "", View, [], ["ViewZoomOut"], App;
    "view.zoom", "Zoom", "", "", View, [o("percent", Int), o("fit", Str)], [], App;
    "view.zoom_100", "Zoom 100 %", "", "", View, [], ["Zoom100"], App;
    "view.ribbon", "Afficher/Masquer le ruban", "", "", View, [], ["ToggleRibbon"], App;
    "view.tab", "Onglet", "", "", View, [p("tab", Str)], [], App;
    "view.marks", "Afficher tout", "Accueil", "Paragraphe", View, [], ["ShowAll"], App;
    "view.outline", "Volet de navigation", "", "", View, [], [], App;
    "view.find", "Rechercher", "Accueil", "Édition", View, [o("replace", Bool)], [], App;
    "view.palette", "Palette de commandes", "", "", View, [], [], App;
    "view.go_to", "Atteindre", "", "", View, [o("page", Int)], ["EditGoTo"], App;
    "view.statistics", "Statistiques", "Révision", "Vérification", View, [], [], App;
    "view.overtype", "Insertion ou refrappe", "", "", View, [o("on", Bool)], [], App;
    "view.focus", "Concentration", "", "", View, [o("on", Bool)], [], App;
    "view.status_bar", "Barre d’état", "", "", View, [p("item", Str), o("show", Bool)], [], App;
};

/// Raccourcis du Word de la personne, lus dans `docs/reference-word/raccourcis.json`.
fn word_shortcuts() -> &'static [(String, String, String)] {
    static TABLE: OnceLock<Vec<(String, String, String)>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let text = include_str!("../../../docs/reference-word/raccourcis.json");
        let v: Value =
            serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
        let get = |x: &Value, k: &str| x[k].as_str().unwrap_or_default().to_string();
        v["commandes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["combinaison"].is_string())
            .map(|c| {
                (
                    get(c, "nomInterne"),
                    get(c, "commande"),
                    get(c, "combinaison"),
                )
            })
            .collect()
    })
}

impl Command {
    /// Combinaisons en notation Word française (`Ctrl+Maj+G`), intapables exclues.
    pub fn shortcuts(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        for name in self.word {
            let (name, only) = match name.split_once('|') {
                Some((n, combo)) => (n, Some(combo)),
                None => (*name, None),
            };
            for (internal, label, combo) in word_shortcuts() {
                if (internal == name || label == name)
                    && only.is_none_or(|o| o == combo)
                    && !combo.contains("absente")
                    && !out.contains(&combo.as_str())
                {
                    out.push(combo.as_str());
                }
            }
        }
        out
    }

    /// Schéma JSON des paramètres (catalogue du MCP).
    pub fn schema(&self) -> Value {
        let mut properties = Map::new();
        for p in self.params {
            let t = match p.kind {
                Str => "string",
                Num => "number",
                Int => "integer",
                Bool => "boolean",
                Obj => "object",
                List => "array",
            };
            properties.insert(p.name.into(), json!({"type": t}));
        }
        let required: Vec<&str> = self
            .params
            .iter()
            .filter(|p| p.required)
            .map(|p| p.name)
            .collect();
        json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
    }

    fn check(&self, params: &Value) -> Result<Map<String, Value>, CommandError> {
        let map = match params {
            Value::Null => Map::new(),
            Value::Object(m) => m.clone(),
            _ => return Err(CommandError::Params("un objet est attendu".into())),
        };
        for (k, v) in &map {
            let Some(p) = self.params.iter().find(|p| p.name == k) else {
                return Err(CommandError::Params(format!(
                    "« {k} » inconnu pour {}",
                    self.id
                )));
            };
            let fits = match p.kind {
                Str => v.is_string(),
                Num => v.is_number(),
                Int => v.is_u64(),
                Bool => v.is_boolean(),
                Obj => v.is_object(),
                List => v.is_array(),
            };
            if !(fits || v.is_null() && !p.required) {
                return Err(CommandError::Params(format!("type de « {k} »")));
            }
        }
        if let Some(p) = self
            .params
            .iter()
            .find(|p| p.required && !map.contains_key(p.name))
        {
            return Err(CommandError::Params(format!("« {} » manque", p.name)));
        }
        let map: Map<String, Value> = map.into_iter().filter(|(_, v)| !v.is_null()).collect();
        // Ce qui entre par une commande subit le même contrôle qu'un fichier : sinon le document
        // enregistré serait refusé à la réouverture.
        let value = Value::Object(map);
        crate::format::check(&value, "", 0).map_err(|e| CommandError::Params(e.to_string()))?;
        let Value::Object(map) = value else {
            unreachable!()
        };
        Ok(map)
    }

    /// Exécutée par le cœur, sans interface ?
    pub fn is_core(&self) -> bool {
        !matches!(self.run, App)
    }
}

/// Le registre. Sans état : une valeur unique et partagée.
#[derive(Clone, Copy, Default)]
pub struct Registry;

impl Registry {
    pub fn all(&self) -> &'static [Command] {
        COMMANDS
    }
    pub fn get(&self, id: &str) -> Option<&'static Command> {
        COMMANDS.iter().find(|c| c.id == id)
    }

    /// Appel depuis l'application (clavier, ruban, palette).
    pub fn run(
        &self,
        editor: &mut Editor,
        id: &str,
        params: &Value,
    ) -> Result<Effect, CommandError> {
        let command = self
            .get(id)
            .ok_or_else(|| CommandError::Unknown(id.into()))?;
        let map = command.check(params)?;
        let args = Args(&map);
        let result = match command.run {
            App => return Ok(Effect::App),
            Raw(f) => f(editor, &args),
            Tx(f) => editor.transact(|e| f(e, &args)),
        };
        result.map(Effect::Done).map_err(CommandError::Failed)
    }

    /// Appel depuis le MCP : les classes `view` et `person` sont refusées.
    pub fn run_remote(
        &self,
        editor: &mut Editor,
        id: &str,
        params: &Value,
    ) -> Result<Effect, CommandError> {
        let command = self
            .get(id)
            .ok_or_else(|| CommandError::Unknown(id.into()))?;
        if matches!(command.class, Class::View | Class::Person) {
            return Err(CommandError::Forbidden(command.id));
        }
        self.run(editor, id, params)
    }
}
