//! Touches qui n'écrivent rien, dans une équation.
//!
//! Les commandes du registre (`text.delete_backward`, `text.split_paragraph`, `text.tab`) passent
//! par `Editor::math_key`, qui appelle [`apply`] par le contrat `MathAssist`.

use cahier_core::position::equation;
use cahier_core::{Editor, MathPos, Pos, Selection, Seq};

use crate::input::first_empty;
use crate::structure;
use crate::token::{Tok, flatten, unflatten};

pub use cahier_core::MathKey as Key;

fn root_of(editor: &Editor, p: &Pos) -> Option<Seq> {
    equation(editor.doc.block(&p.block)?, p.offset).cloned()
}

/// L’effet d’une touche sur l’arbre : nouveau curseur, ou `None` s’il n’y a rien de particulier.
pub(crate) fn apply(root: &mut Seq, m: &MathPos, key: Key) -> Option<MathPos> {
    match key {
        Key::Backspace => structure::deconstruct(root, m, false),
        Key::Delete => structure::deconstruct(root, m, true),
        Key::Enter => structure::enter(root, m),
        Key::Tab | Key::BackTab => structure::tab(root, m, key == Key::BackTab),
        Key::Home | Key::End => m.seq(root).map(|s| MathPos {
            path: m.path.clone(),
            offset: if key == Key::Home { 0 } else { s.len() },
        }),
    }
}

/// Traite une touche. `false` : rien de particulier, l’application fait comme ailleurs.
pub fn press(editor: &mut Editor, key: Key) -> bool {
    editor.transact(|e| Ok(e.math_key(key))).unwrap_or(false)
}

/// Insère une structure toute faite (voir [`crate::gallery`]) et place le curseur dans sa
/// première case vide. Ouvre une équation s'il n'y en a pas. La sélection va dans la première
/// case.
pub fn insert(editor: &mut Editor, structure: &Seq) -> Result<(), String> {
    editor.transact(|e| {
        if !e.in_equation() {
            e.insert_equation(None)?;
        }
        let mut new = flatten(structure);
        let selected = if e.selection().is_caret() {
            None
        } else {
            let fragment = e.copy();
            e.delete_selection()?;
            Some(crate::parse::parse_linear(&fragment.plain()))
        };
        let slot = new.iter().enumerate().find_map(|(i, t)| match t {
            Tok::N(n) => first_empty(n, i),
            _ => None,
        });
        if let (Some(sel), Some(path)) = (&selected, &slot) {
            let mut target = MathPos {
                path: path.clone(),
                offset: 0,
            };
            let mut seq = unflatten(new);
            if let Some(s) = target.seq_mut(&mut seq) {
                *s = sel.clone();
                target.offset = s.len();
            }
            new = flatten(&seq);
        }
        let p = e.selection().focus.clone();
        let start = p.math.as_ref().ok_or("pas d’équation ici")?.clone();
        e.fill_equation(unflatten(new.clone()))?;
        if let Some(mut path) = slot {
            let mut to = start;
            path[0].at += to.offset;
            to.path.append(&mut path);
            // Avec une sélection dans la première case, passer à la suivante s'il y en a une.
            to.offset = 0;
            let p = e.selection().focus.clone();
            let root = root_of(e, &p).ok_or("pas d’équation ici")?;
            to.offset = to.seq(&root).map_or(0, Seq::len);
            e.set_selection(Selection::caret(Pos::in_math(&p.block, p.offset, to)));
        }
        Ok(())
    })
}

/// Bascule `at.offset..to` entre lettres de maths et texte droit.
pub(crate) fn flip_normal(root: &mut Seq, at: &MathPos, to: usize) -> bool {
    let Some(seq) = at.seq_mut(root) else {
        return false;
    };
    let mut t = flatten(seq);
    let range = at.offset..to.min(t.len());
    if range.is_empty() {
        return false;
    }
    let all = t[range.clone()]
        .iter()
        .all(|k| matches!(k, Tok::C(_, m) if m.contains_key("nor")));
    for k in &mut t[range] {
        if let Tok::C(_, m) = k {
            if all {
                m.remove("nor");
            } else {
                m.insert("nor".into(), true.into());
            }
        }
    }
    *seq = unflatten(t);
    true
}

/// « Texte normal » sur la sélection.
pub fn toggle_normal_text(editor: &mut Editor) -> bool {
    editor.transact(|e| e.math_normal_text()).is_ok()
}
