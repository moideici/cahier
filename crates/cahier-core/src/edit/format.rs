//! Mise en forme : caractères, paragraphes, styles, listes.

use std::sync::Arc;

use super::{EditResult, Editor};
use crate::inline::{self, Inline};
use crate::model::{Block, BlockKind, ListRef, Marks, ParProps};
use crate::position::{MathPos, block_len};
use crate::styles::Style;

/// Retrait d'un cran, comme Word (1,25 cm).
const INDENT_STEP: f64 = 35.4;

impl Editor {
    /// Paragraphes touchés par la sélection : identifiant et intervalle.
    pub(super) fn text_ranges(&self) -> Vec<(String, usize, usize)> {
        let (a, mut b) = self.doc.ordered(&self.selection);
        if b.math.is_some() {
            b.offset += 1;
        }
        let leaves = self.doc.leaves_of(&a.block);
        let i = leaves.iter().position(|x| x.id == a.block);
        let j = leaves.iter().position(|x| x.id == b.block);
        let (Some(i), Some(j)) = (i, j) else {
            return Vec::new();
        };
        (i..=j)
            .map(|k| {
                let from = if k == i { a.offset } else { 0 };
                let to = if k == j {
                    b.offset
                } else {
                    block_len(leaves[k])
                };
                (leaves[k].id.clone(), from, to)
            })
            .collect()
    }

    /// Marques effectives de tous les caractères sélectionnés (pour basculer gras, etc.).
    pub fn selection_marks(&self) -> Vec<Marks> {
        let styles = &self.doc.styles;
        if self.selection.is_caret() {
            let p = &self.selection.focus;
            let base = self
                .doc
                .block(&p.block)
                .map(|b| styles.resolve_par(b).1)
                .unwrap_or_default();
            return vec![styles.resolve_marks(&base, &self.caret_marks())];
        }
        let mut out = Vec::new();
        for (id, from, to) in self.text_ranges() {
            let Some(block) = self.doc.block(&id) else {
                continue;
            };
            let Some(content) = block.content() else {
                continue;
            };
            let base = styles.resolve_par(block).1;
            for x in inline::slice(content, from, to) {
                if let Inline::Text { marks, .. } = x {
                    out.push(styles.resolve_marks(&base, &marks));
                }
            }
        }
        out
    }

    /// Applique `change` aux marques de la sélection, ou du prochain caractère tapé.
    pub fn format_marks(&mut self, change: impl Fn(&mut Marks)) -> EditResult {
        if self.selection.is_caret() {
            let mut m = self.caret_marks();
            change(&mut m);
            self.pending = Some(m);
            return Ok(());
        }
        let (a, b) = self.doc.ordered(&self.selection);
        if a.block == b.block
            && a.offset == b.offset
            && let (Some(x), Some(y)) = (&a.math, &b.math)
        {
            return self.format_math(&a, x.clone(), y.clone(), &change);
        }
        for (id, from, to) in self.text_ranges() {
            let block = self.block_mut(&id)?;
            let Some(content) = block.content_mut() else {
                continue;
            };
            let i = inline::split_at(content, from);
            let j = inline::split_at(content, to);
            for x in &mut content[i..j] {
                if let Inline::Text { marks, .. } = x {
                    change(marks);
                }
            }
            inline::normalize(content);
        }
        Ok(())
    }

    fn format_math(
        &mut self,
        at: &crate::position::Pos,
        from: MathPos,
        to: MathPos,
        change: &impl Fn(&mut Marks),
    ) -> EditResult {
        if from.path != to.path {
            return Ok(());
        }
        let block = self.block_mut(&at.block)?;
        let root = crate::position::equation_mut(block, at.offset).ok_or("pas d’équation ici")?;
        let seq = from.seq_mut(root).ok_or("position perdue")?;
        let (a, b) = (from.offset.min(to.offset), from.offset.max(to.offset));
        let mut items = seq.remove(a, b);
        for item in &mut items {
            if let crate::math::MathItem::Run { marks, .. } = item {
                let value = serde_json::Value::Object(marks.clone());
                let mut m: Marks = serde_json::from_value(value).unwrap_or_default();
                change(&mut m);
                if let Ok(serde_json::Value::Object(o)) = serde_json::to_value(m) {
                    *marks = o;
                }
            }
        }
        seq.insert(a, items);
        Ok(())
    }

    /// Effacer toute la mise en forme : marques directes et surcharges de paragraphe.
    pub fn clear_formatting(&mut self) -> EditResult {
        let caret = self.selection.is_caret();
        if caret {
            self.pending = Some(Marks::default());
        } else {
            self.format_marks(|m| {
                *m = Marks {
                    link: m.link.take(),
                    ..Default::default()
                }
            })?;
        }
        self.for_paragraphs(|b| b.par = ParProps::default())
    }

    /// Applique `change` à chaque bloc feuille touché par la sélection.
    pub fn for_paragraphs(&mut self, change: impl Fn(&mut Block)) -> EditResult {
        for (id, ..) in self.text_ranges() {
            change(self.block_mut(&id)?);
        }
        Ok(())
    }

    pub fn indent(&mut self, delta: i32) -> EditResult {
        self.for_paragraphs(|b| match &mut b.list {
            Some(l) => l.level = (i32::from(l.level) + delta).clamp(0, 8) as u8,
            None => {
                let now = b.par.indent_left.unwrap_or(0.0);
                b.par.indent_left = Some((now + f64::from(delta) * INDENT_STEP).clamp(0.0, 400.0));
            }
        })
    }

    /// Bouton puces ou numéros : bascule la liste `list` (`bullet`, `number`, `letter`).
    pub fn toggle_list(&mut self, list: &str) -> EditResult {
        if !self.doc.styles.lists.contains_key(list) {
            return Err(format!("liste inconnue : {list}"));
        }
        let style = self
            .doc
            .styles
            .styles
            .iter()
            .find(|(_, s)| s.list.as_deref() == Some(list))
            .map(|(id, _)| id.clone());
        let all = self.text_ranges().iter().all(|(id, ..)| {
            self.doc
                .block(id)
                .is_some_and(|b| b.list.as_ref().is_some_and(|l| l.id == list))
        });
        let list_styles: Vec<String> = self
            .doc
            .styles
            .styles
            .iter()
            .filter(|(_, s)| s.list.is_some())
            .map(|(id, _)| id.clone())
            .collect();
        self.for_paragraphs(|b| {
            if !matches!(b.kind, BlockKind::Paragraph { .. }) {
                return;
            }
            // Seuls le corps et les listes changent de style : un encadré garde le sien.
            let plain = b
                .style
                .as_ref()
                .is_none_or(|s| s == "normal" || s == "bodyText" || list_styles.contains(s));
            if all {
                b.list = None;
                if plain {
                    b.style = Some("bodyText".into());
                }
            } else {
                b.list = Some(ListRef {
                    id: list.into(),
                    level: b.list.as_ref().map_or(0, |l| l.level),
                    restart: None,
                });
                if plain && let Some(s) = &style {
                    b.style = Some(s.clone());
                }
            }
        })
    }

    /// Applique un style de paragraphe ou de caractères (identifiant ou nom Word).
    pub fn apply_style(&mut self, name: &str) -> EditResult {
        let id = self
            .doc
            .styles
            .find(name)
            .ok_or_else(|| format!("style inconnu : {name}"))?
            .to_string();
        let style: Style = self.doc.styles.styles[&id].clone();
        if style.kind == "character" {
            return self.format_marks(|m| m.style = Some(id.clone()));
        }
        self.pending = None;
        self.for_paragraphs(|b| {
            if matches!(b.kind, BlockKind::Paragraph { .. }) {
                b.style = Some(id.clone());
                b.par = ParProps::default();
                b.list = style.list.clone().map(|l| ListRef {
                    id: l,
                    level: 0,
                    restart: None,
                });
            }
        })
    }

    /// Crée ou redéfinit un style du document.
    pub fn define_style(&mut self, id: &str, style: Style) -> EditResult {
        if id.is_empty() || id.len() > 64 {
            return Err("identifiant de style invalide".into());
        }
        self.doc.styles.styles.insert(id.into(), style);
        Ok(())
    }

    /// Trie les paragraphes sélectionnés (bouton « Trier »).
    pub fn sort_paragraphs(&mut self, descending: bool) -> EditResult {
        let ids: Vec<String> = self.text_ranges().into_iter().map(|r| r.0).collect();
        let Some(first) = ids.first().and_then(|i| self.doc.path(i)) else {
            return Ok(());
        };
        let list = self.doc.list_mut(&first).ok_or("bloc introuvable")?;
        let end = first.index + ids.len();
        if end > list.len()
            || ids
                .iter()
                .zip(&list[first.index..end])
                .any(|(i, b)| *i != b.id)
        {
            return Err("le tri porte sur des paragraphes d’une même zone".into());
        }
        let key = |b: &Arc<Block>| {
            b.content()
                .map(|c| inline::plain(c).to_lowercase())
                .unwrap_or_default()
        };
        list[first.index..end].sort_by_key(key);
        if descending {
            list[first.index..end].reverse();
        }
        self.select_all_of(&first, end);
        Ok(())
    }

    fn select_all_of(&mut self, first: &crate::position::BlockPath, end: usize) {
        if let Some(list) = self.doc.list(first) {
            let (a, b) = (&list[first.index], &list[end - 1]);
            self.selection = crate::position::Selection {
                anchor: crate::position::Pos::new(&a.id, 0),
                focus: crate::position::Pos::new(&b.id, block_len(b)),
            };
        }
    }
}
