//! Contrat de la saisie des maths : `cahier-core` tient le document, `cahier-math` sait lire et
//! construire les équations. L'application branche l'implémentation avec `Editor::set_math_assist`.

use crate::math::Seq;
use crate::position::MathPos;

/// Les touches qui n’écrivent rien et agissent sur une structure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathKey {
    Backspace,
    Delete,
    Enter,
    Tab,
    BackTab,
    /// Début et fin de l’argument courant.
    Home,
    End,
}

pub trait MathAssist {
    /// Geste propre aux structures (déconstruire, ligne de plus, case suivante). `None` : rien de
    /// particulier, `core` fait comme dans du texte.
    fn key(&mut self, _root: &mut Seq, _at: &MathPos, _key: MathKey) -> Option<MathPos> {
        None
    }
    /// « Texte normal » sur `from..to` de la séquence de `at`. `false` : rien à basculer.
    fn toggle_normal(&mut self, _root: &mut Seq, _at: &MathPos, _to: usize) -> bool {
        false
    }
    /// Appelé après l'insertion de `typed` dans une équation (déjà appliquée, curseur `at`).
    /// Correction automatique et construction : modifie `root` et rend le nouveau curseur, ou
    /// `None` si rien ne change. La réécriture forme son propre pas d'annulation (Ctrl+Z rend
    /// d'abord le texte tapé, comme Word).
    fn after_insert(&mut self, root: &mut Seq, at: &MathPos, typed: &str) -> Option<MathPos>;
    /// Forme professionnelle de toute l'équation.
    fn build_up(&mut self, root: &mut Seq);
    /// Forme linéaire de toute l'équation.
    fn build_down(&mut self, root: &mut Seq);
    /// Texte linéaire (ou LaTeX) vers arbre.
    fn parse(&mut self, linear: &str) -> Seq;
    fn linear(&self, m: &Seq) -> String;
}

/// Sans moteur de maths : le texte reste tel qu'il est tapé.
#[derive(Default)]
pub struct PlainAssist;

impl MathAssist for PlainAssist {
    fn after_insert(&mut self, _: &mut Seq, _: &MathPos, _: &str) -> Option<MathPos> {
        None
    }
    fn build_up(&mut self, _: &mut Seq) {}
    fn build_down(&mut self, _: &mut Seq) {}
    fn parse(&mut self, linear: &str) -> Seq {
        Seq::text(linear)
    }
    fn linear(&self, m: &Seq) -> String {
        m.plain()
    }
}
