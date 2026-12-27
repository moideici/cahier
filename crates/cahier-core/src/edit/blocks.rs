//! Insertions : blocs, objets en ligne, tableaux, page, en-têtes, notes, commentaires.

use std::sync::Arc;

use serde_json::{Value, json};

use super::text::{empty_paragraph, keep_one, renew_ids};
use super::{EditResult, Editor};
use crate::inline::{self, Inline};
use crate::model::{Block, BlockKind, Cell, HeaderFooter, PageSetup, Row, Section};
use crate::position::{BlockPath, Pos, Root, Selection, block_len};

/// Côté d'insertion d'une ligne ou d'une colonne.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableSide {
    Before,
    After,
}

fn empty_cell() -> Cell {
    Cell {
        colspan: 1,
        rowspan: 1,
        fill: None,
        borders: None,
        blocks: vec![empty_paragraph("bodyText")],
        extra: Default::default(),
    }
}

/// Tableau et case du curseur.
struct InTable {
    table: BlockPath,
    row: usize,
    cell: usize,
}

impl Editor {
    /// Insère des objets en ligne au curseur.
    pub fn insert_inline(&mut self, items: Vec<Inline>) -> EditResult {
        self.delete_selection()?;
        if self.selection.focus.math.is_some() {
            return Err("impossible dans une équation".into());
        }
        self.ensure_text_caret()?;
        let p = self.selection.focus.clone();
        let n = inline::len(&items);
        let content = self
            .block_mut(&p.block)?
            .content_mut()
            .ok_or("impossible ici")?;
        inline::insert(content, p.offset, items);
        self.selection = Selection::caret(Pos::new(&p.block, p.offset + n));
        Ok(())
    }

    /// Insère des blocs à la place du curseur, en coupant le paragraphe au besoin. Le curseur
    /// va dans le premier bloc inséré s'il est vide, sinon après le dernier.
    pub fn insert_blocks(&mut self, mut blocks: Vec<Block>) -> EditResult {
        if blocks.is_empty() {
            return Ok(());
        }
        self.delete_selection()?;
        let mut p = self.selection.focus.clone();
        if p.math.take().is_some() {
            p.offset += 1;
        }
        let path = self.doc.path(&p.block).ok_or("curseur perdu")?;
        let current = self.doc.block(&p.block).ok_or("curseur perdu")?.clone();
        let len = block_len(&current);
        blocks.iter_mut().for_each(renew_ids);
        let count = blocks.len();
        let first_id = blocks[0].id.clone();
        let first_leaf = match &blocks[0].kind {
            BlockKind::Table { rows, .. } => rows
                .first()
                .and_then(|r| r.cells.first())
                .and_then(|c| c.blocks.first())
                .map(|b| b.id.clone()),
            _ => None,
        };
        let empty_first = blocks[0].content().is_some_and(Vec::is_empty);
        let blocks: Vec<Arc<Block>> = blocks.into_iter().map(Arc::new).collect();

        let at;
        let mut after: Option<String> = None;
        let list = self.doc.list_mut(&path).ok_or("bloc introuvable")?;
        if current.content().is_some_and(Vec::is_empty) && current.list.is_none() {
            list.remove(path.index);
            at = path.index;
        } else if p.offset == 0 {
            at = path.index;
            after = Some(current.id.clone());
        } else if p.offset >= len || current.content().is_none() {
            at = path.index + 1;
        } else {
            let mut head = current.clone();
            let mut tail = current.clone();
            tail.id = crate::id::new('b');
            if let Some(c) = head.content_mut() {
                inline::remove(c, p.offset, len);
            }
            if let Some(c) = tail.content_mut() {
                inline::remove(c, 0, p.offset);
            }
            after = Some(tail.id.clone());
            list[path.index] = Arc::new(head);
            list.insert(path.index + 1, Arc::new(tail));
            at = path.index + 1;
        }
        list.splice(at..at, blocks);
        let end = at + count;
        // Toujours un paragraphe après le dernier bloc, pour continuer à écrire.
        if after.is_none() {
            let last_is_text = list[end - 1].content().is_some();
            if !last_is_text && list.get(end).is_none_or(|b| b.content().is_none()) {
                list.insert(end, empty_paragraph("bodyText"));
            }
            after = list
                .get(end)
                .filter(|_| !last_is_text)
                .map(|b| b.id.clone());
        }
        let last = list[end - 1].clone();
        let target = if let Some(leaf) = first_leaf {
            Pos::new(&leaf, 0)
        } else if empty_first {
            Pos::new(&first_id, 0)
        } else if let Some(id) = after {
            Pos::new(&id, 0)
        } else {
            Pos::new(&last.id, block_len(&last))
        };
        self.selection = Selection::caret(target);
        Ok(())
    }

    pub fn insert_page_break(&mut self) -> EditResult {
        self.insert_blocks(vec![Block::new(BlockKind::Break {
            kind: "page".into(),
        })])
    }

    /// Saut de section (nouvelle page) : la suite du corps passe dans une section neuve.
    pub fn insert_section_break(&mut self) -> EditResult {
        self.split_paragraph()?;
        let p = self.selection.focus.clone();
        let path = self.doc.path(&p.block).ok_or("curseur perdu")?;
        let (Root::Body(i), true) = (&path.root, path.cells.is_empty()) else {
            return Err("pas de saut de section ici".into());
        };
        let i = *i;
        let old = &mut self.doc.sections[i];
        let rest = old.blocks.split_off(path.index);
        keep_one(&mut old.blocks);
        let new = Section {
            id: crate::id::new('s'),
            blocks: rest,
            ..old.clone()
        };
        self.doc.sections.insert(i + 1, new);
        Ok(())
    }

    /// Modifie la mise en page de la section du curseur, ou de toutes (`all`).
    pub fn set_page(&mut self, all: bool, change: impl Fn(&mut PageSetup)) -> EditResult {
        let current = self.section_index();
        for (i, s) in self.doc.sections.iter_mut().enumerate() {
            if all || i == current {
                change(&mut s.page);
                let (w, h) = s.page.size_pt();
                let m = s.page.margins;
                if m.iter().any(|x| !(0.0..=1000.0).contains(x))
                    || m[1] + m[3] > w - 36.0
                    || m[0] + m[2] > h - 36.0
                {
                    return Err("marges incompatibles avec la page".into());
                }
            }
        }
        Ok(())
    }

    /// Texte d'en-tête ou de pied : remplace le texte, garde les images (le logo).
    pub fn set_margin_text(&mut self, header: bool, content: Vec<Inline>) -> EditResult {
        let i = self.section_index();
        let s = &mut self.doc.sections[i];
        let slot = if header { &mut s.header } else { &mut s.footer };
        let style = if header { "header" } else { "footer" };
        let hf = slot.get_or_insert_with(HeaderFooter::default);
        let images: Vec<Inline> = hf
            .blocks
            .iter()
            .filter_map(|b| b.content())
            .flatten()
            .filter(|x| matches!(x, Inline::Image(_)))
            .cloned()
            .collect();
        let all = images.into_iter().chain(content).collect();
        hf.blocks = vec![Arc::new(Block::paragraph(style, all))];
        Ok(())
    }

    /// Met le curseur dans l'en-tête ou le pied (double clic sur la marge).
    pub fn edit_margin(&mut self, header: bool) -> EditResult {
        let i = self.section_index();
        let s = &mut self.doc.sections[i];
        let slot = if header { &mut s.header } else { &mut s.footer };
        let style = if header { "header" } else { "footer" };
        let hf = slot.get_or_insert_with(HeaderFooter::default);
        if hf.blocks.is_empty() {
            hf.blocks.push(empty_paragraph(style));
        }
        let last = &hf.blocks[hf.blocks.len() - 1];
        self.selection = Selection::caret(Pos::new(&last.id, block_len(last)));
        Ok(())
    }

    pub fn insert_footnote(&mut self, text: &str, end: bool) -> EditResult {
        let id = crate::id::new('f');
        self.insert_inline(vec![Inline::Note(id.clone())])?;
        let block = Block::paragraph("footnoteText", vec![Inline::text(text)]);
        let kind = if end { "end" } else { "foot" };
        self.doc
            .notes
            .insert(id, json!({"kind": kind, "blocks": [block.to_json()]}));
        Ok(())
    }

    pub fn add_comment(&mut self, text: &str, author: &str) -> EditResult<String> {
        let (a, b) = self.doc.ordered(&self.selection);
        let block = self.doc.block(&a.block).ok_or("curseur perdu")?;
        let quote: String = match block.content() {
            Some(c) => {
                let to = if a.block == b.block {
                    b.offset
                } else {
                    inline::len(c)
                };
                inline::plain(&inline::slice(c, a.offset, to))
            }
            None => String::new(),
        };
        let id = crate::id::new('c');
        let comment = json!({
            "id": id, "block": a.block, "quote": quote, "occurrence": 1, "author": author,
            "date": crate::format::now_iso(), "c": [text], "replies": [], "resolved": false,
        });
        let annotations = self
            .doc
            .annotations
            .get_or_insert_with(|| json!({"comments": []}));
        annotations["comments"]
            .as_array_mut()
            .ok_or("annotations illisibles")?
            .push(comment);
        Ok(id)
    }

    pub fn delete_comment(&mut self, id: &str) -> EditResult {
        let list = self
            .doc
            .annotations
            .as_mut()
            .and_then(|a| a.get_mut("comments"))
            .and_then(Value::as_array_mut)
            .ok_or("aucun commentaire")?;
        let before = list.len();
        list.retain(|c| c["id"] != id);
        (list.len() < before)
            .then_some(())
            .ok_or_else(|| "commentaire introuvable".into())
    }

    // ----- tableaux -----

    pub fn insert_table(&mut self, rows: usize, cols: usize) -> EditResult {
        if !(1..=200).contains(&rows) || !(1..=63).contains(&cols) {
            return Err("tableau de 1 à 200 lignes et 1 à 63 colonnes".into());
        }
        let width = self.doc.sections[self.section_index()].page.text_width();
        let table = Block::new(BlockKind::Table {
            cols: vec![(width / cols as f64 * 10.0).floor() / 10.0; cols],
            rows: (0..rows)
                .map(|_| Row {
                    header: false,
                    cells: (0..cols).map(|_| empty_cell()).collect(),
                    extra: Default::default(),
                })
                .collect(),
        });
        self.insert_blocks(vec![table])
    }

    fn in_table(&self) -> EditResult<InTable> {
        let path = self
            .doc
            .path(&self.selection.focus.block)
            .ok_or("curseur perdu")?;
        let &(index, row, cell) = path
            .cells
            .last()
            .ok_or("le curseur n’est pas dans un tableau")?;
        Ok(InTable {
            table: BlockPath {
                root: path.root,
                cells: path.cells[..path.cells.len() - 1].to_vec(),
                index,
            },
            row,
            cell,
        })
    }

    pub fn is_in_table(&self) -> bool {
        self.in_table().is_ok()
    }

    fn table_mut(&mut self, path: &BlockPath) -> EditResult<(&mut Vec<f64>, &mut Vec<Row>)> {
        let block = self
            .doc
            .list_mut(path)
            .and_then(|l| l.get_mut(path.index))
            .ok_or("tableau introuvable")?;
        match &mut Arc::make_mut(block).kind {
            BlockKind::Table { cols, rows } => Ok((cols, rows)),
            _ => Err("tableau introuvable".into()),
        }
    }

    fn caret_in_cell(&mut self, path: &BlockPath, row: usize, cell: usize) -> EditResult {
        let (_, rows) = self.table_mut(path)?;
        let row = &rows[row.min(rows.len() - 1)];
        let cell = &row.cells[cell.min(row.cells.len() - 1)];
        let id = cell.blocks.first().ok_or("case vide")?.id.clone();
        self.selection = Selection::caret(Pos::new(&id, 0));
        Ok(())
    }

    pub fn table_insert_row(&mut self, side: TableSide) -> EditResult {
        let at = self.in_table()?;
        let (cols, rows) = self.table_mut(&at.table)?;
        let n = cols.len();
        let index = at.row + usize::from(side == TableSide::After);
        let row = Row {
            header: false,
            cells: (0..n).map(|_| empty_cell()).collect(),
            extra: Default::default(),
        };
        rows.insert(index, row);
        self.caret_in_cell(&at.table, index, at.cell)
    }

    pub fn table_insert_column(&mut self, side: TableSide) -> EditResult {
        let at = self.in_table()?;
        let (cols, rows) = self.table_mut(&at.table)?;
        let index = at.cell + usize::from(side == TableSide::After);
        let total: f64 = cols.iter().sum();
        cols.insert(index.min(cols.len()), total / cols.len().max(1) as f64);
        let scale = total / cols.iter().sum::<f64>();
        cols.iter_mut().for_each(|c| *c *= scale);
        for row in rows.iter_mut() {
            row.cells.insert(index.min(row.cells.len()), empty_cell());
        }
        self.caret_in_cell(&at.table, at.row, index)
    }

    pub fn table_delete_row(&mut self) -> EditResult {
        let at = self.in_table()?;
        let (_, rows) = self.table_mut(&at.table)?;
        if rows.len() == 1 {
            return self.table_delete();
        }
        rows.remove(at.row);
        self.caret_in_cell(&at.table, at.row, at.cell)
    }

    pub fn table_delete_column(&mut self) -> EditResult {
        let at = self.in_table()?;
        let (cols, rows) = self.table_mut(&at.table)?;
        if cols.len() == 1 {
            return self.table_delete();
        }
        cols.remove(at.cell.min(cols.len() - 1));
        for row in rows.iter_mut() {
            if at.cell < row.cells.len() {
                row.cells.remove(at.cell);
            }
        }
        self.caret_in_cell(&at.table, at.row, at.cell)
    }

    pub fn table_delete(&mut self) -> EditResult {
        let at = self.in_table()?;
        let list = self.doc.list_mut(&at.table).ok_or("tableau introuvable")?;
        list.remove(at.table.index);
        keep_one(list);
        let next = &list[at.table.index.min(list.len() - 1)];
        let id = next.id.clone();
        self.selection = Selection::caret(self.doc.clamp(&Pos::new(&id, 0)));
        Ok(())
    }

    /// Modifie la case du curseur (fond, bordures).
    pub fn table_cell(&mut self, change: impl Fn(&mut Cell)) -> EditResult {
        let at = self.in_table()?;
        let (_, rows) = self.table_mut(&at.table)?;
        change(&mut rows[at.row].cells[at.cell]);
        Ok(())
    }

    pub fn table_toggle_header(&mut self) -> EditResult {
        let at = self.in_table()?;
        let (_, rows) = self.table_mut(&at.table)?;
        rows[0].header = !rows[0].header;
        Ok(())
    }

    /// Fusionne la case du curseur avec celle de droite.
    pub fn table_merge_right(&mut self) -> EditResult {
        let at = self.in_table()?;
        let (_, rows) = self.table_mut(&at.table)?;
        let cells = &mut rows[at.row].cells;
        if at.cell + 1 >= cells.len() {
            return Err("aucune case à droite".into());
        }
        let right = cells.remove(at.cell + 1);
        let left = &mut cells[at.cell];
        left.colspan += right.colspan;
        let empty = |b: &Arc<Block>| b.content().is_some_and(Vec::is_empty);
        left.blocks
            .extend(right.blocks.into_iter().filter(|b| !empty(b)));
        Ok(())
    }

    /// Case suivante ou précédente (Tab, Maj+Tab). Tab dans la dernière case ajoute une ligne.
    pub fn table_tab(&mut self, backward: bool) -> EditResult {
        let at = self.in_table()?;
        let (_, rows) = self.table_mut(&at.table)?;
        let flat: Vec<(usize, usize)> = rows
            .iter()
            .enumerate()
            .flat_map(|(r, row)| (0..row.cells.len()).map(move |c| (r, c)))
            .collect();
        let i = flat
            .iter()
            .position(|x| *x == (at.row, at.cell))
            .ok_or("case introuvable")?;
        let next = if backward {
            i.checked_sub(1).map(|i| flat[i])
        } else {
            flat.get(i + 1).copied()
        };
        match next {
            Some((r, c)) => self.caret_in_cell(&at.table, r, c),
            None if backward => Ok(()),
            None => {
                self.table_insert_row(TableSide::After)?;
                let at = self.in_table()?;
                self.caret_in_cell(&at.table, at.row, 0)
            }
        }
    }
}
