//! Images, formes et zones de texte, DrawingML et VML.

use cahier_core::model::Image;
use cahier_core::{Block, BlockKind, Inline};
use serde_json::{Map, Value, json};

use crate::body::{Context, Parser, Piece};
use crate::props;
use crate::xml::{Node, NodeExt, R, number};

const EMU: f64 = 12_700.0;

/// Place d'un objet flottant.
#[derive(Clone, Copy)]
struct Place {
    /// Coordonnées depuis la colonne et le haut du paragraphe ; sinon depuis le coin de page.
    paragraph: bool,
    x: f64,
    y: f64,
    wrap: &'static str,
}

impl Place {
    fn value(&self) -> Value {
        let round = |v: f64| (v.clamp(-4000.0, 4000.0) * 100.0).round() / 100.0;
        let mut m = json!({ "wrap": self.wrap, "x": round(self.x), "y": round(self.y) });
        if self.paragraph {
            m["rel"] = "paragraph".into();
        }
        m
    }
}

fn emu(node: Node, name: &str) -> f64 {
    node.num(name).map_or(0.0, |v| v / EMU)
}

/// Position d'un `wp:anchor`, ramenée aux deux repères de Cahier.
fn anchor(a: Node, context: &Context, w: f64, h: f64) -> Place {
    let m = context.page.margins;
    let (page_w, page_h) = context.page.size_pt();
    let text_w = context.page.text_width();
    let axis = |name: &str| {
        a.child(name).map(|p| {
            let from = p.at("relativeFrom").unwrap_or("");
            let offset = p
                .child("posOffset")
                .and_then(|o| o.text())
                .and_then(number)
                .map(|v| v / EMU);
            let align = p.child("align").and_then(|o| o.text()).unwrap_or("");
            (from.to_string(), offset, align.to_string())
        })
    };
    // Horizontal, depuis le bord gauche de la page.
    let (from, offset, align) = axis("positionH").unwrap_or_default();
    let (start, size) = match from.as_str() {
        "page" => (0.0, page_w),
        "leftMargin" | "insideMargin" => (0.0, m[3]),
        "rightMargin" | "outsideMargin" => (page_w - m[1], m[1]),
        _ => (m[3], text_w),
    };
    let x = start
        + offset.unwrap_or(match align.as_str() {
            "center" => (size - w) / 2.0,
            "right" | "outside" => size - w,
            _ => 0.0,
        });
    let (from, offset, align) = axis("positionV").unwrap_or_default();
    let paragraph = matches!(from.as_str(), "paragraph" | "line" | "");
    let (start, size) = match from.as_str() {
        "page" => (0.0, page_h),
        "topMargin" => (0.0, m[0]),
        "bottomMargin" => (page_h - m[2], m[2]),
        "margin" => (m[0], page_h - m[0] - m[2]),
        _ => (0.0, 0.0),
    };
    let y = start
        + offset.unwrap_or(match align.as_str() {
            "center" => (size - h) / 2.0,
            "bottom" => size - h,
            _ => 0.0,
        });
    let behind = matches!(a.at("behindDoc"), Some("1" | "true"));
    let wrap = if a.child("wrapSquare").is_some()
        || a.child("wrapTight").is_some()
        || a.child("wrapThrough").is_some()
    {
        "square"
    } else if a.child("wrapTopAndBottom").is_some() {
        "topBottom"
    } else if behind {
        "behind"
    } else {
        "front"
    };
    Place {
        paragraph,
        x: if paragraph { x - m[3] } else { x },
        y,
        wrap,
    }
}

impl Parser<'_> {
    /// Copie une image du paquet dans `media/` et rend son nom d'entrée.
    fn image_part(
        &mut self,
        id: &str,
        context: &Context,
        crop: Option<[f64; 4]>,
    ) -> Option<String> {
        let (target, external) = context.rels.get(id)?.clone();
        if external {
            self.report
                .add("image liée à un fichier extérieur, non reprise".into());
            return None;
        }
        let data = self.package.data(&target)?;
        let mut ext: String = target
            .rsplit('.')
            .next()
            .unwrap_or("bin")
            .to_ascii_lowercase()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(5)
            .collect();
        if !matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp"
        ) {
            self.report
                .add(format!("image {ext} conservée mais non affichable"));
        }
        let mut data = data.to_vec();
        if let Some([l, t, r, b]) = crop {
            match cropped(&data, [l, t, r, b]) {
                Some(png) => {
                    data = png;
                    ext = "png".into();
                    self.report
                        .add("image rognée (l’original reste dans source/original.docx)".into());
                }
                None => self.report.add("rognage d’image non appliqué".into()),
            }
        }
        let name = format!("media/{}.{ext}", cahier_core::format::sha256_hex(&data));
        self.media
            .entry(name.clone())
            .or_insert_with(|| data.into());
        Some(name)
    }

    fn place_image(
        &mut self,
        src: String,
        size: (f64, f64),
        alt: Option<&str>,
        place: Option<Place>,
        pieces: &mut Vec<Piece>,
    ) {
        let mut img = Image {
            src,
            width: size.0.clamp(1.0, 4000.0),
            height: size.1.clamp(1.0, 4000.0),
            alt: alt
                .filter(|a| !a.is_empty())
                .map(|a| a.chars().take(500).collect()),
            ..Default::default()
        };
        match place {
            None => pieces.push(Piece::Inline(Inline::Image(Box::new(img)))),
            Some(p) if matches!(p.wrap, "square" | "topBottom") => {
                self.report
                    .add("image habillée par le texte : posée dans son propre paragraphe".into());
                let mut b = Block::new(BlockKind::Image(img));
                if p.x > 120.0 {
                    b.par.align = Some("right".into());
                }
                pieces.push(Piece::Block(b));
            }
            Some(p) => {
                img.float = Some(p.value());
                pieces.push(Piece::Inline(Inline::Image(Box::new(img))));
            }
        }
    }

    /// Forme ou zone de texte : objet ancré au paragraphe, ou bloc à sa suite.
    fn place_draw(
        &mut self,
        mut shape: Map<String, Value>,
        place: Option<Place>,
        pieces: &mut Vec<Piece>,
    ) {
        match place {
            Some(p) if matches!(p.wrap, "front" | "behind") => {
                shape.insert("float".into(), p.value());
                pieces.push(Piece::Inline(Inline::Object(json!({ "draw": shape }))));
            }
            _ => {
                if place.is_some() {
                    self.report
                        .add("forme habillée par le texte : posée après son paragraphe".into());
                }
                let t = if shape.contains_key("blocks") {
                    "textbox"
                } else {
                    "shape"
                };
                let mut b = Block::new(BlockKind::Other { t: t.into() });
                b.extra = shape;
                pieces.push(Piece::Block(b));
            }
        }
    }

    pub fn drawing(&mut self, node: Node, context: &Context, pieces: &mut Vec<Piece>) {
        for holder in node.elements() {
            let floating = holder.name() == "anchor";
            let (w, h) = holder
                .child("extent")
                .map_or((0.0, 0.0), |e| (emu(e, "cx"), emu(e, "cy")));
            let place = floating.then(|| anchor(holder, context, w, h));
            let alt = holder
                .child("docPr")
                .and_then(|d| d.at("descr"))
                .map(str::to_string);
            if holder
                .child("docPr")
                .and_then(|d| d.at("hidden"))
                .is_some_and(|v| v == "1")
            {
                self.report.add("objet masqué non repris".into());
                continue;
            }
            let Some(data) = holder.find("graphicData") else {
                self.report.add("dessin vide".into());
                continue;
            };
            let Some(object) = data.elements().into_iter().next() else {
                continue;
            };
            self.graphic(object, (w, h), place, alt.as_deref(), context, pieces);
        }
    }

    fn graphic(
        &mut self,
        object: Node,
        size: (f64, f64),
        place: Option<Place>,
        alt: Option<&str>,
        context: &Context,
        pieces: &mut Vec<Piece>,
    ) {
        match object.name() {
            "pic" => {
                let fill = object.child("blipFill");
                let id = fill
                    .and_then(|f| f.child("blip"))
                    .and_then(|b| b.attribute((R, "embed")).or(b.attribute((R, "link"))));
                let crop = fill
                    .and_then(|f| f.child("srcRect"))
                    .map(|r| ["l", "t", "r", "b"].map(|k| r.num(k).unwrap_or(0.0) / 100_000.0));
                let crop = crop.filter(|c| c.iter().any(|v| *v > 0.001));
                match id.and_then(|id| self.image_part(id, context, crop)) {
                    Some(src) => self.place_image(src, size, alt, place, pieces),
                    None => self.report.add("image introuvable".into()),
                }
            }
            "wsp" => self.shape(object, size, place, context, pieces),
            "wgp" | "grpSp" => self.group(object, size, place, context, pieces, 0),
            "chart" => self.report.add("graphique non repris".into()),
            "relIds" => {
                self.report
                    .add("SmartArt non dessiné (l’original est conservé)".into());
            }
            other => self.report.add(format!("dessin « {other} » non repris")),
        }
    }

    /// Groupe : chaque élément est replacé dans le repère de la page ou du paragraphe.
    fn group(
        &mut self,
        group: Node,
        size: (f64, f64),
        place: Option<Place>,
        context: &Context,
        pieces: &mut Vec<Piece>,
        depth: u8,
    ) {
        if depth > 6 {
            self.report.add("groupe trop imbriqué".into());
            return;
        }
        let xfrm = group.child("grpSpPr").and_then(|p| p.child("xfrm"));
        let pair = |name: &str, a: &str, b: &str| {
            xfrm.and_then(|x| x.child(name))
                .map(|n| (emu(n, a), emu(n, b)))
        };
        let origin = pair("chOff", "x", "y").unwrap_or((0.0, 0.0));
        let inner = pair("chExt", "cx", "cy").unwrap_or(size);
        let scale = (
            if inner.0 > 0.0 { size.0 / inner.0 } else { 1.0 },
            if inner.1 > 0.0 { size.1 / inner.1 } else { 1.0 },
        );
        let base = place.unwrap_or(Place {
            paragraph: true,
            x: 0.0,
            y: 0.0,
            wrap: "front",
        });
        if place.is_none() {
            self.report
                .add("groupe dans le texte : dessiné par-dessus son paragraphe".into());
        }
        for child in group.elements() {
            let properties = match child.name() {
                "wsp" | "pic" => child.child("spPr"),
                "grpSp" => child.child("grpSpPr"),
                "cNvGrpSpPr" | "grpSpPr" | "cNvPr" => continue,
                other => {
                    self.report.add(format!("élément « {other} » d’un groupe"));
                    continue;
                }
            };
            let t = properties.and_then(|p| p.child("xfrm"));
            let off = t
                .and_then(|t| t.child("off"))
                .map_or((0.0, 0.0), |n| (emu(n, "x"), emu(n, "y")));
            let ext = t
                .and_then(|t| t.child("ext"))
                .map_or((0.0, 0.0), |n| (emu(n, "cx"), emu(n, "cy")));
            let size = (ext.0 * scale.0, ext.1 * scale.1);
            let place = Some(Place {
                x: base.x + (off.0 - origin.0) * scale.0,
                y: base.y + (off.1 - origin.1) * scale.1,
                wrap: if base.wrap == "behind" {
                    "behind"
                } else {
                    "front"
                },
                ..base
            });
            match child.name() {
                "grpSp" => self.group(child, size, place, context, pieces, depth + 1),
                _ => self.graphic(child, size, place, None, context, pieces),
            }
        }
    }

    /// Couleur DrawingML, avec ses éclaircissements.
    fn color(&self, holder: Node) -> Option<String> {
        let c = holder
            .elements()
            .into_iter()
            .find(|c| c.name().ends_with("Clr"))?;
        let base = match c.name() {
            "srgbClr" => c.at("val").and_then(props::hex),
            "sysClr" => c.at("lastClr").and_then(props::hex),
            "schemeClr" => {
                let name = match c.at("val")? {
                    "tx1" => "dk1",
                    "bg1" => "lt1",
                    "tx2" => "dk2",
                    "bg2" => "lt2",
                    other => other,
                };
                self.theme.get(name).cloned()
            }
            "prstClr" => Some(match c.at("val") {
                Some("white") => "#FFFFFF".into(),
                _ => "#000000".into(),
            }),
            _ => None,
        }?;
        let mut rgb = cahier_core::charter::rgb(&base)?.map(f64::from);
        for m in c.elements() {
            let v = m.num("val").unwrap_or(100_000.0) / 100_000.0;
            for x in &mut rgb {
                match m.name() {
                    "lumMod" => *x *= v,
                    "lumOff" => *x += 255.0 * v,
                    "shade" => *x *= v,
                    "tint" => *x = 255.0 - (255.0 - *x) * v,
                    _ => {}
                }
            }
        }
        let [r, g, b] = rgb.map(|x| x.clamp(0.0, 255.0) as u8);
        Some(format!("#{r:02X}{g:02X}{b:02X}"))
    }

    fn shape(
        &mut self,
        wsp: Node,
        size: (f64, f64),
        place: Option<Place>,
        context: &Context,
        pieces: &mut Vec<Piece>,
    ) {
        let sp = wsp.child("spPr");
        let xfrm = sp.and_then(|p| p.child("xfrm"));
        let style = wsp.child("style");
        let preset = sp
            .and_then(|p| p.child("prstGeom"))
            .and_then(|g| g.at("prst"))
            .unwrap_or("rect");
        let text = wsp.find("txbxContent");
        let kind = match preset {
            "rect" | "flowChartProcess" => "rect",
            "roundRect" => "roundRect",
            "ellipse" => "ellipse",
            "triangle" => "triangle",
            "line" | "straightConnector1" => "line",
            other => {
                self.report
                    .add(format!("forme « {other} » dessinée en rectangle"));
                "rect"
            }
        };
        if sp.is_some_and(|p| p.child("custGeom").is_some()) {
            self.report.add("forme libre dessinée en rectangle".into());
        }

        // Remplissage et contour : réglage direct, sinon style de la forme.
        let fill = match sp {
            Some(p) if p.child("noFill").is_some() => None,
            Some(p) if p.child("solidFill").is_some() => {
                p.child("solidFill").and_then(|f| self.color(f))
            }
            Some(p) if p.child("gradFill").is_some() => {
                self.report.add("dégradé rendu uni".into());
                p.find("gs").and_then(|g| self.color(g))
            }
            _ => style
                .and_then(|s| s.child("fillRef"))
                .filter(|r| r.at("idx").is_some_and(|i| i != "0"))
                .and_then(|r| self.color(r)),
        };
        let fill = if kind == "line" { None } else { fill };
        let ln = sp.and_then(|p| p.child("ln"));
        let line_ref = style
            .and_then(|s| s.child("lnRef"))
            .filter(|r| r.at("idx").is_some_and(|i| i != "0"));
        let stroke = match ln {
            Some(l) if l.child("noFill").is_some() => None,
            Some(l) if l.child("solidFill").is_some() => {
                l.child("solidFill").and_then(|f| self.color(f))
            }
            _ => line_ref.and_then(|r| self.color(r)),
        };
        let width = ln.and_then(|l| l.num("w")).map(|w| w / EMU).or_else(|| {
            let idx = line_ref?.num("idx")? as usize;
            self.line_widths.get(idx.checked_sub(1)?).copied()
        });
        let flag = |name: &str| xfrm.and_then(|x| x.at(name)).is_some_and(|v| v == "1");
        let end = |name: &str| {
            ln.and_then(|l| l.child(name))
                .and_then(|e| e.at("type"))
                .is_some_and(|t| t != "none")
        };

        let mut m = Map::new();
        m.insert("shape".into(), kind.into());
        m.insert("width".into(), json!(size.0.clamp(0.0, 4000.0)));
        m.insert("height".into(), json!(size.1.clamp(0.0, 4000.0)));
        if let Some(f) = fill {
            m.insert("fill".into(), f.into());
        }
        match stroke {
            Some(s) => {
                m.insert("stroke".into(), s.into());
                m.insert(
                    "strokeWidth".into(),
                    json!(width.unwrap_or(0.75).clamp(0.0, 24.0)),
                );
            }
            None => {
                m.insert("strokeWidth".into(), json!(0));
            }
        }
        for (key, on) in [
            ("flipH", flag("flipH")),
            ("flipV", flag("flipV")),
            ("head", end("headEnd")),
            ("tail", end("tailEnd")),
        ] {
            if on {
                m.insert(key.into(), true.into());
            }
        }
        if let Some(rot) = xfrm.and_then(|x| x.num("rot")).filter(|r| *r != 0.0) {
            m.insert("rot".into(), json!(rot / 60_000.0));
        }
        if let Some(content) = text {
            let body = wsp.child("bodyPr");
            let inset = |name: &str, default: f64| {
                body.and_then(|b| b.num(name))
                    .map_or(default, |v| v / EMU)
                    .clamp(0.0, 200.0)
            };
            m.insert(
                "inset".into(),
                json!([
                    inset("tIns", 3.6),
                    inset("rIns", 7.2),
                    inset("bIns", 3.6),
                    inset("lIns", 7.2)
                ]),
            );
            if let Some(a @ ("ctr" | "b")) = body.and_then(|b| b.at("anchor")) {
                m.insert("anchor".into(), a.into());
            }
            let inner = Context {
                under: None,
                boxed: true,
                depth: context.depth + 1,
                ..context.clone()
            };
            let blocks = self.container(content, &inner);
            m.insert(
                "blocks".into(),
                serde_json::to_value(&blocks).unwrap_or_default(),
            );
        }
        self.place_draw(m, place, pieces);
    }

    /// VML : anciens dessins et images de repli (encre).
    pub fn vml(&mut self, node: Node, context: &Context, pieces: &mut Vec<Piece>) {
        let shapes: Vec<Node> = node
            .descendants()
            .filter(|n| {
                matches!(n.name(), "shape" | "rect" | "line" | "oval" | "roundrect")
                    && !n.ancestors().any(|a| a.name() == "txbxContent")
            })
            .collect();
        if shapes.is_empty() {
            self.report.add("dessin ancien non repris".into());
        }
        for s in shapes {
            let style: std::collections::HashMap<&str, &str> = s
                .at("style")
                .unwrap_or("")
                .split(';')
                .filter_map(|p| p.split_once(':'))
                .map(|(k, v)| (k.trim(), v.trim()))
                .collect();
            let length = |v: &str| -> f64 {
                let split = v
                    .find(|c: char| c.is_ascii_alphabetic() || c == '%')
                    .unwrap_or(v.len());
                let n = number(&v[..split]).unwrap_or(0.0);
                match &v[split..] {
                    "in" => n * 72.0,
                    "cm" => n * 28.35,
                    "mm" => n * 2.835,
                    "px" => n * 0.75,
                    _ => n,
                }
            };
            let get = |k: &str| style.get(k).map_or(0.0, |v| length(v));
            let (mut x, mut y) = (get("margin-left"), get("margin-top"));
            let (mut w, mut h) = (get("width"), get("height"));
            let mut flip = false;
            if s.name() == "line" {
                let point = |k: &str| {
                    s.at(k)
                        .and_then(|v| v.split_once(','))
                        .map_or((0.0, 0.0), |(a, b)| (length(a), length(b)))
                };
                let (a, b) = (point("from"), point("to"));
                (x, y) = (a.0.min(b.0), a.1.min(b.1));
                (w, h) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
                flip = (b.0 - a.0) * (b.1 - a.1) < 0.0;
            }
            let absolute = style.get("position") == Some(&"absolute");
            let place = absolute.then(|| {
                let from = |k: &str| style.get(k).copied().unwrap_or("text");
                let paragraph = from("mso-position-vertical-relative") == "text"
                    || from("mso-position-vertical-relative") == "line";
                if !paragraph {
                    y += if from("mso-position-vertical-relative") == "page" {
                        0.0
                    } else {
                        context.page.margins[0]
                    };
                    if from("mso-position-horizontal-relative") != "page" {
                        x += context.page.margins[3];
                    }
                }
                Place {
                    paragraph,
                    x,
                    y,
                    wrap: "front",
                }
            });
            if let Some(id) = s.child("imagedata").and_then(|d| d.attribute((R, "id"))) {
                match self.image_part(id, context, None) {
                    Some(src) => self.place_image(src, (w, h), None, place, pieces),
                    None => self.report.add("image introuvable".into()),
                }
                continue;
            }
            let mut m = Map::new();
            let kind = match s.name() {
                "line" => "line",
                "oval" => "ellipse",
                "roundrect" => "roundRect",
                _ => "rect",
            };
            let text = s.find("txbxContent");
            if kind == "rect" && s.name() == "shape" && text.is_none() {
                self.report.add("forme ancienne non reprise".into());
                continue;
            }
            m.insert("shape".into(), kind.into());
            m.insert("width".into(), json!(w.clamp(0.0, 4000.0)));
            m.insert("height".into(), json!(h.clamp(0.0, 4000.0)));
            if s.at("stroked") != Some("f") {
                m.insert("stroke".into(), "#000000".into());
                m.insert("strokeWidth".into(), json!(0.75));
            } else {
                m.insert("strokeWidth".into(), json!(0));
            }
            if flip {
                m.insert("flipV".into(), true.into());
            }
            if let Some(content) = text {
                let inner = Context {
                    under: None,
                    boxed: true,
                    depth: context.depth + 1,
                    ..context.clone()
                };
                let blocks = self.container(content, &inner);
                m.insert(
                    "blocks".into(),
                    serde_json::to_value(&blocks).unwrap_or_default(),
                );
            }
            self.place_draw(m, place, pieces);
        }
    }
}

/// Rogne une image ; `None` si elle ne se décode pas.
fn cropped(data: &[u8], [l, t, r, b]: [f64; 4]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(data).ok()?;
    let (w, h) = (f64::from(img.width()), f64::from(img.height()));
    let x = (w * l.clamp(0.0, 0.99)) as u32;
    let y = (h * t.clamp(0.0, 0.99)) as u32;
    let cw = (w * (1.0 - l - r).clamp(0.01, 1.0)) as u32;
    let ch = (h * (1.0 - t - b).clamp(0.01, 1.0)) as u32;
    let part = img.crop_imm(x, y, cw.max(1), ch.max(1));
    let mut out = std::io::Cursor::new(Vec::new());
    part.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}
