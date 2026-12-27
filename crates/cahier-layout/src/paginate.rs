//! Des bandes aux pages : colonnes, sauts, lignes solidaires, notes, en-têtes et pieds.

use std::collections::HashMap;
use std::sync::Arc;

use cahier_core::model::{Blocks, HEADER_DISTANCE, HeaderFooter};
use cahier_core::{Block, Inline, Marks, Section};

use crate::flow::{Ctx, Flow};
use crate::query::{LineBox, Zone};
use crate::strip::{Strip, draw_column, gap, stack};
use crate::{DisplayItem, Page};

/// Filet des notes et espace autour.
const NOTE_RULE: f32 = 12.0;

struct Geometry {
    width: f32,
    height: f32,
    left: f32,
    top: f32,
    bottom: f32,
    column: f32,
    gap: f32,
    columns: usize,
}

/// Page en cours de remplissage.
struct Building {
    page: Page,
    column: usize,
    y: f32,
    placed: Vec<(Strip, f32)>,
    under: Vec<DisplayItem>,
    over: Vec<DisplayItem>,
    notes: Vec<Vec<(Strip, f32)>>,
    note_height: f32,
    lines: Vec<LineBox>,
}

impl Building {
    fn new(g: &Geometry, section: usize, background: crate::Color) -> Building {
        Building {
            page: Page {
                width: g.width,
                height: g.height,
                section,
                background,
                ..Default::default()
            },
            column: 0,
            y: g.top,
            placed: Vec::new(),
            under: Vec::new(),
            over: Vec::new(),
            notes: Vec::new(),
            note_height: 0.0,
            lines: Vec::new(),
        }
    }

    fn end_column(&mut self, g: &Geometry) {
        let x = g.left + self.column as f32 * (g.column + g.gap);
        let placed = std::mem::take(&mut self.placed);
        draw_column(&placed, x, &mut self.page.items, &mut self.lines);
        for (s, _) in placed {
            for (item, behind) in s.floats {
                if behind {
                    self.under.push(item);
                } else {
                    self.over.push(item);
                }
            }
        }
    }

    fn finish(mut self, g: &Geometry, number: usize, lines: &mut Vec<LineBox>) -> Page {
        self.end_column(g);
        if !self.notes.is_empty() {
            let mut y = g.bottom - self.note_height + NOTE_RULE;
            self.page.items.push(DisplayItem::Line {
                from: (g.left, y - NOTE_RULE / 2.0),
                to: (g.left + 144.0, y - NOTE_RULE / 2.0),
                width: 0.5,
                color: [0x11, 0x16, 0x1F, 255],
                dash: None,
            });
            for note in std::mem::take(&mut self.notes) {
                let shifted: Vec<(Strip, f32)> =
                    note.into_iter().map(|(s, at)| (s, at + y)).collect();
                y = shifted.last().map_or(y, |(s, at)| at + s.height);
                draw_column(&shifted, g.left, &mut self.page.items, &mut self.lines);
            }
        }
        let mut items = self.under;
        items.append(&mut self.page.items);
        items.append(&mut self.over);
        self.page.items = items;
        for mut l in self.lines {
            l.page = number;
            lines.push(l);
        }
        self.page
    }
}

fn variant(hf: &HeaderFooter, name: &str) -> Option<Blocks> {
    let blocks = hf.extra.get(name)?.get("blocks")?.clone();
    let blocks: Vec<Block> = serde_json::from_value(blocks).ok()?;
    Some(blocks.into_iter().map(Arc::new).collect())
}

/// En-tête ou pied d'une page donnée : hauteur et bandes.
fn margin(
    flow: &mut Flow,
    hf: Option<&HeaderFooter>,
    zone: Zone,
    ctx: Ctx,
    first: bool,
) -> (f32, Vec<(Strip, f32)>) {
    let Some(hf) = hf else {
        return (0.0, Vec::new());
    };
    let special = if first {
        variant(hf, "first")
    } else if ctx.page.is_multiple_of(2) {
        variant(hf, "even")
    } else {
        None
    };
    let strips = match &special {
        Some(blocks) => flow.blocks(
            blocks,
            Ctx {
                zone: Zone::Frozen,
                ..ctx
            },
        ),
        None => flow.blocks(&hf.blocks, Ctx { zone, ..ctx }),
    };
    stack(strips, 0.0)
}

/// Notes de bas de page, mises en page à la demande.
fn note(flow: &mut Flow, id: &str, ctx: Ctx) -> Option<Vec<Strip>> {
    let value = flow.doc.notes.get(id)?;
    if value["kind"] == "end" && ctx.zone != Zone::Frozen {
        return None;
    }
    let blocks: Vec<Block> = serde_json::from_value(value["blocks"].clone()).ok()?;
    let label = flow.numbers.notes.get(id)?.clone();
    let blocks: Blocks = blocks
        .into_iter()
        .enumerate()
        .map(|(i, mut b)| {
            if i == 0
                && let Some(c) = b.content_mut()
            {
                let sup = Marks {
                    va: Some("sup".into()),
                    ..Default::default()
                };
                c.insert(0, Inline::styled(label.clone(), sup));
                c.insert(1, Inline::text(" "));
            }
            Arc::new(b)
        })
        .collect();
    let ctx = Ctx {
        zone: Zone::Frozen,
        ..ctx
    };
    let out = flow.blocks(&blocks, ctx);
    for b in &blocks {
        flow.cache.remove(&(Arc::as_ptr(b) as usize));
    }
    Some(out)
}

fn geometry(flow: &mut Flow, s: &Section, ctx: Ctx) -> Geometry {
    let (width, height) = s.page.size_pt();
    let (width, height) = (
        (width as f32).clamp(72.0, 4000.0),
        (height as f32).clamp(72.0, 4000.0),
    );
    let m = s.page.margins.map(|x| x as f32);
    let text = (width - m[1] - m[3]).max(36.0);
    let columns = s.page.columns.as_ref();
    let count = columns.map_or(1, |c| usize::from(c.count.clamp(1, 8)));
    let between = columns.map_or(0.0, |c| (c.gap as f32).clamp(0.0, 144.0));
    let column = ((text - between * (count - 1) as f32) / count as f32).max(36.0);
    let ctx = Ctx { width: text, ..ctx };
    let head = margin(flow, s.header.as_ref(), Zone::Frozen, ctx, false).0;
    let foot = margin(flow, s.footer.as_ref(), Zone::Frozen, ctx, false).0;
    let hd = s.page.header_distance.unwrap_or(HEADER_DISTANCE) as f32;
    let fd = s.page.footer_distance.unwrap_or(HEADER_DISTANCE) as f32;
    let top = if head > 0.0 {
        m[0].max(hd + head)
    } else {
        m[0]
    };
    let bottom = height
        - if foot > 0.0 {
            m[2].max(fd + foot)
        } else {
            m[2]
        };
    Geometry {
        width,
        height,
        left: m[3],
        top,
        bottom: bottom.max(top + 36.0),
        column,
        gap: between,
        columns: count,
    }
}

/// Toutes les pages du document. `total` : nombre de pages supposé pour le champ « pages ».
pub fn paginate(
    flow: &mut Flow,
    total: usize,
    background: crate::Color,
    lines: &mut Vec<LineBox>,
) -> Vec<Page> {
    let doc = flow.doc;
    let mut pages: Vec<Page> = Vec::new();
    let mut geometries: Vec<Geometry> = Vec::new();
    for (index, section) in doc.sections.iter().enumerate() {
        let base = Ctx {
            width: 0.0,
            zone: Zone::Body,
            page: pages.len() + 1,
            pages: total,
            in_cell: false,
            force: None,
            height: 700.0,
            depth: 0,
            wrap: None,
        };
        let g = geometry(flow, section, base);
        let ctx = Ctx {
            width: g.column,
            height: g.bottom - g.top,
            ..base
        };
        let mut strips = flow.blocks(&section.blocks, ctx);
        if index + 1 == doc.sections.len() {
            // Notes de fin, à la suite du texte.
            let ids = flow.numbers.endnotes.clone();
            for (i, id) in ids.iter().enumerate() {
                let frozen = Ctx {
                    zone: Zone::Frozen,
                    ..ctx
                };
                let mut n = note(flow, id, frozen).unwrap_or_default();
                if i == 0
                    && let Some(s) = n.first_mut()
                {
                    s.before += 18.0;
                    s.items.push(DisplayItem::Line {
                        from: (0.0, -8.0),
                        to: (144.0, -8.0),
                        width: 0.5,
                        color: [0x11, 0x16, 0x1F, 255],
                        dash: None,
                    });
                }
                strips.extend(n);
            }
        }

        let mut notes: HashMap<String, (f32, Vec<(Strip, f32)>)> = HashMap::new();
        for id in strips.iter().flat_map(|s| &s.notes) {
            let wide = Ctx {
                width: g.width - 2.0 * g.left,
                ..ctx
            };
            if let Some(n) = note(flow, id, wide) {
                notes.insert(id.clone(), stack(n, 0.0));
            }
        }

        let mut b = Building::new(&g, index, background);
        // Vrai après un saut automatique : l'espace avant disparaît en haut de page.
        let mut automatic = false;
        let mut i = 0;
        while i < strips.len() {
            let mut end = i + 1;
            while end < strips.len()
                && strips[end - 1].glue
                && strips[end - 1].break_after.is_none()
            {
                end += 1;
            }
            if strips[i].page_break_before && (!b.placed.is_empty() || b.column > 0) {
                pages.push(b.finish(&g, pages.len(), lines));
                geometries.push(Geometry { ..g });
                b = Building::new(&g, index, background);
                // Comme Word : pas d'espace avant en tête d'une page ouverte par le paragraphe.
                automatic = true;
            }
            // Hauteur du groupe solidaire, notes comprises.
            let mut need = 0.0;
            let mut note_need = 0.0;
            for k in i..end {
                let s = &strips[k];
                if k > i {
                    need += gap(&strips[k - 1], s);
                }
                need += s.height;
                for id in &s.notes {
                    note_need += notes.get(id).map_or(0.0, |n| n.0);
                }
            }
            if note_need > 0.0 && b.notes.is_empty() {
                note_need += NOTE_RULE;
            }
            need += strips[end - 1].pad_bottom();
            need -= strips[end - 1].hang;
            let before = match b.placed.last() {
                Some((p, _)) => gap(p, &strips[i]),
                None if automatic => strips[i].pad_top(),
                None => strips[i].before,
            };
            let room = g.bottom - b.note_height - note_need - b.y;
            if before + need > room + 0.01 && !b.placed.is_empty() {
                if before + need <= g.bottom - g.top + 0.01
                    || before + strips[i].height - strips[i].hang > room
                {
                    // Page ou colonne suivante, puis on recommence ce groupe.
                    if b.column + 1 < g.columns {
                        b.end_column(&g);
                        b.column += 1;
                        b.y = g.top;
                    } else {
                        pages.push(b.finish(&g, pages.len(), lines));
                        geometries.push(Geometry { ..g });
                        b = Building::new(&g, index, background);
                    }
                    automatic = true;
                    if let Some(head) = strips[i].repeat.clone() {
                        let h = head.height;
                        b.placed.push(((*head).clone(), b.y));
                        b.y += h;
                    }
                    continue;
                }
                // Groupe plus haut qu'une page : coupé quand même.
                end = i + 1;
            }
            // Un groupe plus haut que la page se pose bande par bande.
            if before + need > room + 0.01 {
                end = i + 1;
            }
            b.y += before;
            for k in i..end {
                if k > i {
                    b.y += gap(&strips[k - 1], &strips[k]);
                }
                let s = strips[k].clone();
                for id in &s.notes {
                    if let Some((h, n)) = notes.remove(id) {
                        if b.notes.is_empty() {
                            b.note_height += NOTE_RULE;
                        }
                        b.note_height += h;
                        b.notes.push(n);
                    }
                }
                let (h, brk) = (s.height, s.break_after);
                b.placed.push((s, b.y));
                b.y += h;
                match brk {
                    Some("column") if b.column + 1 < g.columns => {
                        b.end_column(&g);
                        b.column += 1;
                        b.y = g.top;
                        automatic = false;
                    }
                    Some(_) => {
                        pages.push(b.finish(&g, pages.len(), lines));
                        geometries.push(Geometry { ..g });
                        b = Building::new(&g, index, background);
                        automatic = false;
                    }
                    None => {}
                }
            }
            i = end;
        }
        pages.push(b.finish(&g, pages.len(), lines));
        geometries.push(g);
    }

    // En-têtes et pieds, page par page : le numéro est alors connu.
    let count = pages.len();
    let mut previous = usize::MAX;
    for (number, (page, g)) in pages.iter_mut().zip(&geometries).enumerate() {
        let section = &doc.sections[page.section];
        let first = previous != page.section;
        previous = page.section;
        let ctx = Ctx {
            width: g.width - g.left - section.page.margins[1] as f32,
            zone: Zone::Body,
            page: number + 1,
            pages: count,
            in_cell: false,
            force: None,
            height: g.height,
            depth: 0,
            wrap: None,
        };
        let hd = section.page.header_distance.unwrap_or(HEADER_DISTANCE) as f32;
        let fd = section.page.footer_distance.unwrap_or(HEADER_DISTANCE) as f32;
        if flow.dim_body {
            page.items.iter_mut().for_each(DisplayItem::fade);
        }
        let zones = [
            (section.header.as_ref(), Zone::Header(page.section), true),
            (section.footer.as_ref(), Zone::Footer(page.section), false),
        ];
        for (hf, zone, is_header) in zones {
            let (height, placed) = margin(flow, hf, zone, ctx, first);
            let top = if is_header {
                hd
            } else {
                g.height - fd - height
            };
            let placed: Vec<(Strip, f32)> = placed.into_iter().map(|(s, y)| (s, y + top)).collect();
            let mut items = Vec::new();
            let mut found = Vec::new();
            draw_column(&placed, g.left, &mut items, &mut found);
            for (s, _) in &placed {
                for (item, behind) in &s.floats {
                    if *behind {
                        page.items.insert(0, item.clone());
                    } else {
                        items.push(item.clone());
                    }
                }
            }
            page.items.extend(items);
            for mut l in found {
                l.page = number;
                lines.push(l);
            }
        }
        page.body = (g.top, g.bottom);
    }
    pages
}
