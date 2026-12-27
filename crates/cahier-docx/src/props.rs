//! `w:pPr` et `w:rPr` vers les propriétés de Cahier.

use cahier_core::model::{Border, LineSpacing, Tab};
use cahier_core::{Marks, ParProps};

use crate::Report;
use crate::xml::{Node, NodeExt, number};

/// Twips en points.
pub fn tw(s: &str) -> Option<f64> {
    number(s).map(|v| (v / 20.0).clamp(-20_000.0, 20_000.0))
}

pub fn hex(s: &str) -> Option<String> {
    let c = format!("#{}", s.to_uppercase());
    cahier_core::charter::rgb(&c).map(|_| c)
}

/// Fond d'un `w:shd`.
pub fn fill(shd: Node) -> Option<String> {
    let value = shd.at("val").unwrap_or("clear");
    if value == "solid" {
        return shd.at("color").and_then(hex).or(Some("#000000".into()));
    }
    shd.at("fill").and_then(hex)
}

pub fn highlight(name: &str) -> Option<String> {
    Some(
        match name {
            "yellow" => "#FFFF00",
            "green" => "#00FF00",
            "cyan" => "#00FFFF",
            "magenta" => "#FF00FF",
            "blue" => "#0000FF",
            "red" => "#FF0000",
            "darkBlue" => "#000080",
            "darkCyan" => "#008080",
            "darkGreen" => "#008000",
            "darkMagenta" => "#800080",
            "darkRed" => "#800000",
            "darkYellow" => "#808000",
            "darkGray" => "#808080",
            "lightGray" => "#C0C0C0",
            "black" => "#000000",
            "white" => "#FFFFFF",
            _ => return None,
        }
        .into(),
    )
}

/// Trait d'une bordure ; `None` : `nil` ou `none`.
pub fn border(b: Node, report: &mut Report) -> Option<Border> {
    let style = match b.at("val").unwrap_or("nil") {
        "nil" | "none" => return None,
        "single" | "thick" => "single",
        "double" => "double",
        "dotted" => "dotted",
        "dashed" | "dashSmallGap" => "dashed",
        other => {
            report.add(format!("bordure « {other} » montrée en trait plein"));
            "single"
        }
    };
    Some(Border {
        style: style.into(),
        width: (b.num("sz").unwrap_or(4.0) / 8.0).clamp(0.0, 24.0),
        color: b.at("color").and_then(hex).unwrap_or("#000000".into()),
        space: Some(b.num("space").unwrap_or(0.0).clamp(0.0, 100.0)),
    })
}

/// Propriétés de paragraphe écrites dans ce `w:pPr` (rien d'hérité).
pub fn par(ppr: Node, report: &mut Report) -> ParProps {
    let mut p = ParProps::default();
    for c in ppr.elements() {
        let toggle = || !matches!(c.at("val"), Some("0" | "false" | "off"));
        match c.name() {
            "jc" => {
                p.align = match c.at("val") {
                    Some("center") => Some("center"),
                    Some("right" | "end") => Some("right"),
                    Some("both") => Some("justify"),
                    Some("distribute") => Some("distribute"),
                    _ => Some("left"),
                }
                .map(Into::into);
            }
            "ind" => {
                p.indent_left = c.at("left").or(c.at("start")).and_then(tw);
                p.indent_right = c.at("right").or(c.at("end")).and_then(tw);
                p.indent_first = c
                    .at("hanging")
                    .and_then(tw)
                    .map(|v| -v)
                    .or_else(|| c.at("firstLine").and_then(tw));
            }
            "spacing" => {
                let auto = |k: &str| matches!(c.at(k), Some("1" | "true" | "on"));
                p.space_before = c.at("before").and_then(tw);
                p.space_after = c.at("after").and_then(tw);
                // « Automatique » : 14 pt, comme Word pour le HTML collé.
                if auto("beforeAutospacing") {
                    p.space_before = Some(crate::styles::AUTO_SPACE);
                }
                if auto("afterAutospacing") {
                    p.space_after = Some(crate::styles::AUTO_SPACE);
                }
                if let Some(line) = c.at("line").and_then(number) {
                    p.line = Some(match c.at("lineRule") {
                        Some("exact") => LineSpacing::Exact {
                            exact: (line / 20.0).clamp(1.0, 2000.0),
                        },
                        Some("atLeast") => {
                            // Sous l'interligne simple d'un corps de 11 pt, « au moins » ne joue pas.
                            if line <= 270.0 {
                                LineSpacing::Multiple(1.0)
                            } else {
                                report.add("interligne « au moins » rendu exact".into());
                                LineSpacing::Exact {
                                    exact: (line / 20.0).clamp(1.0, 2000.0),
                                }
                            }
                        }
                        _ => LineSpacing::Multiple((line / 240.0).clamp(0.06, 20.0)),
                    });
                }
            }
            "keepNext" => p.keep_next = Some(toggle()),
            "keepLines" => p.keep_lines = Some(toggle()),
            "pageBreakBefore" => p.page_break_before = Some(toggle()),
            "widowControl" => p.widow_control = Some(toggle()),
            "contextualSpacing" => {
                p.extra.insert("contextualSpacing".into(), toggle().into());
            }
            "tabs" => {
                let tabs = c
                    .elements()
                    .into_iter()
                    .filter_map(|t| {
                        let pos = t.at("pos").and_then(tw)?;
                        let align = match t.at("val") {
                            Some("center") => "center",
                            Some("right" | "end") => "right",
                            Some("decimal") => "decimal",
                            Some("clear") => "clear",
                            Some("bar") => {
                                report.add("tabulation « barre » non reprise".into());
                                "clear"
                            }
                            _ => "left",
                        };
                        let leader = match t.at("leader") {
                            Some("dot" | "middleDot") => Some("dot"),
                            Some("hyphen") => Some("hyphen"),
                            Some("underscore" | "heavy") => Some("underscore"),
                            _ => None,
                        };
                        Some(Tab {
                            pos,
                            align: align.into(),
                            leader: leader.map(Into::into),
                        })
                    })
                    .collect::<Vec<_>>();
                p.tabs = Some(tabs);
            }
            "pBdr" => {
                let mut b = cahier_core::model::Borders::default();
                for side in c.elements() {
                    let line = border(side, report);
                    match side.name() {
                        "top" => b.top = line,
                        "bottom" => b.bottom = line,
                        "left" | "start" => b.left = line,
                        "right" | "end" => b.right = line,
                        _ if line.is_some() => {
                            report.add("bordure entre paragraphes non reprise".into());
                        }
                        _ => {}
                    }
                }
                p.border = Some(b);
            }
            "shd" => p.shading = fill(c),
            "framePr" => report.add("cadre positionné (framePr) laissé dans le texte".into()),
            "bidi" if toggle() => report.add("sens droite à gauche non repris".into()),
            _ => {}
        }
    }
    p
}

/// Ce qu'un thème dit des polices.
#[derive(Clone, Default)]
pub struct Fonts {
    pub minor: Option<String>,
    pub major: Option<String>,
}

pub fn font_name(s: &str) -> Option<String> {
    let clean: String = s
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-')
        .take(64)
        .collect();
    (!clean.trim().is_empty()).then_some(clean)
}

/// Propriétés de caractères écrites dans ce `w:rPr`.
pub fn marks(rpr: Node, fonts: &Fonts, report: &mut Report) -> Marks {
    let mut m = Marks::default();
    for c in rpr.elements() {
        let on = || !matches!(c.at("val"), Some("0" | "false" | "off" | "none"));
        match c.name() {
            "b" => m.b = Some(on()),
            "i" => m.i = Some(on()),
            "u" => {
                m.u = match c.at("val") {
                    None => None,
                    Some("none") => Some(false.into()),
                    Some("single" | "words") => Some(true.into()),
                    Some("double") => Some("double".into()),
                    Some(s) if s.starts_with("wav") => Some("wave".into()),
                    Some(s) if s.starts_with("dott") => Some("dotted".into()),
                    Some(s) if s.starts_with("dash") || s.starts_with("dotDash") => {
                        Some("dashed".into())
                    }
                    Some("thick") => Some("thick".into()),
                    Some(_) => Some(true.into()),
                };
            }
            "strike" => m.s = Some(on()),
            "dstrike" => {
                if on() {
                    m.s = Some(true);
                    report.add("double barré rendu en barré simple".into());
                }
            }
            "vertAlign" => {
                m.va = Some(
                    match c.at("val") {
                        Some("superscript") => "sup",
                        Some("subscript") => "sub",
                        _ => "base",
                    }
                    .into(),
                );
            }
            "rFonts" => {
                let theme = c.at("asciiTheme").or(c.at("hAnsiTheme"));
                let name = match theme {
                    Some(t) if t.starts_with("major") => fonts.major.as_deref(),
                    Some(_) => fonts.minor.as_deref(),
                    None => c.at("ascii").or(c.at("hAnsi")).or(c.at("cs")),
                };
                m.font = name.and_then(font_name);
            }
            "sz" => {
                m.size = c
                    .at("val")
                    .and_then(number)
                    .map(|v| (v / 2.0).clamp(1.0, 400.0))
            }
            "color" => {
                m.color = match c.at("val") {
                    Some("auto") => Some("#000000".into()),
                    v => v.and_then(hex),
                };
            }
            "highlight" => m.hl = c.at("val").and_then(highlight),
            "shd" => {
                if let Some(f) = fill(c) {
                    m.hl = m.hl.or(Some(f));
                }
            }
            "lang" => m.lang = c.at("val").map(|s| s.chars().take(16).collect()),
            "caps" => m.caps = Some(on()),
            "smallCaps" => m.small_caps = Some(on()),
            "vanish" => m.hidden = Some(on()),
            "spacing" => m.spacing = c.at("val").and_then(tw),
            "bdr" if on() => report.add("bordure de caractères non reprise".into()),
            "position" if c.at("val") != Some("0") => {
                report.add("texte surélevé ou abaissé (position) non repris".into())
            }
            "w" if c.at("val").is_some_and(|v| v != "100") => {
                report.add("étirement horizontal des caractères non repris".into())
            }
            "outline" | "shadow" | "emboss" | "imprint" | "effect" if on() => {
                report.add(format!("effet de texte « {} » non repris", c.name()))
            }
            _ => {}
        }
    }
    m
}
