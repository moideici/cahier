//! OMML vers l'arbre de maths de Cahier : un objet de Word, un nœud.

use cahier_core::{MathItem, MathNode, NodeKind, Seq};
use serde_json::{Map, Value, json};

use crate::Report;
use crate::xml::{M, Node, NodeExt, W};

/// Caractère d'une police symbole écrit dans une équation.
fn symbol(node: Node) -> String {
    let font = node.at("font").unwrap_or("");
    let code = node
        .at("char")
        .and_then(|c| u32::from_str_radix(c, 16).ok())
        .unwrap_or(0xFFFD);
    crate::symbols::map(font, code)
        .unwrap_or_else(|| char::from_u32(code).unwrap_or('\u{FFFD}').to_string())
}

fn blackboard(c: char) -> char {
    match c {
        'C' => 'ℂ',
        'H' => 'ℍ',
        'N' => 'ℕ',
        'P' => 'ℙ',
        'Q' => 'ℚ',
        'R' => 'ℝ',
        'Z' => 'ℤ',
        other => other,
    }
}

/// `top` : au premier niveau de l'équation, où un saut de ligne la coupe en deux.
fn run(node: Node, report: &mut Report, top: bool) -> Option<MathItem> {
    let mut marks = Map::new();
    let mut text = String::new();
    for c in node.elements() {
        match (c.ns(), c.name()) {
            (M, "t") | (W, "t") => text.push_str(c.text().unwrap_or("")),
            (W, "sym") => text.push_str(&symbol(c)),
            (W, "tab") => text.push('\t'),
            (M, "rPr") => {
                for p in c.elements() {
                    let v = p.at("val").unwrap_or("");
                    match p.name() {
                        "sty" | "scr" if !v.is_empty() => {
                            marks.insert(p.name().into(), v.into());
                        }
                        "nor" | "lit" | "aln" if !matches!(v, "0" | "off" | "false") => {
                            marks.insert(p.name().into(), true.into());
                        }
                        "brk" => {
                            let at = p
                                .num("alnAt")
                                .map_or(Value::Bool(true), |n| json!(n as i64));
                            marks.insert("brk".into(), at);
                        }
                        _ => {}
                    }
                }
            }
            (W, "rPr") => {
                if let Some(color) = c.val("color").filter(|c| *c != "auto") {
                    marks.insert("color".into(), format!("#{}", color.to_uppercase()).into());
                }
                if let Some(size) = c.val("sz").and_then(crate::xml::number) {
                    marks.insert("size".into(), json!((size / 2.0).clamp(1.0, 400.0)));
                }
                if c.toggle("b") == Some(true) {
                    marks.insert("b".into(), true.into());
                    // Le moteur dessine le gras par le style de la lettre.
                    let italic = marks.get("sty").and_then(Value::as_str) != Some("p");
                    let sty = if italic { "bi" } else { "b" };
                    marks.insert("sty".into(), sty.into());
                }
                let hl = c
                    .val("highlight")
                    .and_then(crate::props::highlight)
                    .or_else(|| c.child("shd").and_then(crate::props::fill));
                if let Some(hl) = hl {
                    marks.insert("hl".into(), hl.into());
                }
            }
            (W, "br") => text.push(if top { '\n' } else { ' ' }),
            (W, "lastRenderedPageBreak") => {}
            (_, other) => report.add(format!("équation : élément « {other} » ignoré")),
        }
    }
    if marks
        .get("color")
        .and_then(Value::as_str)
        .is_some_and(|c| !cahier_core::format::valid_color(c))
    {
        marks.remove("color");
    }
    if marks.get("scr").and_then(Value::as_str) == Some("double-struck")
        && text.chars().all(|c| blackboard(c) != c)
    {
        text = text.chars().map(blackboard).collect();
        marks.remove("scr");
    }
    (!text.is_empty()).then_some(MathItem::Run { text, marks })
}

fn kind_of(name: &str) -> Option<NodeKind> {
    NodeKind::from_code(name)
}

/// Contenu d'un `m:oMath` ou d'un argument (`m:e`, `m:num`…).
pub fn sequence(parent: Node, report: &mut Report, depth: u8) -> Seq {
    let mut items = Vec::new();
    collect(parent, &mut items, report, depth);
    let mut seq = Seq(items);
    seq.normalize();
    seq
}

fn collect(parent: Node, items: &mut Vec<MathItem>, report: &mut Report, depth: u8) {
    if depth > 24 {
        report.add("équation trop imbriquée : fin coupée".into());
        return;
    }
    for c in parent.elements() {
        match (c.ns(), c.name()) {
            (M, "r") => items.extend(run(c, report, depth == 0)),
            // Arguments et propriétés déjà traités par le nœud.
            (M, "ctrlPr" | "argPr" | "oMathParaPr") | (W, "rPr" | "pPr") => {}
            (M, "oMath") => collect(c, items, report, depth),
            (M, name) => match kind_of(name) {
                Some(kind) => items.push(MathItem::Node(node(c, kind, report, depth + 1))),
                None => {
                    report.add(format!("équation : objet « {name} » repris à plat"));
                    collect(c, items, report, depth + 1);
                }
            },
            // Suivi des modifications : accepté.
            (
                W,
                "ins" | "moveTo" | "smartTag" | "sdt" | "sdtContent" | "hyperlink" | "fldSimple",
            ) => collect(c, items, report, depth),
            (W, "r") => items.extend(run(c, report, depth == 0)),
            (W, "del" | "moveFrom" | "bookmarkStart" | "bookmarkEnd" | "proofErr" | "sdtPr") => {}
            (W, "commentRangeStart" | "commentRangeEnd") => {}
            (_, name) => report.add(format!("équation : élément « {name} » ignoré")),
        }
    }
}

fn node(x: Node, kind: NodeKind, report: &mut Report, depth: u8) -> MathNode {
    let mut n = MathNode::new(kind);
    let pr = x
        .elements()
        .into_iter()
        .find(|c| c.ns() == M && c.name().ends_with("Pr") && c.name() != "argPr");
    if let Some(pr) = pr {
        for p in pr.elements() {
            let key = p.name();
            let v = p.at("val");
            match key {
                "ctrlPr" => {}
                "chr" | "begChr" | "sepChr" | "endChr" => {
                    n.props.insert(key.into(), v.unwrap_or("").into());
                }
                "type" | "limLoc" | "pos" | "vertJc" | "shp" | "baseJc" => {
                    if let Some(v) = v {
                        n.props.insert(key.into(), v.into());
                    }
                }
                "degHide" | "subHide" | "supHide" | "grow" | "alnScr" | "maxDist" | "plcHide"
                | "opEmu" | "noBreak" | "diff" | "aln" | "hideTop" | "hideBot" | "hideLeft"
                | "hideRight" | "strikeH" | "strikeV" | "strikeBLTR" | "strikeTLBR" | "show"
                | "zeroWid" | "zeroAsc" | "zeroDesc" | "transp" => {
                    let on = !matches!(v, Some("0" | "off" | "false"));
                    n.props.insert(key.into(), on.into());
                }
                "mcs" => {
                    let list: Vec<Value> = p
                        .elements()
                        .iter()
                        .filter_map(|mc| mc.child("mcPr"))
                        .map(|m| {
                            json!({
                                "count": m.val("count").and_then(crate::xml::number).unwrap_or(1.0) as i64,
                                "mcJc": m.val("mcJc").unwrap_or("center"),
                            })
                        })
                        .collect();
                    n.props.insert("mcs".into(), list.into());
                }
                // Espacements de matrice et de tableau d'équations : ceux par défaut.
                "rSp" | "rSpRule" | "cSp" | "cGp" | "cGpRule" | "objDist" => {
                    report.add(format!("équation : réglage « {key} » non repris"));
                }
                other => report.add(format!("équation : réglage « {other} » non repris")),
            }
        }
    }
    let args =
        |name: &str| -> Vec<Node> { x.elements().into_iter().filter(|c| c.is(M, name)).collect() };
    match kind {
        NodeKind::Delimiter | NodeKind::EqArray => {
            n.args = args("e")
                .into_iter()
                .map(|e| sequence(e, report, depth))
                .collect();
        }
        NodeKind::Matrix => {
            let rows: Vec<Vec<Seq>> = args("mr")
                .into_iter()
                .map(|r| {
                    r.elements()
                        .into_iter()
                        .filter(|c| c.is(M, "e"))
                        .map(|e| sequence(e, report, depth))
                        .collect()
                })
                .collect();
            n.cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
            n.args = rows
                .into_iter()
                .flat_map(|mut r| {
                    r.resize(n.cols, Seq::default());
                    r
                })
                .collect();
        }
        _ => {
            n.args = kind
                .arg_keys()
                .iter()
                .map(|key| {
                    x.elements()
                        .into_iter()
                        .find(|c| c.is(M, key))
                        .map_or_else(Seq::default, |a| sequence(a, report, depth))
                })
                .collect();
        }
    }
    // Word omet le caractère par défaut ; un accent sans `chr` est un chapeau.
    n
}
