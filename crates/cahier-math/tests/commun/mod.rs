//! Outils des essais : frapper une suite de touches dans une équation neuve, écrire l'arbre dans
//! la notation de l'oracle.
#![allow(dead_code)]

use cahier_core::position::equation;
use cahier_core::{Editor, MathItem, MathNode, NodeKind, Seq};
use cahier_math::Assist;
use cahier_math::keys::{Key, press};
use serde_json::Value;

/// `»` : flèche droite ; `«` : gauche ; `⌫` `⌦` : effacements ; `⏎` : Entrée ; `⇥` `⇤` : Tab.
pub fn type_keys(keys: &str) -> Editor {
    let mut e = Editor::new(cahier_core::template::blank());
    e.set_math_assist(Box::new(Assist));
    e.insert_equation(None).unwrap();
    more(&mut e, keys);
    e
}

pub fn more(e: &mut Editor, keys: &str) {
    for c in keys.chars() {
        let focus = e.selection().focus.clone();
        match c {
            '»' => e.move_to(e.doc.next_pos(&focus).expect(keys), false),
            '«' => e.move_to(e.doc.prev_pos(&focus).expect(keys), false),
            '⌫' => {
                if !press(e, Key::Backspace) {
                    e.delete_backward(cahier_core::edit::Unit::Char).unwrap();
                }
            }
            '⌦' => {
                if !press(e, Key::Delete) {
                    e.delete_forward(cahier_core::edit::Unit::Char).unwrap();
                }
            }
            '⏎' => assert!(press(e, Key::Enter), "Entrée non prise : {keys}"),
            '⇥' => assert!(press(e, Key::Tab), "Tab non prise : {keys}"),
            '⇤' => assert!(press(e, Key::BackTab), "Maj+Tab non prise : {keys}"),
            c => e.type_text(&c.to_string()).unwrap(),
        }
    }
}

pub fn root(e: &Editor) -> Seq {
    let p = &e.selection().focus;
    let block = e.doc.block(&p.block).unwrap();
    equation(block, p.offset).cloned().unwrap_or_else(|| {
        // Le curseur est sorti de l'équation : on prend la première.
        e.doc
            .leaves()
            .iter()
            .find_map(|b| equation(b, 0).cloned())
            .unwrap()
    })
}

/// Notation de l'oracle : `f(num("a") den("b"))`.
pub fn tree(s: &Seq) -> String {
    let mut out = Vec::new();
    for item in &s.0 {
        match item {
            MathItem::Run { text, marks } => {
                let mut m: Vec<String> = marks
                    .iter()
                    .map(|(k, v)| match (k.as_str(), v) {
                        ("nor" | "lit", _) => format!("[{k}]"),
                        (_, Value::String(s)) => format!("[{k}={s}]"),
                        _ => format!("[{k}]"),
                    })
                    .collect();
                m.sort();
                if m.is_empty() {
                    out.push(format!("\"{text}\""));
                } else {
                    out.push(format!("r{}\"{text}\"", m.concat()));
                }
            }
            MathItem::Node(n) => out.push(node(n)),
            MathItem::Unknown(_) => out.push("?".into()),
        }
    }
    out.join(" ")
}

fn node(n: &MathNode) -> String {
    let order = [
        "type", "chr", "begChr", "sepChr", "endChr", "limLoc", "pos", "vertJc", "degHide",
        "subHide", "supHide", "show", "noBreak", "maxDist",
    ];
    let mut props = Vec::new();
    for key in order {
        if let Some(v) = n.props.get(key) {
            // Bornes masquées : l'oracle les omet.
            if key == "subHide" || key == "supHide" {
                continue;
            }
            let v = match v {
                Value::String(s) => s.clone(),
                Value::Bool(b) => u8::from(*b).to_string(),
                v => v.to_string(),
            };
            props.push(format!("{key}={v}"));
        }
    }
    let props = if props.is_empty() {
        String::new()
    } else {
        format!("{{{}}}", props.join(","))
    };
    let code = n.kind.code();
    let inner: Vec<String> = match n.kind {
        NodeKind::Delimiter | NodeKind::EqArray => {
            n.args.iter().map(|a| format!("e({})", tree(a))).collect()
        }
        NodeKind::Matrix => n
            .args
            .chunks(n.cols)
            .map(|r| {
                let cells: Vec<String> = r.iter().map(|a| format!("e({})", tree(a))).collect();
                format!("mr({})", cells.join(" "))
            })
            .collect(),
        kind => kind
            .arg_keys()
            .iter()
            .zip(&n.args)
            .enumerate()
            .filter(|(i, (_, a))| {
                !(a.is_empty()
                    && kind == NodeKind::Nary
                    && (*i == 0 && n.flag("subHide") || *i == 1 && n.flag("supHide")))
            })
            .map(|(_, (k, a))| format!("{k}({})", tree(a)))
            .collect(),
    };
    format!("{code}{props}({})", inner.join(" "))
}
