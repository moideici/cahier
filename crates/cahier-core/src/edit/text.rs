//! Texte : frappe, suppression, paragraphes, presse-papiers, recherche.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{EditResult, Editor};
use crate::inline::{self, Inline};
use crate::model::{Block, BlockKind, Blocks};
use crate::position::{BlockPath, Pos, Selection, block_len};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Char,
    Word,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaseMode {
    Upper,
    Lower,
    Title,
    Sentence,
    Toggle,
}

/// Contenu copié. `inline` : un bout d'un seul paragraphe, à fondre dans celui où l'on colle.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Fragment {
    pub blocks: Vec<Block>,
    #[serde(default)]
    pub inline: bool,
    /// Images référencées, en base64.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub media: std::collections::BTreeMap<String, String>,
}

impl Fragment {
    pub fn plain(&self) -> String {
        self.blocks
            .iter()
            .map(plain_block)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn plain_block(b: &Block) -> String {
    match &b.kind {
        BlockKind::Paragraph { content } => content
            .iter()
            .map(|x| match x {
                Inline::Text { text, .. } => text.clone(),
                Inline::Break => "\n".into(),
                Inline::Math { m } => m.plain(),
                _ => String::new(),
            })
            .collect(),
        BlockKind::Code { text, .. } => text.clone(),
        BlockKind::Math { m, lin, .. } => lin.clone().unwrap_or_else(|| m.plain()),
        BlockKind::Table { rows, .. } => rows
            .iter()
            .map(|r| {
                r.cells
                    .iter()
                    .map(|c| {
                        c.blocks
                            .iter()
                            .map(|b| plain_block(b))
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

pub(super) fn empty_paragraph(style: &str) -> Arc<Block> {
    Arc::new(Block::paragraph(style, Vec::new()))
}

/// Une liste de blocs n'est jamais vide : le curseur a toujours où aller.
pub(super) fn keep_one(blocks: &mut Blocks) {
    if blocks.is_empty() {
        blocks.push(empty_paragraph("bodyText"));
    }
}

/// Coupe d'un texte brut en positions de caractères.
fn char_range(text: &str, from: usize, to: usize) -> std::ops::Range<usize> {
    let at = |n| text.char_indices().nth(n).map_or(text.len(), |c| c.0);
    at(from)..at(to.max(from))
}

fn remove_range(b: &mut Block, from: usize, to: usize) {
    match &mut b.kind {
        BlockKind::Paragraph { content } => {
            inline::remove(content, from, to);
        }
        BlockKind::Code { text, .. } => {
            let r = char_range(text, from, to);
            text.replace_range(r, "");
        }
        _ => {}
    }
}

fn is_text_block(b: &Block) -> bool {
    matches!(b.kind, BlockKind::Paragraph { .. } | BlockKind::Code { .. })
}

/// Identifiants neufs pour un bloc collé ou dupliqué, cases comprises.
pub(super) fn renew_ids(b: &mut Block) {
    b.id = crate::id::new('b');
    if let BlockKind::Table { rows, .. } = &mut b.kind {
        for cell in rows.iter_mut().flat_map(|r| &mut r.cells) {
            for block in &mut cell.blocks {
                renew_ids(Arc::make_mut(block));
            }
        }
    }
}

impl Editor {
    pub(super) fn set_caret(&mut self, p: Pos) {
        self.selection = Selection::caret(p);
    }

    fn path_of(&self, id: &str) -> EditResult<BlockPath> {
        self.doc
            .path(id)
            .ok_or_else(|| format!("bloc {id} introuvable"))
    }

    pub(super) fn block_mut(&mut self, id: &str) -> EditResult<&mut Block> {
        self.doc
            .block_mut(id)
            .ok_or_else(|| format!("bloc {id} introuvable"))
    }

    /// Supprime la sélection, où qu'elle soit, et place le curseur à son début.
    pub fn delete_selection(&mut self) -> EditResult {
        if self.selection.is_caret() {
            return Ok(());
        }
        let (mut a, mut b) = self.doc.ordered(&self.selection);
        if a.block == b.block && a.offset == b.offset && a.math.is_some() && b.math.is_some() {
            return self.delete_math_selection(a, b);
        }
        // Une sélection qui sort d'une équation la prend en entier.
        a.math = None;
        if b.math.take().is_some() {
            b.offset += 1;
        }

        if a.block == b.block {
            let block = self.block_mut(&a.block)?;
            if is_text_block(block) {
                remove_range(block, a.offset, b.offset);
            } else if a.offset == 0 && b.offset >= 1 {
                let path = self.path_of(&a.block)?;
                let list = self.doc.list_mut(&path).ok_or("bloc introuvable")?;
                list[path.index] = empty_paragraph("bodyText");
                a = Pos::new(&list[path.index].id, 0);
            }
            self.set_caret(a);
            return Ok(());
        }

        let pa = self.path_of(&a.block)?;
        let pb = self.path_of(&b.block)?;
        let ids: Vec<String> = self
            .doc
            .leaves_of(&a.block)
            .iter()
            .map(|x| x.id.clone())
            .collect();
        let i = ids
            .iter()
            .position(|x| *x == a.block)
            .ok_or("début introuvable")?;
        let j = ids
            .iter()
            .position(|x| *x == b.block)
            .ok_or("fin introuvable")?;
        let same = |p: &BlockPath, q: &BlockPath| p.root == q.root && p.cells == q.cells;
        for id in &ids[i + 1..j] {
            let Some(p) = self.doc.path(id) else { continue };
            // Le plus grand tableau qui ne contient aucun des deux bouts part en entier.
            let level = (0..p.cells.len()).find(|&k| {
                let holds = |q: &BlockPath| {
                    q.root == p.root
                        && q.cells.len() > k
                        && q.cells[..k] == p.cells[..k]
                        && q.cells[k].0 == p.cells[k].0
                };
                let a_now = self.doc.path(&a.block);
                let b_now = self.doc.path(&b.block);
                !a_now.as_ref().is_some_and(holds) && !b_now.as_ref().is_some_and(holds)
            });
            if let Some(k) = level {
                let table = BlockPath {
                    root: p.root.clone(),
                    cells: p.cells[..k].to_vec(),
                    index: p.cells[k].0,
                };
                if let Some(list) = self.doc.list_mut(&table) {
                    list.remove(table.index);
                    keep_one(list);
                }
            } else if p.cells.is_empty() || same(&p, &pa) || same(&p, &pb) {
                if let Some(list) = self.doc.list_mut(&p) {
                    list.remove(p.index);
                    keep_one(list);
                }
            } else {
                let block = self.block_mut(id)?;
                let n = block_len(block);
                remove_range(block, 0, n);
            }
        }

        // La fin d'abord, puis le début.
        let mut tail = None;
        {
            let block = self.block_mut(&b.block)?;
            if is_text_block(block) {
                remove_range(block, 0, b.offset);
                tail = block.content().cloned();
            } else if b.offset >= 1 {
                let p = self.path_of(&b.block)?;
                let list = self.doc.list_mut(&p).ok_or("bloc introuvable")?;
                list.remove(p.index);
                keep_one(list);
            }
        }
        let head = self.block_mut(&a.block)?;
        let n = block_len(head);
        if is_text_block(head) {
            remove_range(head, a.offset, n);
            let (pa, pb) = (self.path_of(&a.block)?, self.doc.path(&b.block));
            if let (Some(tail), Some(pb)) = (tail, pb)
                && same(&pa, &pb)
                && let Some(content) = self.block_mut(&a.block)?.content_mut()
            {
                content.extend(tail);
                inline::normalize(content);
                let list = self.doc.list_mut(&pb).ok_or("bloc introuvable")?;
                list.remove(pb.index);
            }
        } else if a.offset == 0 {
            let p = self.path_of(&a.block)?;
            let list = self.doc.list_mut(&p).ok_or("bloc introuvable")?;
            list.remove(p.index);
            keep_one(list);
            let next = self.doc.clamp(&Pos::new(&b.block, 0));
            a = next;
        }
        self.set_caret(a);
        Ok(())
    }

    /// Garantit un paragraphe ou un bloc de code sous le curseur (on tape à côté d'une image,
    /// d'un saut de page, d'une équation hors texte…).
    pub(super) fn ensure_text_caret(&mut self) -> EditResult {
        let p = self.selection.focus.clone();
        let block = self.doc.block(&p.block).ok_or("curseur perdu")?;
        if p.math.is_some() || is_text_block(block) {
            return Ok(());
        }
        let path = self.path_of(&p.block)?;
        let new = empty_paragraph("bodyText");
        let id = new.id.clone();
        let list = self.doc.list_mut(&path).ok_or("bloc introuvable")?;
        list.insert(path.index + usize::from(p.offset > 0), new);
        self.set_caret(Pos::new(&id, 0));
        Ok(())
    }

    /// Insère du texte au curseur, à la place de la sélection. `\n` ouvre un paragraphe.
    pub fn insert_text(&mut self, text: &str) -> EditResult {
        self.delete_selection()?;
        if self.selection.focus.math.is_some() {
            return self.insert_math_text(text);
        }
        for (i, part) in text.replace('\r', "").split('\n').enumerate() {
            if i > 0 {
                self.split_paragraph()?;
            }
            if part.is_empty() {
                continue;
            }
            self.ensure_text_caret()?;
            let p = self.selection.focus.clone();
            let pending = self.pending.clone();
            let n = part.chars().count();
            match &mut self.block_mut(&p.block)?.kind {
                BlockKind::Paragraph { content } => {
                    let marks = pending.unwrap_or_else(|| inline::marks_at(content, p.offset));
                    inline::insert(content, p.offset, vec![Inline::styled(part, marks)]);
                }
                BlockKind::Code { text, .. } => {
                    let at = char_range(text, p.offset, p.offset).start;
                    text.insert_str(at, part);
                }
                _ => return Err("on ne peut pas écrire ici".into()),
            }
            self.set_caret(Pos::new(&p.block, p.offset + n));
        }
        Ok(())
    }

    /// Entrée.
    pub fn split_paragraph(&mut self) -> EditResult {
        self.delete_selection()?;
        let mut p = self.selection.focus.clone();
        // Entrée dans une équation : on en sort, puis nouveau paragraphe.
        if p.math.take().is_some() {
            p.offset += 1;
            self.set_caret(p.clone());
        }
        let path = self.path_of(&p.block)?;
        let block = self.doc.block(&p.block).ok_or("curseur perdu")?.clone();
        match &block.kind {
            BlockKind::Code { .. } => return self.insert_code_newline(&p),
            BlockKind::Paragraph { content } => {
                // Entrée sur un élément de liste vide : on sort de la liste.
                if content.is_empty() && block.list.is_some() {
                    let b = self.block_mut(&p.block)?;
                    // Comme Word : on remonte d'un niveau avant de quitter la liste.
                    if let Some(list) = b.list.as_mut().filter(|l| l.level > 0) {
                        list.level -= 1;
                        return Ok(());
                    }
                    b.list = None;
                    b.style = Some("bodyText".into());
                    return Ok(());
                }
                let len = inline::len(content);
                let mut head = block.clone();
                let mut tail = block.clone();
                tail.id = crate::id::new('b');
                if let Some(c) = head.content_mut() {
                    inline::remove(c, p.offset, len);
                }
                if let Some(c) = tail.content_mut() {
                    inline::remove(c, 0, p.offset);
                }
                tail.par.page_break_before = None;
                if p.offset == len {
                    let next = block
                        .style
                        .as_ref()
                        .and_then(|s| self.doc.styles.styles.get(s))
                        .and_then(|s| s.next.clone());
                    if let Some(next) = next {
                        tail.style = Some(next);
                        tail.par = Default::default();
                    }
                }
                let id = tail.id.clone();
                let list = self.doc.list_mut(&path).ok_or("bloc introuvable")?;
                list[path.index] = Arc::new(head);
                list.insert(path.index + 1, Arc::new(tail));
                self.set_caret(Pos::new(&id, 0));
            }
            _ => {
                let new = empty_paragraph("bodyText");
                let id = new.id.clone();
                let list = self.doc.list_mut(&path).ok_or("bloc introuvable")?;
                list.insert(path.index + usize::from(p.offset > 0), new);
                if p.offset > 0 {
                    self.set_caret(Pos::new(&id, 0));
                }
            }
        }
        Ok(())
    }

    fn insert_code_newline(&mut self, p: &Pos) -> EditResult {
        if let BlockKind::Code { text, .. } = &mut self.block_mut(&p.block)?.kind {
            let at = char_range(text, p.offset, p.offset).start;
            text.insert(at, '\n');
        }
        self.set_caret(Pos::new(&p.block, p.offset + 1));
        Ok(())
    }

    /// Frontière de mot avant ou après `offset`, dans un paragraphe.
    fn word_edge(chars: &[char], offset: usize, forward: bool) -> usize {
        let class = |c: char| {
            if c.is_whitespace() {
                0
            } else if c.is_alphanumeric() {
                1
            } else {
                2
            }
        };
        let n = chars.len();
        let mut i = offset.min(n);
        if forward {
            if i < n {
                let k = class(chars[i]);
                while i < n && class(chars[i]) == k {
                    i += 1;
                }
                while i < n && class(chars[i]) == 0 {
                    i += 1;
                }
            }
        } else {
            while i > 0 && class(chars[i - 1]) == 0 {
                i -= 1;
            }
            if i > 0 {
                let k = class(chars[i - 1]);
                while i > 0 && class(chars[i - 1]) == k {
                    i -= 1;
                }
            }
        }
        i
    }

    /// Position du mot suivant ou précédent (Ctrl+flèches).
    pub fn word_pos(&self, from: &Pos, forward: bool) -> Option<Pos> {
        let block = self.doc.block(&from.block)?;
        let len = block_len(block);
        if from.math.is_none() && is_text_block(block) {
            let chars: Vec<char> = match &block.kind {
                BlockKind::Paragraph { content } => inline::plain(content).chars().collect(),
                BlockKind::Code { text, .. } => text.chars().collect(),
                _ => Vec::new(),
            };
            if (forward && from.offset < len) || (!forward && from.offset > 0) {
                return Some(Pos::new(
                    &from.block,
                    Self::word_edge(&chars, from.offset, forward),
                ));
            }
        }
        if forward {
            self.doc.next_pos(from)
        } else {
            self.doc.prev_pos(from)
        }
    }

    /// Double clic : le mot autour de la position.
    pub fn select_word(&mut self, at: &Pos) {
        let Some(content) = self.doc.block(&at.block).and_then(Block::content) else {
            return;
        };
        let chars: Vec<char> = inline::plain(content).chars().collect();
        let word = |c: char| c.is_alphanumeric();
        let mut a = at.offset.min(chars.len());
        let mut b = a;
        while a > 0 && word(chars[a - 1]) {
            a -= 1;
        }
        while b < chars.len() && word(chars[b]) {
            b += 1;
        }
        self.set_selection(Selection {
            anchor: Pos::new(&at.block, a),
            focus: Pos::new(&at.block, b),
        });
    }

    /// Retour arrière.
    pub fn delete_backward(&mut self, unit: Unit) -> EditResult {
        if !self.selection.is_caret() {
            return self.delete_selection();
        }
        let p = self.selection.focus.clone();
        if p.math.is_some() {
            return self.math_delete(false);
        }
        let block = self.doc.block(&p.block).ok_or("curseur perdu")?;
        if p.offset > 0 {
            if is_text_block(block) {
                // Une équation se sélectionne d'abord, comme dans Word.
                let equation = crate::position::equation(block, p.offset - 1).is_some();
                let from = match unit {
                    Unit::Word if !equation => {
                        self.word_pos(&p, false).map_or(p.offset - 1, |q| q.offset)
                    }
                    _ => block.content().map_or(p.offset - 1, |c| {
                        crate::emoji::prev_boundary(&inline::plain(c), p.offset)
                    }),
                };
                if equation {
                    self.selection = Selection {
                        anchor: Pos::new(&p.block, from),
                        focus: p,
                    };
                } else {
                    remove_range(self.block_mut(&p.block)?, from, p.offset);
                    self.set_caret(Pos::new(&p.block, from));
                }
            } else {
                self.selection.anchor = Pos::new(&p.block, 0);
                self.delete_selection()?;
            }
            return Ok(());
        }
        // Au début d'un bloc.
        if block.list.is_some() {
            let b = self.block_mut(&p.block)?;
            b.list = None;
            b.style = Some("bodyText".into());
            return Ok(());
        }
        let empty = block.content().is_some_and(Vec::is_empty);
        let path = self.path_of(&p.block)?;
        if path.index == 0 {
            return Ok(());
        }
        let list = self.doc.list(&path).ok_or("bloc introuvable")?;
        let prev = list[path.index - 1].clone();
        if matches!(prev.kind, BlockKind::Paragraph { .. }) && block.content().is_some() {
            let offset = block_len(&prev);
            let tail = list[path.index].content().cloned().unwrap_or_default();
            let prev_empty = offset == 0;
            let list = self.doc.list_mut(&path).ok_or("bloc introuvable")?;
            if prev_empty {
                // Le paragraphe vide disparaît, celui-ci garde son style.
                list.remove(path.index - 1);
                return Ok(());
            }
            if let Some(c) = Arc::make_mut(&mut list[path.index - 1]).content_mut() {
                c.extend(tail);
                inline::normalize(c);
            }
            list.remove(path.index);
            self.set_caret(Pos::new(&prev.id, offset));
        } else if matches!(prev.kind, BlockKind::Break { .. }) {
            let list = self.doc.list_mut(&path).ok_or("bloc introuvable")?;
            list.remove(path.index - 1);
        } else if empty {
            let n = block_len(&prev);
            let list = self.doc.list_mut(&path).ok_or("bloc introuvable")?;
            list.remove(path.index);
            let target = if let BlockKind::Table { .. } = prev.kind {
                self.doc
                    .leaves_of(&prev.id)
                    .last()
                    .map(|_| self.doc.clamp(&Pos::new(&prev.id, n)))
            } else {
                Some(Pos::new(&prev.id, n))
            };
            if let Some(t) = target {
                self.set_caret(t);
            }
        } else if !matches!(prev.kind, BlockKind::Table { .. }) {
            self.selection = Selection {
                anchor: Pos::new(&prev.id, 0),
                focus: Pos::new(&prev.id, block_len(&prev)),
            };
        }
        Ok(())
    }

    /// Suppr.
    pub fn delete_forward(&mut self, unit: Unit) -> EditResult {
        if !self.selection.is_caret() {
            return self.delete_selection();
        }
        let p = self.selection.focus.clone();
        if p.math.is_some() {
            return self.math_delete(true);
        }
        let block = self.doc.block(&p.block).ok_or("curseur perdu")?;
        let len = block_len(block);
        if p.offset < len {
            let to = match unit {
                Unit::Word if is_text_block(block) => {
                    self.word_pos(&p, true).map_or(p.offset + 1, |q| q.offset)
                }
                _ => block.content().map_or(p.offset + 1, |c| {
                    crate::emoji::next_boundary(&inline::plain(c), p.offset)
                }),
            };
            self.selection.anchor = Pos::new(&p.block, to);
            return self.delete_selection();
        }
        // En fin de bloc : on remonte le suivant.
        let path = self.path_of(&p.block)?;
        let list = self.doc.list(&path).ok_or("bloc introuvable")?;
        let Some(next) = list.get(path.index + 1).cloned() else {
            return Ok(());
        };
        let empty = block.content().is_some_and(Vec::is_empty);
        let is_paragraph = block.content().is_some();
        let list = self.doc.list_mut(&path).ok_or("bloc introuvable")?;
        if empty {
            list.remove(path.index);
            let to = self.doc.clamp(&Pos::new(&next.id, 0));
            self.set_caret(to);
        } else if let (true, Some(tail)) = (is_paragraph, next.content()) {
            if let Some(c) = Arc::make_mut(&mut list[path.index]).content_mut() {
                c.extend(tail.clone());
                inline::normalize(c);
            }
            list.remove(path.index + 1);
        } else if matches!(next.kind, BlockKind::Break { .. }) {
            list.remove(path.index + 1);
        }
        Ok(())
    }

    /// Ce que copierait Ctrl+C.
    pub fn copy(&self) -> Fragment {
        let mut out = Fragment::default();
        if self.selection.is_caret() {
            return out;
        }
        let (a, mut b) = self.doc.ordered(&self.selection);
        if a.block == b.block
            && a.offset == b.offset
            && let (Some(x), Some(y)) = (&a.math, &b.math)
        {
            if let Some(m) = self.math_slice(&a, x, y) {
                out.blocks
                    .push(Block::paragraph("bodyText", vec![Inline::Math { m }]));
                out.inline = true;
            }
            return out;
        }
        if b.math.is_some() {
            b.offset += 1;
        }
        let leaves = self.doc.leaves_of(&a.block);
        let (Some(i), Some(j)) = (
            leaves.iter().position(|x| x.id == a.block),
            leaves.iter().position(|x| x.id == b.block),
        ) else {
            return out;
        };
        let mut tables: Vec<String> = Vec::new();
        for (k, leaf) in leaves.iter().enumerate().take(j + 1).skip(i) {
            // Un tableau traversé est copié en entier.
            if let Some(path) = self.doc.path(&leaf.id)
                && let Some(&(t, ..)) = path.cells.first()
                && i != j
            {
                let top = BlockPath {
                    root: path.root.clone(),
                    cells: Vec::new(),
                    index: t,
                };
                if let Some(table) = self.doc.list(&top).and_then(|l| l.get(t))
                    && !tables.contains(&table.id)
                {
                    tables.push(table.id.clone());
                    out.blocks.push((**table).clone());
                }
                continue;
            }
            let mut block = (*leaf).clone();
            let from = if k == i { a.offset } else { 0 };
            let to = if k == j { b.offset } else { block_len(&block) };
            match &mut block.kind {
                BlockKind::Paragraph { content } => *content = inline::slice(content, from, to),
                BlockKind::Code { text, .. } => {
                    *text = text[char_range(text, from, to)].to_string();
                }
                _ if from >= to => continue,
                _ => {}
            }
            out.blocks.push(block);
        }
        out.inline = i == j && out.blocks.first().is_some_and(|b| b.content().is_some());
        let json: String = out.blocks.iter().map(|b| b.to_json().to_string()).collect();
        for (name, data) in &self.doc.media {
            if json.contains(name.as_str()) {
                out.media.insert(name.clone(), crate::base64::encode(data));
            }
        }
        out
    }

    pub fn paste(&mut self, fragment: &Fragment) -> EditResult {
        self.delete_selection()?;
        for (name, data) in &fragment.media {
            if name.starts_with("media/") && !name.contains("..") {
                let data = crate::base64::decode(data).ok_or("image illisible")?;
                self.doc
                    .media
                    .entry(name.clone())
                    .or_insert_with(|| data.into());
            }
        }
        if fragment.blocks.is_empty() {
            return Ok(());
        }
        if self.selection.focus.math.is_some() {
            return self.insert_math_text(&fragment.plain().replace('\n', " "));
        }
        self.ensure_text_caret()?;
        let p = self.selection.focus.clone();
        if let BlockKind::Code { .. } = self.block_mut(&p.block)?.kind {
            return self.insert_text(&fragment.plain());
        }
        if fragment.inline {
            let items = fragment.blocks[0].content().cloned().unwrap_or_default();
            let n = inline::len(&items);
            if let Some(c) = self.block_mut(&p.block)?.content_mut() {
                inline::insert(c, p.offset, items);
            }
            self.set_caret(Pos::new(&p.block, p.offset + n));
            return Ok(());
        }
        let mut blocks: Vec<Block> = fragment.blocks.clone();
        blocks.iter_mut().for_each(renew_ids);
        let path = self.path_of(&p.block)?;
        let target = self.doc.block(&p.block).ok_or("curseur perdu")?.clone();
        let mut head = target.clone();
        let mut tail = target.clone();
        tail.id = crate::id::new('b');
        let len = block_len(&target);
        if let Some(c) = head.content_mut() {
            inline::remove(c, p.offset, len);
        }
        if let Some(c) = tail.content_mut() {
            inline::remove(c, 0, p.offset);
        }
        // Le premier paragraphe collé continue le début, le dernier précède la fin.
        if let Some(first) = blocks.first().and_then(Block::content).cloned() {
            if head.content().is_some_and(Vec::is_empty) {
                let id = head.id.clone();
                head = blocks.remove(0);
                head.id = id;
            } else {
                if let Some(c) = head.content_mut() {
                    c.extend(first);
                    inline::normalize(c);
                }
                blocks.remove(0);
            }
        }
        let caret;
        let last_is_paragraph = blocks.last().is_some_and(|b| b.content().is_some());
        if last_is_paragraph {
            let mut last = blocks.pop().ok_or("fragment vide")?;
            let n = block_len(&last);
            if let (Some(c), Some(rest)) = (last.content_mut(), tail.content().cloned()) {
                c.extend(rest);
                inline::normalize(c);
            }
            caret = Pos::new(&last.id, n);
            blocks.push(last);
        } else {
            caret = Pos::new(&tail.id, 0);
            blocks.push(tail);
        }
        let list = self.doc.list_mut(&path).ok_or("bloc introuvable")?;
        list.remove(path.index);
        let all = std::iter::once(head).chain(blocks).map(Arc::new);
        list.splice(path.index..path.index, all);
        self.set_caret(caret);
        Ok(())
    }

    /// Toutes les occurrences dans le texte des paragraphes du corps.
    pub fn find(&self, query: &str, match_case: bool, whole_word: bool) -> Vec<Selection> {
        let fold = |c: char| {
            if match_case {
                c
            } else {
                c.to_lowercase().next().unwrap_or(c)
            }
        };
        let needle: Vec<char> = query.chars().map(fold).collect();
        let mut out = Vec::new();
        if needle.is_empty() {
            return out;
        }
        for block in self.doc.leaves() {
            let Some(content) = block.content() else {
                continue;
            };
            let text: Vec<char> = inline::plain(content).chars().map(fold).collect();
            let mut i = 0;
            while i + needle.len() <= text.len() {
                let end = i + needle.len();
                let bounded = !whole_word
                    || ((i == 0 || !text[i - 1].is_alphanumeric())
                        && text.get(end).is_none_or(|c| !c.is_alphanumeric()));
                if bounded && text[i..end] == needle[..] {
                    out.push(Selection {
                        anchor: Pos::new(&block.id, i),
                        focus: Pos::new(&block.id, end),
                    });
                    i = end;
                } else {
                    i += 1;
                }
            }
        }
        out
    }

    /// Remplace tout et rend le nombre de remplacements.
    pub fn replace_all(
        &mut self,
        query: &str,
        with: &str,
        match_case: bool,
        whole_word: bool,
    ) -> EditResult<usize> {
        let found = self.find(query, match_case, whole_word);
        for s in found.iter().rev() {
            let b = self.block_mut(&s.anchor.block)?;
            if let Some(content) = b.content_mut() {
                let marks = inline::marks_at(content, s.anchor.offset + 1);
                inline::remove(content, s.anchor.offset, s.focus.offset);
                inline::insert(content, s.anchor.offset, vec![Inline::styled(with, marks)]);
            }
        }
        let to = self.doc.clamp(&self.selection.focus);
        self.set_caret(to);
        Ok(found.len())
    }

    /// Remplace `from..to` d'un paragraphe (correction d'un mot) en gardant sa mise en forme.
    pub fn replace_range(&mut self, block: &str, from: usize, to: usize, with: &str) -> EditResult {
        self.transact(|e| {
            let b = e.block_mut(block)?;
            let content = b.content_mut().ok_or("ce bloc n’a pas de texte")?;
            if from > to || to > inline::len(content) {
                return Err("le texte a changé".into());
            }
            let marks = inline::marks_at(content, (from + 1).min(to));
            inline::remove(content, from, to);
            inline::insert(content, from, vec![Inline::styled(with, marks)]);
            e.set_caret(Pos::new(block, from + with.chars().count()));
            Ok(())
        })
    }

    /// Modifier la casse de la sélection.
    pub fn change_case(&mut self, mode: CaseMode) -> EditResult {
        let ranges = self.text_ranges();
        let mut start_of_sentence = true;
        let mut start_of_word = true;
        for (id, from, to) in ranges {
            let b = self.block_mut(&id)?;
            let Some(content) = b.content_mut() else {
                continue;
            };
            let i = inline::split_at(content, from);
            let j = inline::split_at(content, to);
            for x in &mut content[i..j] {
                let Inline::Text { text, .. } = x else {
                    continue;
                };
                *text = text
                    .chars()
                    .map(|c| {
                        let upper = match mode {
                            CaseMode::Upper => true,
                            CaseMode::Lower => false,
                            CaseMode::Title => start_of_word,
                            CaseMode::Sentence => start_of_sentence && c.is_alphabetic(),
                            CaseMode::Toggle => c.is_lowercase(),
                        };
                        if c.is_alphabetic() {
                            start_of_sentence = false;
                        }
                        if matches!(c, '.' | '!' | '?') {
                            start_of_sentence = true;
                        }
                        start_of_word = !c.is_alphanumeric() && c != '’' && c != '\'';
                        // Une seule position par caractère : on ne prend que la première lettre.
                        let mapped = if upper {
                            c.to_uppercase().next()
                        } else {
                            c.to_lowercase().next()
                        };
                        mapped.unwrap_or(c)
                    })
                    .collect();
            }
            inline::normalize(content);
        }
        Ok(())
    }
}
