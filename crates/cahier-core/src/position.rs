//! Positions, sélection et parcours du document.
//!
//! Une [`Pos`] désigne un bloc « feuille » (paragraphe, équation, code, objet) par son identifiant,
//! où qu'il soit (corps, case, en-tête, note), et une position entre deux caractères ou objets :
//!
//! - paragraphe : de 0 au nombre de caractères et d'objets en ligne ; une équation en ligne compte 1 ;
//! - code : en caractères ;
//! - image, sommaire, saut, composant, **équation hors texte** : 0 (avant) ou 1 (après) ;
//! - dans une équation : `offset` est celui de l'objet équation (0 pour un bloc `math`) et `math`
//!   dit où l'on est dans l'arbre.

use serde::{Deserialize, Serialize};

use crate::inline::{self, Inline};
use crate::math::Seq;
use crate::model::{Block, BlockKind, Blocks, Document};

/// Descente d'une séquence à une de ses sous-séquences : le nœud à la position `at`, son argument
/// numéro `arg` (ordre de `MathNode::args`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MathStep {
    pub at: usize,
    pub arg: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MathPos {
    #[serde(default)]
    pub path: Vec<MathStep>,
    /// Position dans la séquence atteinte.
    pub offset: usize,
}

impl MathPos {
    pub fn root(offset: usize) -> MathPos {
        MathPos {
            path: Vec::new(),
            offset,
        }
    }
    pub fn seq<'a>(&self, root: &'a Seq) -> Option<&'a Seq> {
        self.path
            .iter()
            .try_fold(root, |s, step| s.node_at(step.at)?.args.get(step.arg))
    }
    pub fn seq_mut<'a>(&self, root: &'a mut Seq) -> Option<&'a mut Seq> {
        self.path.iter().try_fold(root, |s, step| {
            s.node_at_mut(step.at)?.args.get_mut(step.arg)
        })
    }
    /// Ramène la position dans l'arbre tel qu'il est.
    pub fn clamp(&mut self, root: &Seq) {
        while self.seq(root).is_none() {
            let Some(step) = self.path.pop() else { break };
            self.offset = step.at;
        }
        self.offset = self.offset.min(self.seq(root).map_or(0, Seq::len));
    }

    /// Position suivante dans l'ordre de lecture ; `None` à la sortie de l'équation.
    pub fn next(&self, root: &Seq) -> Option<MathPos> {
        let seq = self.seq(root)?;
        let mut p = self.clone();
        if self.offset < seq.len() {
            if let Some(n) = seq.node_at(self.offset)
                && let Some(arg) = (0..n.args.len()).find(|a| n.arg_visible(*a))
            {
                p.path.push(MathStep {
                    at: self.offset,
                    arg,
                });
                p.offset = 0;
                return Some(p);
            }
            p.offset = crate::emoji::next_boundary(&seq.plain(), p.offset);
            return Some(p);
        }
        let step = p.path.pop()?;
        let n = p.seq(root)?.node_at(step.at)?;
        match (step.arg + 1..n.args.len()).find(|a| n.arg_visible(*a)) {
            Some(arg) => {
                p.path.push(MathStep { at: step.at, arg });
                p.offset = 0;
            }
            None => p.offset = step.at + 1,
        }
        Some(p)
    }

    /// Position précédente ; `None` à la sortie de l'équation.
    pub fn prev(&self, root: &Seq) -> Option<MathPos> {
        let mut p = self.clone();
        if self.offset > 0 {
            let at = crate::emoji::prev_boundary(&self.seq(root)?.plain(), self.offset);
            if let Some(n) = self.seq(root)?.node_at(at)
                && let Some(arg) = (0..n.args.len()).rev().find(|a| n.arg_visible(*a))
            {
                p.path.push(MathStep { at, arg });
                p.offset = n.args[arg].len();
                return Some(p);
            }
            p.offset = at;
            return Some(p);
        }
        let step = p.path.pop()?;
        let n = p.seq(root)?.node_at(step.at)?;
        match (0..step.arg).rev().find(|a| n.arg_visible(*a)) {
            Some(arg) => {
                p.offset = n.args[arg].len();
                p.path.push(MathStep { at: step.at, arg });
            }
            None => p.offset = step.at,
        }
        Some(p)
    }

    /// Ordre de lecture.
    fn key(&self) -> Vec<usize> {
        let mut k = Vec::with_capacity(self.path.len() * 3 + 1);
        for s in &self.path {
            // Entre la position `at` (0) et `at + 1` (2) : dedans (1).
            k.extend([s.at * 2 + 1, s.arg]);
        }
        k.push(self.offset * 2);
        k
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pos {
    pub block: String,
    #[serde(default)]
    pub offset: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub math: Option<MathPos>,
}

impl Pos {
    pub fn new(block: &str, offset: usize) -> Pos {
        Pos {
            block: block.into(),
            offset,
            math: None,
        }
    }
    pub fn in_math(block: &str, offset: usize, math: MathPos) -> Pos {
        Pos {
            block: block.into(),
            offset,
            math: Some(math),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    /// Où la sélection a commencé.
    pub anchor: Pos,
    /// Où est le curseur.
    pub focus: Pos,
}

impl Selection {
    pub fn caret(p: Pos) -> Selection {
        Selection {
            anchor: p.clone(),
            focus: p,
        }
    }
    pub fn is_caret(&self) -> bool {
        self.anchor == self.focus
    }
}

/// Zone du document qui contient des blocs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Root {
    Body(usize),
    Header(usize),
    Footer(usize),
    Note(String),
}

/// Adresse d'un bloc : zone, cases traversées (`bloc tableau, ligne, case`), index final.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockPath {
    pub root: Root,
    pub cells: Vec<(usize, usize, usize)>,
    pub index: usize,
}

fn search(blocks: &Blocks, id: &str, cells: &mut Vec<(usize, usize, usize)>) -> Option<usize> {
    for (i, b) in blocks.iter().enumerate() {
        if b.id == id {
            return Some(i);
        }
        if let BlockKind::Table { rows, .. } = &b.kind {
            for (r, row) in rows.iter().enumerate() {
                for (c, cell) in row.cells.iter().enumerate() {
                    cells.push((i, r, c));
                    if let Some(found) = search(&cell.blocks, id, cells) {
                        return Some(found);
                    }
                    cells.pop();
                }
            }
        }
    }
    None
}

fn collect_leaves<'a>(blocks: &'a Blocks, out: &mut Vec<&'a Block>) {
    for b in blocks {
        if let BlockKind::Table { rows, .. } = &b.kind {
            for cell in rows.iter().flat_map(|r| &r.cells) {
                collect_leaves(&cell.blocks, out);
            }
        } else {
            out.push(b);
        }
    }
}

/// Longueur d'un bloc feuille, en positions.
pub fn block_len(b: &Block) -> usize {
    match &b.kind {
        BlockKind::Paragraph { content } => inline::len(content),
        BlockKind::Code { text, .. } => text.chars().count(),
        _ => 1,
    }
}

/// Équation qui commence à `offset` dans un bloc.
pub fn equation(b: &Block, offset: usize) -> Option<&Seq> {
    match &b.kind {
        BlockKind::Math { m, .. } => Some(m),
        BlockKind::Paragraph { content } => match inline::at(content, offset) {
            Some((Inline::Math { m }, _)) => Some(m),
            _ => None,
        },
        _ => None,
    }
}

pub fn equation_mut(b: &mut Block, offset: usize) -> Option<&mut Seq> {
    match &mut b.kind {
        BlockKind::Math { m, .. } => Some(m),
        BlockKind::Paragraph { content } => inline::math_mut(content, offset),
        _ => None,
    }
}

impl Document {
    fn roots(&self) -> Vec<(Root, &Blocks)> {
        let mut out = Vec::new();
        for (i, s) in self.sections.iter().enumerate() {
            out.push((Root::Body(i), &s.blocks));
            if let Some(h) = &s.header {
                out.push((Root::Header(i), &h.blocks));
            }
            if let Some(f) = &s.footer {
                out.push((Root::Footer(i), &f.blocks));
            }
        }
        out
    }

    /// Les blocs de notes ne sont pas encore modifiables (`docs/contrats.md`).
    pub fn path(&self, id: &str) -> Option<BlockPath> {
        for (root, blocks) in self.roots() {
            let mut cells = Vec::new();
            if let Some(index) = search(blocks, id, &mut cells) {
                return Some(BlockPath { root, cells, index });
            }
        }
        None
    }

    /// Liste de blocs qui contient l'adresse.
    pub fn list(&self, p: &BlockPath) -> Option<&Blocks> {
        let mut blocks = match &p.root {
            Root::Body(i) => &self.sections.get(*i)?.blocks,
            Root::Header(i) => &self.sections.get(*i)?.header.as_ref()?.blocks,
            Root::Footer(i) => &self.sections.get(*i)?.footer.as_ref()?.blocks,
            Root::Note(_) => return None,
        };
        for &(b, r, c) in &p.cells {
            let BlockKind::Table { rows, .. } = &blocks.get(b)?.kind else {
                return None;
            };
            blocks = &rows.get(r)?.cells.get(c)?.blocks;
        }
        Some(blocks)
    }

    pub fn list_mut(&mut self, p: &BlockPath) -> Option<&mut Blocks> {
        let mut blocks = match &p.root {
            Root::Body(i) => &mut self.sections.get_mut(*i)?.blocks,
            Root::Header(i) => &mut self.sections.get_mut(*i)?.header.as_mut()?.blocks,
            Root::Footer(i) => &mut self.sections.get_mut(*i)?.footer.as_mut()?.blocks,
            Root::Note(_) => return None,
        };
        for &(b, r, c) in &p.cells {
            let block = std::sync::Arc::make_mut(blocks.get_mut(b)?);
            let BlockKind::Table { rows, .. } = &mut block.kind else {
                return None;
            };
            blocks = &mut rows.get_mut(r)?.cells.get_mut(c)?.blocks;
        }
        Some(blocks)
    }

    pub fn block(&self, id: &str) -> Option<&Block> {
        let p = self.path(id)?;
        self.list(&p)?.get(p.index).map(AsRef::as_ref)
    }

    pub fn block_mut(&mut self, id: &str) -> Option<&mut Block> {
        let p = self.path(id)?;
        self.list_mut(&p)?
            .get_mut(p.index)
            .map(std::sync::Arc::make_mut)
    }

    /// Blocs feuilles de la zone qui contient `id` (tout le corps, ou un en-tête, ou un pied),
    /// dans l'ordre de lecture. Une sélection ne sort pas de sa zone.
    pub fn leaves_of(&self, id: &str) -> Vec<&Block> {
        match self.path(id).map(|p| p.root) {
            Some(Root::Header(i)) => {
                let mut v = Vec::new();
                if let Some(h) = &self.sections[i].header {
                    collect_leaves(&h.blocks, &mut v);
                }
                v
            }
            Some(Root::Footer(i)) => {
                let mut v = Vec::new();
                if let Some(f) = &self.sections[i].footer {
                    collect_leaves(&f.blocks, &mut v);
                }
                v
            }
            _ => self.leaves(),
        }
    }

    /// Blocs feuilles du corps.
    pub fn leaves(&self) -> Vec<&Block> {
        let mut v = Vec::new();
        for s in &self.sections {
            collect_leaves(&s.blocks, &mut v);
        }
        v
    }

    pub fn start(&self) -> Pos {
        self.leaves()
            .first()
            .map_or_else(Pos::default, |b| Pos::new(&b.id, 0))
    }
    pub fn end(&self) -> Pos {
        self.leaves()
            .last()
            .map_or_else(Pos::default, |b| Pos::new(&b.id, block_len(b)))
    }

    /// La position existe-t-elle encore ? Sinon, la plus proche.
    pub fn clamp(&self, p: &Pos) -> Pos {
        let Some(b) = self.block(&p.block) else {
            return self.start();
        };
        let mut out = p.clone();
        out.offset = out.offset.min(block_len(b));
        if let Some(m) = &mut out.math {
            match equation(b, out.offset) {
                Some(root) => m.clamp(root),
                None => out.math = None,
            }
        }
        out
    }

    /// Flèche droite : entre dans les équations et les cases, saute les signes combinants.
    pub fn next_pos(&self, p: &Pos) -> Option<Pos> {
        let b = self.block(&p.block)?;
        if let Some(m) = &p.math {
            let root = equation(b, p.offset)?;
            return Some(match m.next(root) {
                Some(n) => Pos::in_math(&p.block, p.offset, n),
                None => Pos::new(&p.block, p.offset + 1),
            });
        }
        if p.offset < block_len(b) {
            if equation(b, p.offset).is_some() {
                return Some(Pos::in_math(&p.block, p.offset, MathPos::root(0)));
            }
            let o = b.content().map_or(p.offset + 1, |c| {
                crate::emoji::next_boundary(&inline::plain(c), p.offset)
            });
            return Some(Pos::new(&p.block, o));
        }
        let leaves = self.leaves_of(&p.block);
        let i = leaves.iter().position(|x| x.id == p.block)?;
        leaves.get(i + 1).map(|n| Pos::new(&n.id, 0))
    }

    /// Flèche gauche.
    pub fn prev_pos(&self, p: &Pos) -> Option<Pos> {
        let b = self.block(&p.block)?;
        if let Some(m) = &p.math {
            let root = equation(b, p.offset)?;
            return Some(match m.prev(root) {
                Some(n) => Pos::in_math(&p.block, p.offset, n),
                None => Pos::new(&p.block, p.offset),
            });
        }
        if p.offset > 0 {
            let o = b.content().map_or(p.offset - 1, |c| {
                crate::emoji::prev_boundary(&inline::plain(c), p.offset)
            });
            if let Some(root) = equation(b, o) {
                return Some(Pos::in_math(&p.block, o, MathPos::root(root.len())));
            }
            return Some(Pos::new(&p.block, o));
        }
        let leaves = self.leaves_of(&p.block);
        let i = leaves.iter().position(|x| x.id == p.block)?;
        let prev = leaves.get(i.checked_sub(1)?)?;
        Some(Pos::new(&prev.id, block_len(prev)))
    }

    /// Les deux bouts de la sélection, dans l'ordre de lecture.
    pub fn ordered(&self, s: &Selection) -> (Pos, Pos) {
        let leaves = self.leaves_of(&s.anchor.block);
        let key = |p: &Pos| {
            (
                leaves.iter().position(|b| b.id == p.block),
                // Avant l'équation (0), dedans (1), après (= offset suivant).
                p.offset * 2 + usize::from(p.math.is_some()),
                p.math.as_ref().map(MathPos::key),
            )
        };
        if key(&s.anchor) <= key(&s.focus) {
            (s.anchor.clone(), s.focus.clone())
        } else {
            (s.focus.clone(), s.anchor.clone())
        }
    }
}
