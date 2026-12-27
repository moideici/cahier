//! Équations : insertion, frappe, suppression, structures.

use super::text::empty_paragraph;
use super::{EditResult, Editor};
use crate::assist::MathKey;
use crate::inline::{self, Inline};
use crate::math::{MathItem, MathNode, NodeKind, Seq};
use crate::model::{Block, BlockKind};
use crate::position::{MathPos, MathStep, Pos, Selection, equation, equation_mut};

impl Editor {
    pub fn in_equation(&self) -> bool {
        self.selection.focus.math.is_some()
    }

    fn math_focus(&self) -> EditResult<(Pos, MathPos)> {
        let p = self.selection.focus.clone();
        let m = p
            .math
            .clone()
            .ok_or("le curseur n’est pas dans une équation")?;
        Ok((p, m))
    }

    /// Racine de l'équation du curseur.
    fn root_mut(&mut self, p: &Pos) -> EditResult<&mut Seq> {
        let block = self.block_mut(&p.block)?;
        equation_mut(block, p.offset).ok_or_else(|| "pas d’équation ici".into())
    }

    fn caret_math(&mut self, p: &Pos, m: MathPos) {
        self.selection = Selection::caret(Pos::in_math(&p.block, p.offset, m));
    }

    /// Alt+= : ouvre une équation (hors texte sur un paragraphe vide, sinon en ligne), met le
    /// texte sélectionné en équation, ou sort de l'équation courante.
    pub fn insert_equation(&mut self, display: Option<bool>) -> EditResult {
        if let Some(_m) = &self.selection.focus.math {
            let p = self.selection.focus.clone();
            self.selection = Selection::caret(Pos::new(&p.block, p.offset + 1));
            return Ok(());
        }
        let selected = self.copy().plain();
        self.delete_selection()?;
        self.ensure_text_caret()?;
        let p = self.selection.focus.clone();
        let m = if selected.is_empty() {
            Seq::default()
        } else {
            self.assist.parse(&selected.replace('\n', " "))
        };
        let end = m.len();
        let block = self.block_mut(&p.block)?;
        let empty = block.content().is_some_and(Vec::is_empty);
        // Comme Word : sur un paragraphe de corps vide, il devient l'équation ; aucun paragraphe
        // vide ne reste derrière elle (ni sous une équation de case de tableau).
        let replace = empty
            && block.list.is_none()
            && block
                .style
                .as_deref()
                .is_none_or(|s| s == "normal" || s == "bodyText");
        if display.unwrap_or(empty) && replace {
            block.kind = BlockKind::Math {
                m,
                jc: None,
                number: None,
                lin: None,
            };
            self.selection = Selection::caret(Pos::in_math(&p.block, 0, MathPos::root(end)));
        } else if display.unwrap_or(empty) {
            let new = Block::new(BlockKind::Math {
                m,
                jc: None,
                number: None,
                lin: None,
            });
            self.insert_blocks(vec![new])?;
            let at = self.selection.focus.block.clone();
            // Le bloc inséré précède le paragraphe où le curseur a été placé, ou le porte.
            let leaves = self.doc.leaves_of(&at);
            let i = leaves
                .iter()
                .position(|b| b.id == at)
                .ok_or("curseur perdu")?;
            let id = leaves[..=i]
                .iter()
                .rev()
                .find(|b| matches!(b.kind, BlockKind::Math { .. }))
                .map(|b| b.id.clone())
                .ok_or("équation introuvable")?;
            self.selection = Selection::caret(Pos::in_math(&id, 0, MathPos::root(end)));
        } else {
            let content = block.content_mut().ok_or("impossible ici")?;
            inline::insert(content, p.offset, vec![Inline::Math { m }]);
            self.selection = Selection::caret(Pos::in_math(&p.block, p.offset, MathPos::root(end)));
        }
        Ok(())
    }

    /// Insère un arbre déjà construit au curseur de l'équation.
    pub fn fill_equation(&mut self, m: Seq) -> EditResult {
        let (p, mut at) = self.math_focus()?;
        let n = m.len();
        let root = self.root_mut(&p)?;
        let seq = at.seq_mut(root).ok_or("position perdue")?;
        seq.insert(at.offset, m.0);
        at.offset += n;
        self.caret_math(&p, at);
        Ok(())
    }

    /// Bascule entre équation en ligne et hors texte (seule sur sa ligne).
    pub fn toggle_equation_display(&mut self) -> EditResult {
        let (p, m) = self.math_focus()?;
        let block = self.doc.block(&p.block).ok_or("curseur perdu")?.clone();
        let root = equation(&block, p.offset)
            .ok_or("pas d’équation ici")?
            .clone();
        match &block.kind {
            BlockKind::Math { .. } => {
                let b = self.block_mut(&p.block)?;
                b.kind = BlockKind::Paragraph {
                    content: vec![Inline::Math { m: root }],
                };
                b.style = Some("bodyText".into());
                self.caret_math(&Pos::new(&p.block, 0), m);
            }
            BlockKind::Paragraph { content } => {
                let path = self.doc.path(&p.block).ok_or("curseur perdu")?;
                let mut head = content.clone();
                let tail = {
                    let mut t = content.clone();
                    inline::remove(&mut t, 0, p.offset + 1);
                    t
                };
                let len = inline::len(&head);
                inline::remove(&mut head, p.offset, len);
                let new = Block::new(BlockKind::Math {
                    m: root,
                    jc: None,
                    number: None,
                    lin: None,
                });
                let id = new.id.clone();
                let mut parts: Vec<std::sync::Arc<Block>> = Vec::new();
                if !head.is_empty() {
                    let mut b = block.clone();
                    b.kind = BlockKind::Paragraph { content: head };
                    parts.push(b.into());
                }
                parts.push(new.into());
                if !tail.is_empty() {
                    let mut b = block.clone();
                    b.id = crate::id::new('b');
                    b.kind = BlockKind::Paragraph { content: tail };
                    parts.push(b.into());
                }
                let list = self.doc.list_mut(&path).ok_or("bloc introuvable")?;
                list.splice(path.index..=path.index, parts);
                self.caret_math(&Pos::new(&id, 0), m);
            }
            _ => return Err("pas d’équation ici".into()),
        }
        Ok(())
    }

    /// Frappe dans une équation.
    pub(super) fn insert_math_text(&mut self, text: &str) -> EditResult {
        let (p, mut m) = self.math_focus()?;
        let text = text.replace(['\n', '\r'], "");
        let root = self.root_mut(&p)?;
        let seq = m.seq_mut(root).ok_or("position perdue")?;
        seq.insert_text(m.offset, &text);
        m.offset += text.chars().count();
        self.caret_math(&p, m);
        Ok(())
    }

    /// Correction automatique et construction après une frappe. Rend vrai si l'arbre a changé.
    pub(super) fn math_assist_step(&mut self, typed: &str) -> bool {
        let Ok((p, m)) = self.math_focus() else {
            return false;
        };
        let Some(mut root) = self
            .doc
            .block(&p.block)
            .and_then(|b| equation(b, p.offset))
            .cloned()
        else {
            return false;
        };
        let Some(to) = self.assist.after_insert(&mut root, &m, typed) else {
            return false;
        };
        let Ok(slot) = self.root_mut(&p) else {
            return false;
        };
        *slot = root;
        self.caret_math(&p, to);
        true
    }

    /// Retour arrière (`forward` faux) ou Suppr dans une équation.
    pub(super) fn math_delete(&mut self, forward: bool) -> EditResult {
        let (p, mut m) = self.math_focus()?;
        let root = self.root_mut(&p)?;
        let empty_equation = root.is_empty();
        let seq = m.seq_mut(root).ok_or("position perdue")?;
        let len = seq.len();
        // Un emoji composé s'efface d'un seul coup.
        let plain = seq.plain();
        let target = if forward {
            (m.offset < len).then_some(m.offset)
        } else {
            (m.offset > 0).then(|| crate::emoji::prev_boundary(&plain, m.offset))
        };
        if let Some(at) = target {
            if seq.node_at(at).is_some() {
                // Une structure se sélectionne avant d'être supprimée.
                let a = MathPos {
                    path: m.path.clone(),
                    offset: at,
                };
                let b = MathPos {
                    path: m.path.clone(),
                    offset: at + 1,
                };
                self.selection = Selection {
                    anchor: Pos::in_math(&p.block, p.offset, a),
                    focus: Pos::in_math(&p.block, p.offset, b),
                };
                return Ok(());
            }
            seq.remove(at, crate::emoji::next_boundary(&plain, at));
            m.offset = at;
            self.caret_math(&p, m);
            return Ok(());
        }
        // Au bord d'une séquence.
        let Some(step) = m.path.pop() else {
            if empty_equation {
                return self.remove_equation(&p);
            }
            return Ok(());
        };
        let parent = m.seq_mut(self.root_mut(&p)?).ok_or("position perdue")?;
        let all_empty = parent
            .node_at(step.at)
            .is_some_and(|n| n.args.iter().all(Seq::is_empty));
        if all_empty {
            parent.remove(step.at, step.at + 1);
            m.offset = step.at;
        } else {
            m.offset = step.at + usize::from(forward);
        }
        self.caret_math(&p, m);
        Ok(())
    }

    fn remove_equation(&mut self, p: &Pos) -> EditResult {
        let block = self.block_mut(&p.block)?;
        match &mut block.kind {
            BlockKind::Paragraph { content } => {
                inline::remove(content, p.offset, p.offset + 1);
                self.selection = Selection::caret(Pos::new(&p.block, p.offset));
            }
            _ => {
                let path = self.doc.path(&p.block).ok_or("curseur perdu")?;
                let list = self.doc.list_mut(&path).ok_or("bloc introuvable")?;
                list[path.index] = empty_paragraph("bodyText");
                let id = list[path.index].id.clone();
                self.selection = Selection::caret(Pos::new(&id, 0));
            }
        }
        Ok(())
    }

    /// Ramène les deux bouts à la plus proche séquence commune, nœuds entiers.
    fn common_range(a: &MathPos, b: &MathPos) -> (Vec<MathStep>, usize, usize) {
        let k = a
            .path
            .iter()
            .zip(&b.path)
            .take_while(|(x, y)| x == y)
            .count();
        let end = |m: &MathPos, after: bool| match m.path.get(k) {
            Some(step) => step.at + usize::from(after),
            None => m.offset,
        };
        let (x, y) = (end(a, false), end(b, true));
        (a.path[..k].to_vec(), x.min(y), x.max(y))
    }

    pub(super) fn delete_math_selection(&mut self, a: Pos, b: Pos) -> EditResult {
        let (x, y) = (a.math.clone().ok_or("")?, b.math.ok_or("")?);
        let (path, from, to) = Self::common_range(&x, &y);
        let mut m = MathPos { path, offset: from };
        let root = self.root_mut(&a)?;
        let seq = m.seq_mut(root).ok_or("position perdue")?;
        seq.remove(from, to);
        m.clamp(root);
        self.caret_math(&a, m);
        Ok(())
    }

    pub(super) fn math_slice(&self, at: &Pos, a: &MathPos, b: &MathPos) -> Option<Seq> {
        let root = equation(self.doc.block(&at.block)?, at.offset)?;
        let (path, from, to) = Self::common_range(a, b);
        let mut seq = MathPos { path, offset: 0 }.seq(root)?.clone();
        Some(Seq(seq.remove(from, to)))
    }

    /// Laisse le moteur de maths traiter une touche. `false` : pas d’équation ou rien à faire.
    pub fn math_key(&mut self, key: MathKey) -> bool {
        let Ok((p, m)) = self.math_focus() else {
            return false;
        };
        let erase = matches!(key, MathKey::Backspace | MathKey::Delete);
        if erase && !self.selection.is_caret() {
            return false;
        }
        let Some(old) = self.root_mut(&p).ok().map(|r| r.clone()) else {
            return false;
        };
        let mut root = old.clone();
        let Some(to) = self.assist.key(&mut root, &m, key) else {
            return false;
        };
        if root != old
            && let Ok(r) = self.root_mut(&p)
        {
            *r = root;
        }
        self.caret_math(&p, to);
        true
    }

    /// « Texte normal » : la sélection passe des lettres de maths au texte droit, ou revient.
    pub fn math_normal_text(&mut self) -> EditResult {
        let (a, b) = self.doc.ordered(&self.selection);
        let (Some(x), Some(y)) = (a.math.clone(), b.math.clone()) else {
            return Err("sélectionner du texte dans une équation".into());
        };
        if a.block != b.block || a.offset != b.offset || x.path != y.path || x.offset >= y.offset {
            return Err("sélectionner du texte dans une équation".into());
        }
        let mut root = self.root_mut(&a)?.clone();
        if !self.assist.toggle_normal(&mut root, &x, y.offset) {
            return Err("rien à basculer".into());
        }
        *self.root_mut(&a)? = root;
        Ok(())
    }

    /// Insère une structure vide (ou autour de la sélection) et y place le curseur. Hors d'une
    /// équation, en ouvre une.
    pub fn insert_structure(&mut self, mut node: MathNode) -> EditResult {
        if !self.in_equation() {
            self.insert_equation(None)?;
        }
        let mut wrapped = Seq::default();
        if !self.selection.is_caret() {
            let (a, b) = self.doc.ordered(&self.selection);
            if let (Some(x), Some(y)) = (&a.math, &b.math) {
                wrapped = self.math_slice(&a, x, y).unwrap_or_default();
                self.delete_math_selection(a, b)?;
            }
        }
        let (p, mut m) = self.math_focus()?;
        let main = match node.kind {
            NodeKind::Fraction | NodeKind::Delimiter | NodeKind::Matrix | NodeKind::EqArray => 0,
            k => k.arg_keys().iter().position(|a| *a == "e").unwrap_or(0),
        };
        let had_selection = !wrapped.is_empty();
        if had_selection {
            node.args[main] = wrapped;
        }
        // Premier argument vide et visible, sinon après la structure.
        let empty = (0..node.args.len()).find(|&i| node.arg_visible(i) && node.args[i].is_empty());
        // La base d'un grand opérateur ou d'une fonction se remplit après le reste.
        let arg = match node.kind {
            NodeKind::Radical => Some(main).filter(|&i| node.args[i].is_empty()).or(empty),
            _ => empty,
        };
        let root = self.root_mut(&p)?;
        let seq = m.seq_mut(root).ok_or("position perdue")?;
        let at = m.offset;
        seq.insert(at, vec![MathItem::Node(node)]);
        match arg {
            Some(arg) => {
                m.path.push(MathStep { at, arg });
                m.offset = 0;
            }
            None => m.offset = at + 1,
        }
        self.caret_math(&p, m);
        Ok(())
    }

    /// Ligne ou colonne en plus ou en moins dans la matrice (ou le système) du curseur.
    pub fn matrix_edit(&mut self, column: bool, delete: bool) -> EditResult {
        let (p, mut m) = self.math_focus()?;
        let root = self.root_mut(&p)?;
        // Le nœud à listes le plus proche sur le chemin.
        let depth = (0..m.path.len())
            .rev()
            .find(|&d| {
                let parent = MathPos {
                    path: m.path[..d].to_vec(),
                    offset: 0,
                };
                parent
                    .seq(root)
                    .and_then(|s| s.node_at(m.path[d].at))
                    .is_some_and(|n| {
                        n.kind == NodeKind::Matrix || (!column && n.kind == NodeKind::EqArray)
                    })
            })
            .ok_or("le curseur n’est pas dans une matrice")?;
        let step = m.path[depth];
        m.path.truncate(depth);
        let parent = m.seq_mut(root).ok_or("position perdue")?;
        let node = parent.node_at_mut(step.at).ok_or("position perdue")?;
        let cols = node.cols.max(1);
        let rows = node.args.len() / cols;
        let (row, col) = (step.arg / cols, step.arg % cols);
        let (mut new_row, mut new_col) = (row, col);
        match (column, delete) {
            (false, false) => {
                let at = (row + 1) * cols;
                node.args.splice(at..at, vec![Seq::default(); cols]);
                new_row += 1;
            }
            (false, true) if rows > 1 => {
                node.args.drain(row * cols..(row + 1) * cols);
                new_row = row.min(rows - 2);
            }
            (true, false) => {
                for r in (0..rows).rev() {
                    node.args.insert(r * cols + col + 1, Seq::default());
                }
                node.cols = cols + 1;
                new_col += 1;
            }
            (true, true) if cols > 1 => {
                for r in (0..rows).rev() {
                    node.args.remove(r * cols + col);
                }
                node.cols = cols - 1;
                new_col = col.min(cols - 2);
            }
            _ => return Err("c’est la dernière".into()),
        }
        let arg = new_row * node.cols.max(1) + new_col;
        m.path.push(MathStep { at: step.at, arg });
        m.offset = 0;
        self.caret_math(&p, m);
        Ok(())
    }

    /// Forme professionnelle (`true`) ou linéaire de l'équation du curseur.
    pub fn convert_equation(&mut self, professional: bool) -> EditResult {
        let (p, _) = self.math_focus()?;
        let mut root = equation(self.doc.block(&p.block).ok_or("curseur perdu")?, p.offset)
            .ok_or("pas d’équation ici")?
            .clone();
        if professional {
            self.assist.build_up(&mut root);
        } else {
            self.assist.build_down(&mut root);
        }
        let end = root.len();
        *self.root_mut(&p)? = root;
        self.caret_math(&p, MathPos::root(end));
        Ok(())
    }
}
