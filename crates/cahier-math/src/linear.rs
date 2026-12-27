//! Arbre vers le format linéaire (UnicodeMath). `parse_linear` relit ce que ceci écrit.

use cahier_core::{MathItem, MathNode, NodeKind, Seq};
use serde_json::Value;

use crate::token::{Tok, flag, flatten};

fn double_struck(c: char) -> char {
    match c {
        'C' => 'ℂ',
        'H' => 'ℍ',
        'N' => 'ℕ',
        'P' => 'ℙ',
        'Q' => 'ℚ',
        'R' => 'ℝ',
        'Z' => 'ℤ',
        c => c,
    }
}

fn prop<'a>(n: &'a MathNode, key: &str, default: &'a str) -> &'a str {
    n.props.get(key).and_then(Value::as_str).unwrap_or(default)
}

fn operand_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '∂' | '∞' | '!' | '\\')
}

fn digit(t: &[Tok], i: usize) -> bool {
    matches!(t.get(i), Some(Tok::C(c, _)) if c.is_ascii_digit())
}

/// L'argument se passe-t-il de parenthèses ?
fn simple(s: &Seq) -> bool {
    let t = flatten(s);
    match t.as_slice() {
        [] => false,
        [Tok::N(n)] => matches!(
            n.kind,
            NodeKind::Matrix | NodeKind::Accent | NodeKind::Radical
        ),
        _ => t.iter().enumerate().all(|(i, x)| match x {
            Tok::C(c, m) => {
                flag(m, "nor")
                    || operand_char(*c)
                    || (matches!(c, ',' | '.') && digit(&t, i.wrapping_sub(1)) && digit(&t, i + 1))
            }
            _ => false,
        }),
    }
}

fn arg(s: &Seq) -> String {
    let inner = linear(s);
    if simple(s) {
        inner
    } else {
        format!("({inner})")
    }
}

/// Argument que les parenthèses changeraient : groupé sans paraître.
fn hidden_group(s: &Seq) -> String {
    let inner = linear(s);
    let single_node = matches!(flatten(s).as_slice(), [Tok::N(n)] if n.kind == NodeKind::Delimiter);
    if inner.is_empty() || simple(s) || single_node {
        inner
    } else {
        format!("〖{inner}〗")
    }
}

/// Argument de signe : `x^(-1)`, `a_(i,j)`.
fn script(s: &Seq) -> String {
    let t = flatten(s);
    if !t.is_empty() && t.iter().all(|x| matches!(x.ch(), Some('\'' | '′'))) {
        linear(s)
    } else {
        arg(s)
    }
}

fn node(n: &MathNode) -> String {
    let a = |i: usize| n.args.get(i).cloned().unwrap_or_default();
    match n.kind {
        NodeKind::Fraction => {
            let op = match prop(n, "type", "bar") {
                "skw" => "⁄",
                "lin" => "∕",
                "noBar" => "¦",
                _ => "/",
            };
            format!("{}{op}{}", arg(&a(0)), arg(&a(1)))
        }
        NodeKind::Radical => {
            let body = a(1);
            if n.flag("degHide") {
                format!("√{}", arg(&body))
            } else {
                format!("√({}&{})", linear(&a(0)), linear(&body))
            }
        }
        NodeKind::Sup => {
            let sup = a(1);
            let primes = !sup.is_empty()
                && flatten(&sup)
                    .iter()
                    .all(|x| matches!(x.ch(), Some('\'' | '′')));
            if primes {
                format!("{}{}", base(&a(0)), linear(&sup))
            } else {
                format!("{}^{}", base(&a(0)), script(&sup))
            }
        }
        NodeKind::Sub => format!("{}_{}", base(&a(0)), script(&a(1))),
        NodeKind::SubSup => format!("{}_{}^{}", base(&a(0)), script(&a(1)), script(&a(2))),
        NodeKind::Pre => format!("(_{}^{}){}", script(&a(0)), script(&a(1)), linear(&a(2))),
        NodeKind::Nary => {
            let mut s = prop(n, "chr", "∫").to_string();
            match prop(n, "limLoc", "") {
                "undOvr" => s.push('1'),
                "subSup" => s.push('0'),
                _ => {}
            }
            if !n.flag("subHide") {
                s.push('_');
                s.push_str(&script(&a(0)));
            }
            if !n.flag("supHide") {
                s.push('^');
                s.push_str(&script(&a(1)));
            }
            s.push('▒');
            s.push_str(&hidden_group(&a(2)));
            s
        }
        NodeKind::Delimiter => {
            let inner: Vec<String> = n.args.iter().map(linear).collect();
            let sep = if prop(n, "sepChr", "│") == "∣" {
                "∣"
            } else {
                "│"
            };
            let close = match prop(n, "endChr", ")") {
                "" => "┤",
                c => c,
            };
            let open = match prop(n, "begChr", "(") {
                "" => "├",
                c => c,
            };
            format!("{open}{}{close}", inner.join(sep))
        }
        NodeKind::Matrix => {
            let rows: Vec<String> = n
                .args
                .chunks(n.cols.max(1))
                .map(|r| r.iter().map(linear).collect::<Vec<_>>().join("&"))
                .collect();
            format!("■({})", rows.join("@"))
        }
        NodeKind::EqArray => {
            let lines: Vec<String> = n.args.iter().map(linear).collect();
            if n.props.contains_key("maxDist") && lines.len() == 1 {
                lines.concat()
            } else {
                format!("█({})", lines.join("@"))
            }
        }
        NodeKind::Func => {
            let body = a(1);
            format!("{}\u{2061}{}", linear(&a(0)), hidden_group(&body))
        }
        NodeKind::LimLow | NodeKind::LimUpp => {
            let low = n.kind == NodeKind::LimLow;
            let e = a(0);
            let group = matches!(flatten(&e).as_slice(), [Tok::N(g)] if g.kind == NodeKind::GroupChr
                && g.props.contains_key("pos") != low);
            let op = match (group, low) {
                (true, true) => "_",
                (true, false) => "^",
                (false, true) => "┬",
                (false, false) => "┴",
            };
            format!("{}{op}{}", base(&e), script(&a(1)))
        }
        NodeKind::Accent => {
            let e = a(0);
            let single = matches!(flatten(&e).as_slice(), [Tok::C(c, _)] if c.is_alphanumeric());
            let inner = if single {
                linear(&e)
            } else {
                format!("({})", linear(&e))
            };
            format!("{inner}{}", prop(n, "chr", "\u{302}"))
        }
        NodeKind::Bar => {
            let sign = if prop(n, "pos", "bot") == "top" {
                '¯'
            } else {
                '▁'
            };
            format!("{sign}{}", arg(&a(0)))
        }
        NodeKind::GroupChr => format!("{}({})", prop(n, "chr", "⏟"), linear(&a(0))),
        NodeKind::BorderBox => format!("▭({})", linear(&a(0))),
        NodeKind::Boxed => format!("□({})", linear(&a(0))),
        NodeKind::Phantom => {
            let sign = if n.flag("zeroAsc") { '⬍' } else { '⟡' };
            format!("{sign}({})", linear(&a(0)))
        }
    }
}

/// Base d'un indice ou d'un exposant : une structure s'écrit telle quelle, le reste se groupe.
fn base(s: &Seq) -> String {
    let t = flatten(s);
    let as_is = match t.as_slice() {
        [Tok::N(n)] => matches!(
            n.kind,
            NodeKind::Delimiter
                | NodeKind::Accent
                | NodeKind::GroupChr
                | NodeKind::Radical
                | NodeKind::Matrix
                | NodeKind::LimLow
        ),
        _ => simple(s),
    };
    if as_is || t.is_empty() {
        linear(s)
    } else {
        format!("〖{}〗", linear(s))
    }
}

/// Forme linéaire d'une séquence.
pub fn linear(s: &Seq) -> String {
    let mut out = String::new();
    let mut after_node = false;
    for item in &s.0 {
        match item {
            MathItem::Run { text, marks } => {
                if flag(marks, "nor") {
                    out.push('"');
                    out.push_str(text);
                    out.push('"');
                    after_node = false;
                    continue;
                }
                let ds = marks.get("scr").and_then(Value::as_str) == Some("double-struck");
                if after_node && text.starts_with(|c| operand_char(c) || c == ' ') {
                    out.push(' ');
                }
                for c in text.chars() {
                    if flag(marks, "lit") {
                        out.push('\\');
                    }
                    out.push(if ds { double_struck(c) } else { c });
                }
                after_node = false;
            }
            MathItem::Node(n) => {
                let written = node(n);
                // Une structure ne se colle pas à ce qui la précède : `2 a/b` n'est pas `(2a)/b`.
                let glued = out.chars().last().is_some_and(operand_char)
                    && matches!(
                        n.kind,
                        NodeKind::Fraction
                            | NodeKind::Sup
                            | NodeKind::Sub
                            | NodeKind::SubSup
                            | NodeKind::Func
                    );
                if glued || (after_node && written.starts_with(operand_char)) {
                    out.push('\u{2062}');
                }
                out.push_str(&written);
                after_node = true;
            }
            MathItem::Unknown(_) => {}
        }
    }
    out
}
