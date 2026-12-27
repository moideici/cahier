//! Icônes Lucide (licence ISC, `assets/icons/LICENSE`), grille de 24, trait constant.

use std::collections::HashMap;
use std::sync::OnceLock;

use vello_cpu::kurbo::{BezPath, Circle, Ellipse, Line, Point, RoundedRect, Shape};

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        const SOURCES: &[(&str, &str)] =
            &[$(($name, include_str!(concat!("../assets/icons/", $name, ".svg")))),*];
    };
}

icons!(
    "a-arrow-down",
    "a-arrow-up",
    "arrow-down-a-z",
    "baseline",
    "bold",
    "dialog-launcher",
    "book-open",
    "book-bookmark",
    "brackets",
    "calendar",
    "camera",
    "captions",
    "case-sensitive",
    "chart-column",
    "check",
    "check-check",
    "chevron-down",
    "chevron-right",
    "chevron-up",
    "circle-alert",
    "clipboard-paste",
    "code",
    "columns-3",
    "copy",
    "crop",
    "droplet",
    "eraser",
    "smile",
    "user-round",
    "leaf",
    "apple",
    "plane",
    "trophy",
    "history",
    "flag",
    "file",
    "file-diff",
    "file-output",
    "file-plus",
    "file-plus-corner",
    "file-text",
    "focus",
    "folder-open",
    "footprints",
    "frame",
    "git-compare",
    "grid-2x2",
    "group",
    "hash",
    "highlighter",
    "image",
    "italic",
    "layers",
    "lightbulb",
    "link",
    "list",
    "list-chevrons-up-down",
    "list-end",
    "list-indent-decrease",
    "list-indent-increase",
    "list-ordered",
    "list-plus",
    "list-restart",
    "list-tree",
    "lock",
    "mail",
    "message-square",
    "message-square-plus",
    "message-square-x",
    "minus",
    "mouse-pointer-2",
    "move",
    "omega",
    "paint-bucket",
    "paintbrush",
    "palette",
    "panel-bottom",
    "panel-left",
    "panel-top",
    "pen",
    "pencil-line",
    "pilcrow",
    "plus",
    "quote",
    "rectangle-horizontal",
    "rectangle-vertical",
    "redo-2",
    "remove-formatting",
    "replace",
    "rotate-cw",
    "ruler",
    "save",
    "save-all",
    "scissors",
    "search",
    "separator-horizontal",
    "separator-vertical",
    "shapes",
    "sigma",
    "spell-check",
    "square",
    "square-dashed",
    "square-sigma",
    "stamp",
    "sticky-note",
    "strikethrough",
    "subscript",
    "superscript",
    "table",
    "table-of-contents",
    "table-properties",
    "tags",
    "text-align-center",
    "text-align-end",
    "text-align-justify",
    "text-align-start",
    "text-wrap",
    "trash",
    "type",
    "underline",
    "undo-2",
    "x",
    "zoom-in",
);

/// Valeur d'un attribut d'une balise.
fn attr(tag: &str, name: &str) -> Option<String> {
    let key = format!(" {name}=\"");
    let start = tag.find(&key)? + key.len();
    Some(tag[start..].split('"').next()?.to_string())
}

fn parse(svg: &str) -> Vec<BezPath> {
    let mut out = Vec::new();
    for tag in svg.split('<').skip(1) {
        let tag = tag.replace(['\n', '\r', '\t'], " ");
        let num = |k: &str| {
            attr(&tag, k)
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        match tag.split_whitespace().next().unwrap_or("") {
            "path" => out.extend(attr(&tag, "d").and_then(|d| BezPath::from_svg(&d).ok())),
            "line" => {
                out.push(Line::new((num("x1"), num("y1")), (num("x2"), num("y2"))).to_path(0.05))
            }
            "circle" => out.push(Circle::new((num("cx"), num("cy")), num("r")).to_path(0.02)),
            "ellipse" => out.push(
                Ellipse::new((num("cx"), num("cy")), (num("rx"), num("ry")), 0.0).to_path(0.02),
            ),
            "rect" => {
                let (x, y) = (num("x"), num("y"));
                out.push(
                    RoundedRect::new(x, y, x + num("width"), y + num("height"), num("rx"))
                        .to_path(0.02),
                );
            }
            kind @ ("polyline" | "polygon") => {
                let v: Vec<f64> = attr(&tag, "points")
                    .unwrap_or_default()
                    .split([' ', ','])
                    .filter_map(|n| n.parse().ok())
                    .collect();
                let mut path = BezPath::new();
                for (i, p) in v.chunks_exact(2).enumerate() {
                    let p = Point::new(p[0], p[1]);
                    if i == 0 {
                        path.move_to(p);
                    } else {
                        path.line_to(p);
                    }
                }
                if kind == "polygon" {
                    path.close_path();
                }
                out.push(path);
            }
            _ => {}
        }
    }
    out
}

pub fn paths(name: &str) -> &'static [BezPath] {
    static ALL: OnceLock<HashMap<&'static str, Vec<BezPath>>> = OnceLock::new();
    ALL.get_or_init(|| SOURCES.iter().map(|(n, s)| (*n, parse(s))).collect())
        .get(name)
        .map_or(&[], Vec::as_slice)
}

pub fn exists(name: &str) -> bool {
    !paths(name).is_empty()
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_icon_has_a_drawing() {
        for (name, _) in super::SOURCES {
            assert!(super::exists(name), "{name}");
        }
    }
}
