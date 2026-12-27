//! Tableaux : fusions, trames, bordures, marges des cases, mises en forme de style.

use std::collections::BTreeMap;
use std::sync::Arc;

use cahier_core::model::{Border, Borders, Cell, Row};
use cahier_core::{Block, BlockKind, Marks, ParProps};
use serde_json::json;

use crate::body::{Context, Parser};
use crate::props::{self, tw};
use crate::styles::{TableStyle, borders, margins, merge_par, valign};
use crate::xml::{Node, NodeExt, number};

type Sides = BTreeMap<String, Option<Border>>;

/// Case lue avant d'être placée : colonne, largeur en colonnes, fusion verticale.
struct Raw<'a, 'i> {
    node: Option<Node<'a, 'i>>,
    column: usize,
    span: usize,
    continued: bool,
}

struct RawRow<'a, 'i> {
    cells: Vec<Raw<'a, 'i>>,
    header: bool,
    height: Option<(bool, f64)>,
    borders: Sides,
}

fn unwrap<'a, 'i>(node: Node<'a, 'i>, wanted: &str, out: &mut Vec<Node<'a, 'i>>) {
    for c in node.elements() {
        match c.name() {
            n if n == wanted => out.push(c),
            "sdt" => {
                if let Some(x) = c.child("sdtContent") {
                    unwrap(x, wanted, out);
                }
            }
            "customXml" | "ins" | "moveTo" | "smartTag" => unwrap(c, wanted, out),
            _ => {}
        }
    }
}

impl Parser<'_> {
    /// Réglages d'un style de tableau, hérités compris.
    fn table_style(&self, id: Option<&str>) -> (TableStyle, ParProps, Marks) {
        let mut t = TableStyle {
            row_band: 1,
            ..Default::default()
        };
        let (mut par, mut marks) = (ParProps::default(), Marks::default());
        for s in self.styles.chain(id) {
            merge_par(&mut par, &s.par);
            marks.overlay(&s.marks);
            t.borders.extend(s.table.borders.clone());
            for (a, b) in t.margins.iter_mut().zip(s.table.margins) {
                *a = b.or(*a);
            }
            t.fill = s.table.fill.clone().or(t.fill);
            t.valign = s.table.valign.clone().or(t.valign);
            if s.table.row_band > 0 {
                t.row_band = s.table.row_band;
            }
            t.zones.extend(s.table.zones.clone());
        }
        (t, par, marks)
    }

    /// Word n'applique pas l'espacement automatique aux bords d'une case.
    fn trim_auto_spacing(&self, blocks: &mut [Arc<Block>]) {
        let sheet = &self.map.sheet;
        let auto = Some(crate::styles::AUTO_SPACE);
        if let Some(first) = blocks.first_mut()
            && sheet.resolve_par(first).0.space_before == auto
        {
            Arc::make_mut(first).par.space_before = Some(0.0);
        }
        if let Some(last) = blocks.last_mut()
            && sheet.resolve_par(last).0.space_after == auto
        {
            Arc::make_mut(last).par.space_after = Some(0.0);
        }
    }

    pub fn table(&mut self, node: Node, context: &Context) -> Option<Block> {
        let pr = node.child("tblPr");
        let style_id = pr
            .and_then(|p| p.val("tblStyle"))
            .map(str::to_string)
            .or_else(|| self.styles.default_table.clone());
        let (style, style_par, style_marks) = self.table_style(style_id.as_deref());

        let mut direct: Sides = style.borders.clone();
        let mut cell_margins = [Some(0.0), Some(5.4), Some(0.0), Some(5.4)];
        for (a, b) in cell_margins.iter_mut().zip(style.margins) {
            *a = b.or(*a);
        }
        if let Some(p) = pr {
            if let Some(b) = p.child("tblBorders") {
                direct.extend(borders(b, self.report));
            }
            if let Some(m) = p.child("tblCellMar") {
                for (a, b) in cell_margins.iter_mut().zip(margins(m)) {
                    *a = b.or(*a);
                }
            }
            if p.child("tblpPr").is_some() {
                self.report
                    .add("tableau flottant replacé dans le texte".into());
            }
        }
        let table_fill = pr
            .and_then(|p| p.child("shd"))
            .and_then(props::fill)
            .or(style.fill.clone());
        let look = pr.and_then(|p| p.child("tblLook"));
        let flag = |name: &str, bit: u32, default: bool| {
            look.map_or(default, |l| match l.at(name) {
                Some(v) => matches!(v, "1" | "true" | "on"),
                None => l
                    .at("val")
                    .and_then(|v| u32::from_str_radix(v, 16).ok())
                    .map_or(default, |v| v & bit != 0),
            })
        };
        let first_row = flag("firstRow", 0x20, true);
        let last_row = flag("lastRow", 0x40, false);
        let first_col = flag("firstColumn", 0x80, true);
        let last_col = flag("lastColumn", 0x100, false);
        let band_rows = !flag("noHBand", 0x200, false);

        let mut cols: Vec<f64> = node
            .child("tblGrid")
            .map(|g| {
                g.elements()
                    .into_iter()
                    .filter(|c| c.name() == "gridCol")
                    .map(|c| c.at("w").and_then(tw).unwrap_or(0.0))
                    .collect()
            })
            .unwrap_or_default();

        let mut trs = Vec::new();
        unwrap(node, "tr", &mut trs);
        let mut rows: Vec<RawRow> = Vec::new();
        for tr in trs {
            let trpr = tr.child("trPr");
            // Ligne supprimée en suivi des modifications.
            if trpr.is_some_and(|p| p.child("del").is_some()) {
                continue;
            }
            let number_of = |name: &str| {
                trpr.and_then(|p| p.val(name))
                    .and_then(number)
                    .map_or(0, |v| v.clamp(0.0, 62.0) as usize)
            };
            let mut column = 0;
            let mut cells = Vec::new();
            let before = number_of("gridBefore");
            if before > 0 {
                cells.push(Raw {
                    node: None,
                    column,
                    span: before,
                    continued: false,
                });
                column += before;
            }
            let mut tcs = Vec::new();
            unwrap(tr, "tc", &mut tcs);
            for tc in tcs {
                let tcpr = tc.child("tcPr");
                let span = tcpr
                    .and_then(|p| p.val("gridSpan"))
                    .and_then(number)
                    .map_or(1, |v| v.clamp(1.0, 63.0) as usize);
                let continued = tcpr
                    .and_then(|p| p.child("vMerge"))
                    .is_some_and(|v| v.at("val") != Some("restart"));
                cells.push(Raw {
                    node: Some(tc),
                    column,
                    span,
                    continued,
                });
                column += span;
                if column >= 63 {
                    break;
                }
            }
            let after = number_of("gridAfter");
            if after > 0 {
                cells.push(Raw {
                    node: None,
                    column,
                    span: after,
                    continued: false,
                });
            }
            let height = trpr.and_then(|p| p.child("trHeight")).and_then(|h| {
                let v = h.at("val").and_then(tw)?;
                (v > 0.0).then_some((h.at("hRule") == Some("exact"), v.min(2000.0)))
            });
            let own = tr
                .child("tblPrEx")
                .and_then(|p| p.child("tblBorders"))
                .map(|b| borders(b, self.report))
                .unwrap_or_default();
            rows.push(RawRow {
                cells,
                header: trpr.and_then(|p| p.toggle("tblHeader")) == Some(true),
                height,
                borders: own,
            });
        }
        if rows.is_empty() {
            return None;
        }
        let count = rows
            .iter()
            .flat_map(|r| r.cells.iter().map(|c| c.column + c.span))
            .max()
            .unwrap_or(1)
            .clamp(1, 63);
        cols.resize(count, 0.0);
        // Largeurs absentes de la grille : partage de la colonne de texte.
        if cols.iter().any(|w| *w <= 0.0) {
            let share = context.page.text_width() / count as f64;
            cols.iter_mut()
                .filter(|w| **w <= 0.0)
                .for_each(|w| *w = share);
        }

        let total_rows = rows.len();
        let mut out: Vec<Row> = Vec::with_capacity(total_rows);
        for r in 0..total_rows {
            let mut cells = Vec::new();
            for k in 0..rows[r].cells.len() {
                let raw = &rows[r].cells[k];
                let (column, span, tc) = (raw.column, raw.span, raw.node);
                if raw.continued {
                    continue;
                }
                let mut down = 1;
                while r + down < total_rows
                    && rows[r + down]
                        .cells
                        .iter()
                        .any(|c| c.continued && c.column == column)
                {
                    down += 1;
                }
                let (top, bottom) = (r == 0, r + down >= total_rows);
                let (left, right) = (column == 0, column + span >= count);

                // Zones du style qui touchent cette case, de la plus large à la plus précise.
                let mut zones: Vec<&str> = vec!["wholeTable"];
                if band_rows && !(first_row && top) && !(last_row && bottom) {
                    let index = r - usize::from(first_row);
                    zones.push(if (index / style.row_band.max(1)) % 2 == 0 {
                        "band1Horz"
                    } else {
                        "band2Horz"
                    });
                }
                if first_col && left {
                    zones.push("firstCol");
                }
                if last_col && right {
                    zones.push("lastCol");
                }
                if last_row && bottom {
                    zones.push("lastRow");
                }
                if first_row && top {
                    zones.push("firstRow");
                }
                let mut under_par = style_par.clone();
                let mut under_marks = style_marks.clone();
                let mut fill = table_fill.clone();
                let mut v = style.valign.clone();
                let mut edges = direct.clone();
                edges.extend(rows[r].borders.clone());
                let pick = |edges: &Sides, outer: bool, a: &str, b: &str| {
                    edges
                        .get(if outer { a } else { b })
                        .cloned()
                        .unwrap_or(None)
                };
                let mut sides = [
                    pick(&edges, top, "top", "insideH"),
                    pick(&edges, right, "right", "insideV"),
                    pick(&edges, bottom, "bottom", "insideH"),
                    pick(&edges, left, "left", "insideV"),
                ];
                const NAMES: [&str; 4] = ["top", "right", "bottom", "left"];
                for name in zones {
                    let Some(z) = style.zones.get(name) else {
                        continue;
                    };
                    merge_par(&mut under_par, &z.par);
                    under_marks.overlay(&z.marks);
                    fill = z.fill.clone().or(fill);
                    v = z.valign.clone().or(v);
                    for (side, name) in sides.iter_mut().zip(NAMES) {
                        if let Some(b) = z.borders.get(name) {
                            side.clone_from(b);
                        }
                    }
                }
                let tcpr = tc.and_then(|t| t.child("tcPr"));
                let mut margin = cell_margins;
                if let Some(p) = tcpr {
                    if let Some(shd) = p.child("shd") {
                        fill = props::fill(shd);
                    }
                    v = valign(p).or(v);
                    if let Some(m) = p.child("tcMar") {
                        for (a, b) in margin.iter_mut().zip(margins(m)) {
                            *a = b.or(*a);
                        }
                    }
                    if let Some(b) = p.child("tcBorders") {
                        let own = borders(b, self.report);
                        for (side, name) in sides.iter_mut().zip(NAMES) {
                            if let Some(x) = own.get(name) {
                                side.clone_from(x);
                            }
                        }
                        if own.contains_key("tl2br") || own.contains_key("tr2bl") {
                            self.report.add("diagonale de case non reprise".into());
                        }
                    }
                    if p.child("textDirection").is_some() {
                        self.report.add("texte vertical rendu horizontal".into());
                    }
                }
                if tc.is_none() {
                    sides = [None, None, None, None];
                    fill = None;
                }
                // Une case seulement « nil » ne doit pas effacer le trait de sa voisine : chacune
                // dessine les siens.
                for side in sides.iter_mut().flatten() {
                    side.space = None;
                }
                let [t, rt, b, l] = sides;
                let inner = Context {
                    under: Some(Arc::new((under_par, under_marks))),
                    boxed: true,
                    depth: context.depth + 1,
                    ..context.clone()
                };
                let mut blocks = tc.map_or_else(Vec::new, |tc| self.container(tc, &inner));
                if self.styles.uses_auto_spacing() {
                    self.trim_auto_spacing(&mut blocks);
                }
                let mut extra = cahier_core::model::Extra::new();
                extra.insert(
                    "margins".into(),
                    json!(margin.map(|m| m.unwrap_or(0.0).clamp(0.0, 100.0))),
                );
                if let Some(v) = v.filter(|v| v == "center" || v == "bottom") {
                    extra.insert("valign".into(), v.into());
                }
                cells.push(Cell {
                    colspan: span,
                    rowspan: down,
                    fill,
                    borders: Some(Borders {
                        top: t,
                        right: rt,
                        bottom: b,
                        left: l,
                    }),
                    blocks,
                    extra,
                });
            }
            let mut extra = cahier_core::model::Extra::new();
            if let Some((exact, h)) = rows[r].height {
                extra.insert(
                    "height".into(),
                    if exact {
                        json!({ "exact": h })
                    } else {
                        json!({ "min": h })
                    },
                );
            }
            // Seules les premières lignes marquées « en-tête » se répètent.
            let header = rows[r].header && rows[..r].iter().all(|x| x.header);
            out.push(Row {
                header,
                cells,
                extra,
            });
        }
        let mut block = Block::new(BlockKind::Table { cols, rows: out });
        // « plain » : pas d'habillage de Cahier, les trames sont celles des cases.
        block.style = Some("plain".into());
        match pr.and_then(|p| p.val("jc")) {
            Some("center") => block.par.align = Some("center".into()),
            Some("right" | "end") => block.par.align = Some("right".into()),
            _ => {
                if let Some(i) = pr
                    .and_then(|p| p.child("tblInd"))
                    .and_then(|i| i.at("w"))
                    .and_then(tw)
                    .filter(|i| *i != 0.0)
                {
                    block.par.indent_left = Some(i.clamp(-200.0, 600.0));
                }
            }
        }
        // Word n'ajoute aucun blanc autour d'un tableau.
        block.par.space_before = Some(0.0);
        block.par.space_after = Some(0.0);
        Some(block)
    }
}
