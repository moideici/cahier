//! Images : sélection, taille, rotation, rognage, habillage, déplacement.
//!
//! Une image sélectionnée est une sélection qui couvre elle seule : `0..1` pour un bloc image,
//! `n..n+1` pour une image en ligne.

use serde_json::{Map, Value, json};

use super::text::{empty_paragraph, keep_one};
use super::{EditResult, Editor};
use crate::inline::{self, Inline};
use crate::model::{Block, BlockKind, Image};
use crate::position::{Pos, Selection};

/// Habillages de Word.
pub const WRAPS: [&str; 5] = ["inline", "square", "topBottom", "behind", "front"];

/// Où est une image : le bloc, et sa position dans le paragraphe si elle est en ligne.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageRef {
    pub block: String,
    pub offset: Option<usize>,
}

impl ImageRef {
    pub fn selection(&self) -> Selection {
        let from = self.offset.unwrap_or(0);
        Selection {
            anchor: Pos::new(&self.block, from),
            focus: Pos::new(&self.block, from + 1),
        }
    }
}

fn inline_at(content: &[Inline], offset: usize) -> Option<&Image> {
    let mut at = 0;
    for x in content {
        if at == offset
            && let Inline::Image(img) = x
        {
            return Some(img);
        }
        at += x.len();
    }
    None
}

fn inline_at_mut(content: &mut [Inline], offset: usize) -> Option<&mut Image> {
    let mut at = 0;
    for x in content {
        let n = x.len();
        if at == offset
            && let Inline::Image(img) = x
        {
            return Some(img);
        }
        at += n;
    }
    None
}

/// Habillage d'une image, au sens de Word.
pub fn wrap_of(img: &Image) -> &str {
    img.float
        .as_ref()
        .and_then(|f| f["wrap"].as_str())
        .unwrap_or("inline")
}

fn number(props: &Map<String, Value>, key: &str, min: f64, max: f64) -> Option<f64> {
    let v = props.get(key)?.as_f64()?;
    v.is_finite()
        .then(|| (v.clamp(min, max) * 10.0).round() / 10.0)
}

/// Les réglages qui ne déplacent pas l'image d'un bloc à l'autre.
fn apply(img: &mut Image, props: &Map<String, Value>) -> EditResult {
    if let Some(v) = number(props, "width", 4.0, 4000.0) {
        img.width = v;
    }
    if let Some(v) = number(props, "height", 4.0, 4000.0) {
        img.height = v;
    }
    if let Some(v) = props.get("rot").and_then(Value::as_f64) {
        let v = (v.rem_euclid(360.0) * 10.0).round() / 10.0;
        if v == 0.0 || v >= 360.0 {
            img.extra.remove("rot");
        } else {
            img.extra.insert("rot".into(), json!(v));
        }
    }
    if let Some(v) = props.get("crop") {
        if v.is_null() {
            img.crop = None;
        } else {
            let c: Vec<f64> = v
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_f64)
                .map(|x| (x.clamp(0.0, 0.95) * 10000.0).round() / 10000.0)
                .collect();
            if c.len() != 4 || c[0] + c[2] > 0.98 || c[1] + c[3] > 0.98 {
                return Err("rognage : [gauche, haut, droite, bas], en fractions".into());
            }
            img.crop = c.iter().any(|x| *x > 0.0).then(|| json!(c));
        }
    }
    if let Some(v) = props.get("alt") {
        img.alt = v
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.chars().take(500).collect());
    }
    if let Some(v) = props.get("caption") {
        img.caption = v
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(|s| inline::to_json(&[Inline::text(s)]));
    }
    Ok(())
}

impl Editor {
    /// L'image en `block` (bloc image) ou en `block`, `offset` (image en ligne).
    pub fn image(&self, block: &str, offset: Option<usize>) -> Option<&Image> {
        let b = self.doc.block(block)?;
        match (&b.kind, offset) {
            (BlockKind::Image(img), None) => Some(img),
            (_, Some(n)) => inline_at(b.content()?, n),
            _ => None,
        }
    }

    /// L'image sélectionnée, seule.
    pub fn selected_image(&self) -> Option<ImageRef> {
        let (a, b) = (&self.selection.anchor, &self.selection.focus);
        if a.block != b.block || a.math.is_some() || b.math.is_some() {
            return None;
        }
        let (from, to) = (a.offset.min(b.offset), a.offset.max(b.offset));
        if to != from + 1 {
            return None;
        }
        let block = self.doc.block(&a.block)?;
        let offset = match &block.kind {
            BlockKind::Image(_) if from == 0 => None,
            _ => {
                inline_at(block.content()?, from)?;
                Some(from)
            }
        };
        Some(ImageRef {
            block: a.block.clone(),
            offset,
        })
    }

    fn image_mut(&mut self, block: &str, offset: Option<usize>) -> EditResult<&mut Image> {
        let b = self.block_mut(block)?;
        let found = match offset {
            None => match &mut b.kind {
                BlockKind::Image(img) => Some(img),
                _ => None,
            },
            Some(n) => b.content_mut().and_then(|c| inline_at_mut(c, n)),
        };
        found.ok_or_else(|| "aucune image ici".into())
    }

    fn select_ref(&mut self, r: &ImageRef) {
        self.selection = r.selection();
    }

    /// Change une image. Clés : `width`, `height`, `rot`, `crop`, `alt`, `caption`, `wrap`, `x`,
    /// `y`, `align`. Un habillage carré ou « haut et bas » donné à une image en ligne la sort
    /// dans son propre bloc, ancré avant le paragraphe.
    pub fn image_set(
        &mut self,
        block: &str,
        offset: Option<usize>,
        props: &Map<String, Value>,
    ) -> EditResult<ImageRef> {
        let text_width = self.doc.sections[self.section_index()].page.text_width();
        let mut here = ImageRef {
            block: block.into(),
            offset,
        };
        apply(self.image_mut(block, offset)?, props)?;
        let wrap = props.get("wrap").and_then(Value::as_str);
        if let Some(w) = wrap
            && !WRAPS.contains(&w)
        {
            return Err(format!("habillage inconnu : {w}"));
        }
        let (x, y) = (
            number(props, "x", -2000.0, 4000.0),
            number(props, "y", -2000.0, 4000.0),
        );
        if let (Some(w), Some(n)) = (wrap, offset) {
            let img = self.image_mut(block, offset)?;
            let anchored = img.float.as_ref().is_some_and(|f| !f["rel"].is_null())
                || img
                    .float
                    .as_ref()
                    .is_some_and(|f| matches!(f["wrap"].as_str(), Some("front" | "behind")));
            // Sortir du paragraphe, sauf pour passer devant ou derrière un objet déjà ancré.
            if w != "inline" && !(anchored && matches!(w, "front" | "behind")) {
                here = self.image_out(block, n)?;
            }
        }
        let align = props.get("align").and_then(Value::as_str);
        let page_left = self.doc.sections[0].page.margins[3];
        let is_block = here.offset.is_none();
        let block_align = if is_block {
            self.block_mut(&here.block)?.par.align.clone()
        } else {
            None
        };
        let img = self.image_mut(&here.block, here.offset)?;
        match wrap {
            Some("inline") => img.float = None,
            Some(w) => {
                let width = img.width;
                let f = img.float.get_or_insert_with(|| {
                    let x = match block_align.as_deref() {
                        Some("center") => (text_width - width) / 2.0,
                        Some("right") => text_width - width,
                        _ => 0.0,
                    };
                    json!({"x": (x.max(0.0) * 10.0).round() / 10.0, "y": 0.0, "rel": "column"})
                });
                f["wrap"] = w.into();
            }
            None => {}
        }
        let width = img.width;
        if let Some(f) = &mut img.float {
            if let Some(x) = x {
                f["x"] = json!(x);
            }
            if let Some(y) = y {
                f["y"] = json!(y);
            }
            if let Some(a) = align {
                let x = match a {
                    "center" => (text_width - width) / 2.0,
                    "right" => text_width - width,
                    _ => 0.0,
                };
                // Des coordonnées de page partent du bord de la feuille.
                let margin = if f["rel"].is_null() { page_left } else { 0.0 };
                f["x"] = json!(((x.max(0.0) + margin) * 10.0).round() / 10.0);
            }
        } else if let Some(a) = align {
            if !["left", "center", "right"].contains(&a) {
                return Err(format!("alignement inconnu : {a}"));
            }
            self.block_mut(&here.block)?.par.align = Some(a.into());
        }
        self.select_ref(&here);
        Ok(here)
    }

    /// Une image en ligne devient un bloc image, juste avant son paragraphe.
    fn image_out(&mut self, block: &str, offset: usize) -> EditResult<ImageRef> {
        let img = self
            .image(block, Some(offset))
            .cloned()
            .ok_or("aucune image ici")?;
        let path = self.doc.path(block).ok_or("bloc introuvable")?;
        let align = self.block_mut(block)?.par.align.clone();
        if let Some(c) = self.block_mut(block)?.content_mut() {
            inline::remove(c, offset, offset + 1);
        }
        let mut new = Block::new(BlockKind::Image(img));
        new.par.align = align;
        let id = new.id.clone();
        let list = self.doc.list_mut(&path).ok_or("bloc introuvable")?;
        list.insert(path.index, new.into());
        Ok(ImageRef {
            block: id,
            offset: None,
        })
    }

    /// Remplace les pixels d'une image ; le cadre garde sa largeur et prend les proportions de
    /// la nouvelle.
    pub fn image_replace(
        &mut self,
        block: &str,
        offset: Option<usize>,
        src: String,
        ratio: Option<f64>,
    ) -> EditResult {
        let img = self.image_mut(block, offset)?;
        img.src = src;
        if let Some(k) = ratio.filter(|k| k.is_finite() && *k > 0.0) {
            img.crop = None;
            img.height = (img.width * k * 10.0).round() / 10.0;
        }
        Ok(())
    }

    pub fn image_delete(&mut self, block: &str, offset: Option<usize>) -> EditResult {
        self.image(block, offset).ok_or("aucune image ici")?;
        if let Some(n) = offset {
            if let Some(c) = self.block_mut(block)?.content_mut() {
                inline::remove(c, n, n + 1);
            }
            self.selection = Selection::caret(Pos::new(block, n));
            return Ok(());
        }
        let path = self.doc.path(block).ok_or("bloc introuvable")?;
        let list = self.doc.list_mut(&path).ok_or("bloc introuvable")?;
        list.remove(path.index);
        keep_one(list);
        let next = match list.get(path.index) {
            Some(b) => Pos::new(&b.id, 0),
            None => {
                let b = &list[list.len() - 1];
                Pos::new(&b.id, crate::position::block_len(b))
            }
        };
        self.selection = Selection::caret(self.doc.clamp(&next));
        Ok(())
    }

    /// Déplace une image vers une position du texte. Pour un bloc image, une position en tête
    /// d'un bloc le pose devant lui.
    pub fn image_move(&mut self, block: &str, offset: Option<usize>, to: &Pos) -> EditResult {
        self.image(block, offset).ok_or("aucune image ici")?;
        let target = self.doc.block(&to.block).ok_or("destination introuvable")?;
        if to.block == block && offset.is_none() {
            return Ok(());
        }
        if to.math.is_some() {
            return Err("impossible dans une équation".into());
        }
        if let Some(n) = offset {
            if target.content().is_none() {
                return Err("impossible ici".into());
            }
            let img = self
                .image(block, offset)
                .cloned()
                .ok_or("aucune image ici")?;
            if let Some(c) = self.block_mut(block)?.content_mut() {
                inline::remove(c, n, n + 1);
            }
            let at = if to.block == block && to.offset > n {
                to.offset - 1
            } else {
                to.offset
            };
            let c = self
                .block_mut(&to.block)?
                .content_mut()
                .ok_or("impossible ici")?;
            let at = at.min(inline::len(c));
            inline::insert(c, at, vec![Inline::Image(Box::new(img))]);
            self.select_ref(&ImageRef {
                block: to.block.clone(),
                offset: Some(at),
            });
            return Ok(());
        }
        let path = self.doc.path(block).ok_or("bloc introuvable")?;
        let list = self.doc.list_mut(&path).ok_or("bloc introuvable")?;
        let moved = list.remove(path.index);
        keep_one(list);
        let to_path = self.doc.path(&to.block).ok_or("destination introuvable")?;
        let target = self.doc.block(&to.block).ok_or("destination introuvable")?;
        let len = crate::position::block_len(target);
        let split = target.content().is_some() && to.offset > 0 && to.offset < len;
        let mut index = to_path.index + usize::from(to.offset > 0 && !split);
        if split {
            let mut head = target.clone();
            let mut tail = target.clone();
            tail.id = crate::id::new('b');
            if let Some(c) = head.content_mut() {
                inline::remove(c, to.offset, len);
            }
            if let Some(c) = tail.content_mut() {
                inline::remove(c, 0, to.offset);
            }
            let list = self.doc.list_mut(&to_path).ok_or("bloc introuvable")?;
            list[to_path.index] = head.into();
            list.insert(to_path.index + 1, tail.into());
            index = to_path.index + 1;
        }
        let list = self.doc.list_mut(&to_path).ok_or("bloc introuvable")?;
        let id = moved.id.clone();
        list.insert(index, moved);
        // Toujours de quoi écrire après une image.
        if list.len() == index + 1 {
            list.push(empty_paragraph("bodyText"));
        }
        self.select_ref(&ImageRef {
            block: id,
            offset: None,
        });
        Ok(())
    }
}
