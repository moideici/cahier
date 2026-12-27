//! Les images : préparation d'un fichier ou du presse-papiers, sélection, poignées, rognage,
//! déplacement à la souris. Toute modification du document passe par le registre de commandes.

use std::io::Cursor;
use std::path::Path;

use cahier_core::edit::{ImageRef, wrap_of};
use cahier_core::{BlockKind, Pos, Registry, Selection};
use cahier_layout::{PlacedImage, Zone};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, metadata::Orientation};
use serde_json::{Value, json};
use vello_cpu::kurbo::BezPath;

use crate::canvas::{Canvas, R};
use crate::scene::Tab;
use crate::{App, Modifiers, theme};

/// Au-delà, une image est réduite à l'insertion (grand côté, en pixels).
const MAX_SIDE: u32 = 2400;
const MAX_BYTES: u64 = 80 * 1024 * 1024;
/// Rayon de saisie d'une poignée, en pixels logiques.
const GRIP: f32 = 7.0;
/// Distance de la poignée de rotation au-dessus du cadre.
const STEM: f32 = 24.0;

/// Une image prête pour `insert.image` : octets, extension, taille naturelle en points.
pub struct Prepared {
    pub data: Vec<u8>,
    pub ext: &'static str,
    pub width: f64,
    pub height: f64,
}

impl Prepared {
    fn params(&self) -> Value {
        json!({
            "data": cahier_core::base64::encode(&self.data), "ext": self.ext,
            "width": self.width, "height": self.height,
        })
    }
}

fn ext_of(format: ImageFormat) -> Option<&'static str> {
    Some(match format {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Gif => "gif",
        ImageFormat::Bmp => "bmp",
        ImageFormat::WebP => "webp",
        _ => return None,
    })
}

fn encode(img: &DynamicImage, jpeg: bool) -> Result<(Vec<u8>, &'static str), String> {
    let mut out = Cursor::new(Vec::new());
    if jpeg {
        let rgb = img.to_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 87)
            .encode_image(&rgb)
            .map_err(|e| format!("Image illisible : {e}"))?;
        return Ok((out.into_inner(), "jpg"));
    }
    img.write_to(&mut out, ImageFormat::Png)
        .map_err(|e| format!("Image illisible : {e}"))?;
    Ok((out.into_inner(), "png"))
}

fn opaque(img: &DynamicImage) -> bool {
    !img.color().has_alpha() || img.to_rgba8().pixels().all(|p| p.0[3] == 255)
}

fn decode(data: &[u8]) -> Result<(DynamicImage, ImageFormat, Orientation), String> {
    let unreadable = "Formats acceptés : PNG, JPEG, WebP, GIF, BMP, SVG";
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|_| unreadable)?;
    let format = reader.format().ok_or(unreadable)?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(16_000), Some(16_000));
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| unreadable)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let img = DynamicImage::from_decoder(decoder).map_err(|_| unreadable)?;
    Ok((img, format, orientation))
}

/// Un SVG est tramé à l'insertion : le document garde des pixels, lisibles partout.
fn rasterize_svg(data: &[u8]) -> Result<Prepared, String> {
    let mut options = resvg::usvg::Options::default();
    options.fontdb_mut().load_system_fonts();
    // Ni fichier ni réseau : un SVG ne va rien chercher hors de lui.
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    let tree =
        resvg::usvg::Tree::from_data(data, &options).map_err(|e| format!("SVG illisible : {e}"))?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let k = (MAX_SIDE as f32 / w.max(h)).min(3.0);
    let (pw, ph) = ((w * k).round().max(1.0), (h * k).round().max(1.0));
    let mut pix = resvg::tiny_skia::Pixmap::new(pw as u32, ph as u32).ok_or("SVG trop grand")?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(k, k),
        &mut pix.as_mut(),
    );
    let data = pix
        .encode_png()
        .map_err(|e| format!("SVG illisible : {e}"))?;
    Ok(Prepared {
        data,
        ext: "png",
        width: f64::from(w) * 0.75,
        height: f64::from(h) * 0.75,
    })
}

/// Lit une image : remise à l'endroit (photos de téléphone), réduite si elle est très grande.
pub fn prepare(data: Vec<u8>) -> Result<Prepared, String> {
    let head = String::from_utf8_lossy(&data[..data.len().min(600)]);
    let head = head.trim_start_matches('\u{feff}').trim_start();
    if head.starts_with("<svg") || head.starts_with("<?xml") && head.contains("<svg") {
        return rasterize_svg(&data);
    }
    let (mut img, format, orientation) = decode(&data)?;
    img.apply_orientation(orientation);
    let (w, h) = (img.width(), img.height());
    let natural = (f64::from(w) * 0.75, f64::from(h) * 0.75);
    let keep = orientation == Orientation::NoTransforms && w.max(h) <= MAX_SIDE;
    let (data, ext) = match ext_of(format).filter(|_| keep) {
        Some(ext) => (data, ext),
        None => {
            if w.max(h) > MAX_SIDE {
                img = img.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Lanczos3);
            }
            let photo = format == ImageFormat::Jpeg;
            let (mut out, mut ext) = encode(&img, photo)?;
            // Une grande capture opaque pèse lourd en PNG.
            if !photo && out.len() > 1_500_000 && opaque(&img) {
                (out, ext) = encode(&img, true)?;
            }
            (out, ext)
        }
    };
    Ok(Prepared {
        data,
        ext,
        width: natural.0,
        height: natural.1,
    })
}

pub fn prepare_file(path: &Path) -> Result<Prepared, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("Fichier illisible : {e}"))?;
    if size.len() > MAX_BYTES {
        return Err("Image de plus de 80 Mo".into());
    }
    prepare(std::fs::read(path).map_err(|e| format!("Fichier illisible : {e}"))?)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grab {
    /// Poignée `(sx, sy)` : −1, 0 ou 1 sur chaque axe.
    Resize(i8, i8),
    Crop(i8, i8),
    Rotate,
    Move,
}

pub(crate) const HANDLES: [(i8, i8); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
];

pub(crate) struct Drag {
    grab: Grab,
    image: PlacedImage,
    start: (f32, f32),
    now: (f32, f32),
    shift: bool,
    moved: bool,
}

/// La forme que prend la souris au-dessus d'une image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    Move,
    Horizontal,
    Vertical,
    Falling,
    Rising,
    Rotate,
}

/// Ce que les menus et le ruban font d'une image sélectionnée.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PictureAction {
    Wrap(&'static str),
    Align(&'static str),
    /// Quart de tour (90 ou −90), ou 0 pour remettre droit.
    Turn(i16),
    Crop,
    Reset,
    Compress,
    Replace,
    SaveAs,
    Delete,
    /// Insertion depuis un fichier, puis depuis le presse-papiers.
    FromFile,
    FromClipboard,
}

/// Cadre d'une image à l'écran : centre, taille, angle.
#[derive(Clone, Copy)]
struct Frame {
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
    rot: f32,
}

impl Frame {
    /// Point donné dans le repère de l'image, depuis son centre.
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let (s, c) = self.rot.to_radians().sin_cos();
        (self.cx + x * c - y * s, self.cy + x * s + y * c)
    }

    /// L'inverse : un point de l'écran dans le repère de l'image.
    fn local(&self, x: f32, y: f32) -> (f32, f32) {
        let (s, c) = self.rot.to_radians().sin_cos();
        let (dx, dy) = (x - self.cx, y - self.cy);
        (dx * c + dy * s, -dx * s + dy * c)
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        let (x, y) = self.local(x, y);
        x.abs() <= self.w / 2.0 && y.abs() <= self.h / 2.0
    }

    fn path(&self) -> BezPath {
        let mut p = BezPath::new();
        for (i, (sx, sy)) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .into_iter()
            .enumerate()
        {
            let (x, y) = self.at(sx * self.w / 2.0, sy * self.h / 2.0);
            let pt = (f64::from(x), f64::from(y));
            if i == 0 {
                p.move_to(pt);
            } else {
                p.line_to(pt);
            }
        }
        p.close_path();
        p
    }
}

/// Une image après un geste : cadre en points de la page, angle, rognage.
struct Proposed {
    page: usize,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rot: f32,
    crop: [f32; 4],
}

impl App {
    /// Les images qu'on peut saisir : celles de la zone où l'on écrit.
    fn reachable(&mut self) -> Vec<PlacedImage> {
        let layout = self.layout_now();
        let margin = self.editor.in_margin();
        layout
            .images
            .iter()
            .filter(|i| {
                self.editor.image(&i.block, i.offset).is_some()
                    && self.editor.doc.path(&i.block).is_some_and(|p| {
                        use cahier_core::position::Root;
                        matches!(p.root, Root::Header(_) | Root::Footer(_)) == margin
                    })
            })
            .cloned()
            .collect()
    }

    pub(crate) fn placed_selected(&mut self) -> Option<PlacedImage> {
        let r = self.editor.selected_image()?;
        self.reachable()
            .into_iter()
            .find(|i| i.block == r.block && i.offset == r.offset)
    }

    fn frame_of(&mut self, page: usize, x: f32, y: f32, w: f32, h: f32, rot: f32) -> Option<Frame> {
        let r = *self.page_rects().get(page)?;
        let k = self.ppt();
        Some(Frame {
            cx: r.x + (x + w / 2.0) * k,
            cy: r.y + (y + h / 2.0) * k,
            w: w * k,
            h: h * k,
            rot,
        })
    }

    fn frame(&mut self, i: &PlacedImage) -> Option<Frame> {
        self.frame_of(i.page, i.rect.x, i.rect.y, i.rect.w, i.rect.h, i.rot)
    }

    /// Centre à l'écran d'une image, par son rang de dessin (essais).
    pub fn image_point(&mut self, index: usize) -> Option<(f32, f32)> {
        let i = self.reachable().get(index).cloned()?;
        let f = self.frame(&i)?;
        Some((f.cx, f.cy))
    }

    /// Position à l'écran d'une poignée de l'image sélectionnée ; `(0, -2)` : la rotation.
    pub fn handle_point(&mut self, sx: i8, sy: i8) -> Option<(f32, f32)> {
        let i = self.placed_selected()?;
        let f = self.frame(&i)?;
        Some(if sy == -2 {
            f.at(0.0, -f.h / 2.0 - STEM)
        } else {
            f.at(f32::from(sx) * f.w / 2.0, f32::from(sy) * f.h / 2.0)
        })
    }

    /// L'image sous un point. Derrière le texte, elle ne prend le clic que là où il n'y a pas
    /// de texte.
    pub(crate) fn image_at(&mut self, x: f32, y: f32) -> Option<PlacedImage> {
        if !self.doc_area().contains(x, y) {
            return None;
        }
        let found = self
            .reachable()
            .into_iter()
            .rev()
            .find(|i| self.frame(i).is_some_and(|f| f.contains(x, y)))?;
        let behind = self
            .editor
            .image(&found.block, found.offset)
            .is_some_and(|i| wrap_of(i) == "behind");
        if behind && self.text_under(x, y) {
            return None;
        }
        Some(found)
    }

    fn text_under(&mut self, x: f32, y: f32) -> bool {
        let rects = self.page_rects();
        let layout = self.layout_now();
        let k = self.ppt();
        layout.lines.iter().any(|l| {
            let Some(r) = rects.get(l.page) else {
                return false;
            };
            let (px, py) = ((x - r.x) / k, (y - r.y) / k);
            let ends = l.stops.first().zip(l.stops.last());
            py >= l.top
                && py <= l.bottom
                && ends.is_some_and(|(a, b)| b.1 > a.1 && px >= a.1 && px <= b.1)
        })
    }

    fn grab_at(&mut self, x: f32, y: f32) -> Option<(Grab, PlacedImage)> {
        let i = self.placed_selected()?;
        let f = self.frame(&i)?;
        let near = |p: (f32, f32)| (p.0 - x).abs() <= GRIP && (p.1 - y).abs() <= GRIP;
        if !self.cropping && near(f.at(0.0, -f.h / 2.0 - STEM)) {
            return Some((Grab::Rotate, i));
        }
        for (sx, sy) in HANDLES {
            if near(f.at(f32::from(sx) * f.w / 2.0, f32::from(sy) * f.h / 2.0)) {
                let grab = if self.cropping {
                    Grab::Crop(sx, sy)
                } else {
                    Grab::Resize(sx, sy)
                };
                return Some((grab, i));
            }
        }
        None
    }

    /// Bouton enfoncé dans le document : poignée ou image. `false` : l'affaire du texte.
    pub(crate) fn picture_down(&mut self, x: f32, y: f32, mods: Modifiers, clicks: u8) -> bool {
        let found = self.grab_at(x, y).or_else(|| {
            let i = self.image_at(x, y)?;
            Some((Grab::Move, i))
        });
        let Some((grab, image)) = found else {
            self.cropping = false;
            return false;
        };
        let target = ImageRef {
            block: image.block.clone(),
            offset: image.offset,
        };
        if self.editor.selected_image().as_ref() != Some(&target) {
            self.cropping = false;
            self.editor.set_selection(target.selection());
            self.follow_context(false);
        }
        if clicks == 2 {
            self.tab = Tab::Picture;
            self.ribbon = true;
        }
        self.search_focus = false;
        self.picture = Some(Drag {
            grab,
            image,
            start: (x, y),
            now: (x, y),
            shift: mods.shift,
            moved: false,
        });
        true
    }

    pub(crate) fn picture_drag(&mut self, x: f32, y: f32, mods: Modifiers) {
        if let Some(d) = &mut self.picture {
            d.now = (x, y);
            d.shift = mods.shift;
            d.moved |= (x - d.start.0).abs() > 2.0 || (y - d.start.1).abs() > 2.0;
        }
    }

    fn proposed(&mut self, d: &Drag) -> Option<Proposed> {
        let i = &d.image;
        let k = self.ppt();
        let frame = self.frame(i)?;
        let mut p = Proposed {
            page: i.page,
            x: i.rect.x,
            y: i.rect.y,
            w: i.rect.w,
            h: i.rect.h,
            rot: i.rot,
            crop: i.crop,
        };
        // Déplacement de la souris dans le repère de l'image, en points.
        let (ax, ay) = frame.local(d.start.0, d.start.1);
        let (bx, by) = frame.local(d.now.0, d.now.1);
        let (dx, dy) = ((bx - ax) / k, (by - ay) / k);
        // Le centre suit le bord tiré : le bord d'en face ne bouge pas.
        let recenter = |p: &mut Proposed, shift_x: f32, shift_y: f32, w: f32, h: f32| {
            let (s, c) = p.rot.to_radians().sin_cos();
            let cx = p.x + p.w / 2.0 + shift_x * c - shift_y * s;
            let cy = p.y + p.h / 2.0 + shift_x * s + shift_y * c;
            (p.x, p.y, p.w, p.h) = (cx - w / 2.0, cy - h / 2.0, w, h);
        };
        match d.grab {
            Grab::Resize(sx, sy) => {
                let (fx, fy) = (f32::from(sx), f32::from(sy));
                let mut w = (p.w + fx * dx).max(12.0);
                let mut h = (p.h + fy * dy).max(12.0);
                // Aux coins, les proportions sont gardées ; Maj les libère.
                if sx != 0 && sy != 0 && !d.shift {
                    let (kx, ky) = (w / p.w, h / p.h);
                    let k = if (kx - 1.0).abs() > (ky - 1.0).abs() {
                        kx
                    } else {
                        ky
                    };
                    let k = k.max(12.0 / p.w.min(p.h));
                    (w, h) = (p.w * k, p.h * k);
                }
                let (mx, my) = (fx * (w - p.w) / 2.0, fy * (h - p.h) / 2.0);
                recenter(&mut p, mx, my, w, h);
            }
            Grab::Crop(sx, sy) => {
                let full = (
                    p.w / (1.0 - p.crop[0] - p.crop[2]),
                    p.h / (1.0 - p.crop[1] - p.crop[3]),
                );
                let mut c = p.crop;
                // Gauche et haut : indices 0 et 1 ; droite et bas : 2 et 3.
                let edge = |c: &mut [f32; 4], at: usize, other: usize, delta: f32| {
                    c[at] = (c[at] + delta).clamp(0.0, 0.95 - c[other]);
                };
                match sx {
                    -1 => edge(&mut c, 0, 2, dx / full.0),
                    1 => edge(&mut c, 2, 0, -dx / full.0),
                    _ => {}
                }
                match sy {
                    -1 => edge(&mut c, 1, 3, dy / full.1),
                    1 => edge(&mut c, 3, 1, -dy / full.1),
                    _ => {}
                }
                let w = full.0 * (1.0 - c[0] - c[2]);
                let h = full.1 * (1.0 - c[1] - c[3]);
                let mx = ((c[0] - p.crop[0]) - (c[2] - p.crop[2])) * full.0 / 2.0;
                let my = ((c[1] - p.crop[1]) - (c[3] - p.crop[3])) * full.1 / 2.0;
                p.crop = c;
                recenter(&mut p, mx, my, w, h);
            }
            Grab::Rotate => {
                let angle = (d.now.1 - frame.cy).atan2(d.now.0 - frame.cx).to_degrees() + 90.0;
                let mut a = angle.rem_euclid(360.0);
                // Maj : par crans de 15° ; sinon aimanté aux angles droits.
                if d.shift {
                    a = (a / 15.0).round() * 15.0;
                } else if (a / 90.0 - (a / 90.0).round()).abs() * 90.0 < 3.0 {
                    a = (a / 90.0).round() * 90.0;
                }
                p.rot = a.rem_euclid(360.0).round();
            }
            Grab::Move => {
                // La page sous la souris, et le point saisi qui la suit.
                let rects = self.page_rects();
                let from = *rects.get(i.page)?;
                let to = rects
                    .iter()
                    .position(|r| d.now.1 >= r.y && d.now.1 <= r.bottom())
                    .unwrap_or(i.page);
                let at = rects[to];
                let grab = (
                    (d.start.0 - from.x) / k - i.rect.x,
                    (d.start.1 - from.y) / k - i.rect.y,
                );
                p.page = to;
                p.x = (d.now.0 - at.x) / k - grab.0;
                p.y = (d.now.1 - at.y) / k - grab.1;
            }
        }
        Some(p)
    }

    /// Bouton relâché : le geste devient une commande, en un seul pas d'annulation.
    pub(crate) fn picture_up(&mut self) {
        let Some(d) = self.picture.take() else {
            return;
        };
        if !d.moved {
            return;
        }
        let Some(p) = self.proposed(&d) else { return };
        let (block, offset) = (d.image.block.clone(), d.image.offset);
        let Some(img) = self.editor.image(&block, offset).cloned() else {
            return;
        };
        match d.grab {
            Grab::Resize(..) | Grab::Crop(..) => {
                let mut props = json!({"width": p.w, "height": p.h});
                if matches!(d.grab, Grab::Crop(..)) {
                    props["crop"] = json!(p.crop);
                }
                if let Some(f) = &img.float {
                    let (ox, oy) = (p.x - d.image.rect.x, p.y - d.image.rect.y);
                    props["x"] = json!(f["x"].as_f64().unwrap_or(0.0) + f64::from(ox));
                    props["y"] = json!(f["y"].as_f64().unwrap_or(0.0) + f64::from(oy));
                }
                self.set_image(&props);
            }
            Grab::Rotate => self.set_image(&json!({"rot": p.rot})),
            Grab::Move => self.move_image(&d, &p),
        }
    }

    fn move_image(&mut self, d: &Drag, p: &Proposed) {
        let (block, offset) = (d.image.block.clone(), d.image.offset);
        let Some(img) = self.editor.image(&block, offset).cloned() else {
            return;
        };
        let Some(float) = img.float else {
            // Alignée sur le texte : elle va là où la souris la pose, dans le texte.
            if let Some(to) = self.pos_at(d.now.0, d.now.1)
                && to.math.is_none()
                && (offset.is_some() || to.block != block)
            {
                let mut params = json!({"block": block, "to": to});
                if let Some(n) = offset {
                    params["offset"] = n.into();
                }
                self.act("image.move", &params);
            }
            return;
        };
        if offset.is_none() && float["rel"] == "column" {
            self.reanchor(&block, p);
            return;
        }
        let (dx, dy) = (p.x - d.image.rect.x, p.y - d.image.rect.y);
        self.set_image(&json!({
            "x": float["x"].as_f64().unwrap_or(0.0) + f64::from(dx),
            "y": float["y"].as_f64().unwrap_or(0.0) + f64::from(dy),
        }));
    }

    /// Comme Word, une image flottante s'ancre au paragraphe près duquel on la lâche.
    fn reanchor(&mut self, block: &str, p: &Proposed) {
        let layout = self.layout_now();
        let mut seen: Vec<&str> = Vec::new();
        let mut anchor: Option<(String, f32, f32)> = None;
        for l in &layout.lines {
            if l.page != p.page || l.zone != Zone::Body || seen.contains(&l.block.as_str()) {
                continue;
            }
            seen.push(&l.block);
            let text = self
                .editor
                .doc
                .block(&l.block)
                .is_some_and(|b| matches!(b.kind, BlockKind::Paragraph { .. }))
                && self
                    .editor
                    .doc
                    .path(&l.block)
                    .is_some_and(|x| x.cells.is_empty());
            if !text {
                continue;
            }
            if anchor.is_none() || l.top <= p.y + 6.0 {
                anchor = Some((l.block.clone(), l.x0, l.top));
            }
        }
        let Some((target, left, top)) = anchor else {
            return;
        };
        let props = json!({"x": p.x - left, "y": (p.y - top).max(0.0)});
        let moved = json!({"block": block, "to": Pos::new(&target, 0)});
        let set = json!({"block": block, "props": props});
        let done = self.editor.batch(|e| {
            Registry.run(e, "image.move", &moved)?;
            Registry.run(e, "image.set", &set)
        });
        if let Err(e) = done {
            self.message = Some(e.to_string());
        }
    }

    /// `image.set` sur l'image sélectionnée.
    pub(crate) fn set_image(&mut self, props: &Value) {
        let Some(r) = self.editor.selected_image() else {
            return;
        };
        let mut params = json!({"block": r.block, "props": props});
        if let Some(n) = r.offset {
            params["offset"] = n.into();
        }
        self.act("image.set", &params);
    }

    pub(crate) fn picture_pointer(&mut self, x: f32, y: f32) -> Option<Pointer> {
        let grab = self
            .picture
            .as_ref()
            .map(|d| d.grab)
            .or_else(|| self.grab_at(x, y).map(|g| g.0));
        let rot = self.placed_selected().map_or(0.0, |i| i.rot);
        Some(match grab {
            Some(Grab::Rotate) => Pointer::Rotate,
            Some(Grab::Move) => Pointer::Move,
            Some(Grab::Resize(sx, sy) | Grab::Crop(sx, sy)) => {
                // L'angle de la poignée, rotation de l'image comprise.
                let a = f32::from(sy).atan2(f32::from(sx)).to_degrees() + rot;
                match ((a.rem_euclid(180.0) / 45.0).round() as i32) % 4 {
                    0 => Pointer::Horizontal,
                    1 => Pointer::Falling,
                    2 => Pointer::Vertical,
                    _ => Pointer::Rising,
                }
            }
            None => {
                self.image_at(x, y)?;
                Pointer::Move
            }
        })
    }

    /// Poignées de l'image sélectionnée, et aperçu du geste en cours.
    pub(crate) fn paint_picture(&mut self, c: &mut Canvas) {
        let Some(image) = self.placed_selected() else {
            return;
        };
        let Some(mut f) = self.frame(&image) else {
            return;
        };
        let area = self.doc_area();
        c.push_clip(area);
        if let Some(d) = self.picture.take() {
            if d.moved
                && let Some(p) = self.proposed(&d)
                && let Some(ghost) = self.frame_of(p.page, p.x, p.y, p.w, p.h, p.rot)
            {
                c.fill_path(&ghost.path(), [0x19, 0x32, 0x5B, 26]);
                c.stroke_path(&ghost.path(), 1.0, theme::ROSE);
                let floating = self
                    .editor
                    .image(&d.image.block, d.image.offset)
                    .is_some_and(|i| i.float.is_some());
                // Aligné sur le texte : un repère montre où l'image ira.
                if d.grab == Grab::Move && !floating {
                    self.paint_drop_caret(c, d.now);
                }
                f = ghost;
            }
            self.picture = Some(d);
        }
        c.stroke_path(&f.path(), 1.0, theme::NAVY);
        if !self.cropping {
            let (top, knob) = (f.at(0.0, -f.h / 2.0), f.at(0.0, -f.h / 2.0 - STEM));
            let mut stem = BezPath::new();
            stem.move_to((f64::from(top.0), f64::from(top.1)));
            stem.line_to((f64::from(knob.0), f64::from(knob.1)));
            c.stroke_path(&stem, 1.0, theme::NAVY);
            let r = R::new(knob.0 - 9.0, knob.1 - 9.0, 18.0, 18.0);
            c.round(r, 9.0, theme::PAPER);
            c.frame(r, 9.0, theme::NAVY);
            c.icon("rotate-cw", r.x + 3.0, r.y + 3.0, 12.0, theme::NAVY);
        }
        for (sx, sy) in HANDLES {
            let (fx, fy) = (f32::from(sx), f32::from(sy));
            let (x, y) = f.at(fx * f.w / 2.0, fy * f.h / 2.0);
            if self.cropping {
                // Équerres noires de Word, tournées avec l'image.
                let mut mark = BezPath::new();
                let pt = |dx: f32, dy: f32| {
                    let (x, y) = f.at(fx * f.w / 2.0 + dx, fy * f.h / 2.0 + dy);
                    (f64::from(x), f64::from(y))
                };
                const L: f32 = 10.0;
                match (sx, sy) {
                    (0, _) => {
                        mark.move_to(pt(-L, 0.0));
                        mark.line_to(pt(L, 0.0));
                    }
                    (_, 0) => {
                        mark.move_to(pt(0.0, -L));
                        mark.line_to(pt(0.0, L));
                    }
                    _ => {
                        mark.move_to(pt(-fx * L * 1.4, 0.0));
                        mark.line_to(pt(0.0, 0.0));
                        mark.line_to(pt(0.0, -fy * L * 1.4));
                    }
                }
                c.stroke_path(&mark, 3.5, theme::INK);
            } else {
                let r = R::new(x - 4.5, y - 4.5, 9.0, 9.0);
                c.round(r, if sx != 0 && sy != 0 { 4.5 } else { 1.5 }, theme::PAPER);
                c.frame(r, if sx != 0 && sy != 0 { 4.5 } else { 1.5 }, theme::NAVY);
            }
        }
        c.pop_clip();
    }

    fn paint_drop_caret(&mut self, c: &mut Canvas, at: (f32, f32)) {
        let rects = self.page_rects();
        let layout = self.layout_now();
        let k = self.ppt();
        let Some(to) = self.pos_at(at.0, at.1) else {
            return;
        };
        if let Some(caret) = layout.caret(&to)
            && let Some(r) = rects.get(caret.page)
        {
            let bar = R::new(
                r.x + caret.x * k,
                r.y + caret.top * k,
                2.0,
                (caret.bottom - caret.top) * k,
            );
            c.rect(bar, theme::ROSE);
        }
    }

    /// Touches sur une image sélectionnée. `true` : traitée.
    pub(crate) fn picture_key(&mut self, key: &str, mods: Modifiers) -> bool {
        let Some(r) = self.editor.selected_image() else {
            return false;
        };
        if mods.ctrl || mods.alt {
            return false;
        }
        let float = self
            .editor
            .image(&r.block, r.offset)
            .and_then(|i| i.float.clone());
        match key {
            "Entrée" if self.cropping => self.cropping = false,
            "Suppr" | "Retour arrière" => self.picture_action(PictureAction::Delete),
            "Gauche" | "Droite" | "Haut" | "Bas" if float.is_some() => {
                let f = float.unwrap_or_default();
                let step = if mods.shift { 10.0 } else { 1.0 };
                let (dx, dy) = match key {
                    "Gauche" => (-step, 0.0),
                    "Droite" => (step, 0.0),
                    "Haut" => (0.0, -step),
                    _ => (0.0, step),
                };
                self.set_image(&json!({
                    "x": f["x"].as_f64().unwrap_or(0.0) + dx,
                    "y": f["y"].as_f64().unwrap_or(0.0) + dy,
                }));
            }
            _ => return false,
        }
        true
    }

    /// Avant d'écrire : une image posée dans son propre bloc n'est pas remplacée par la frappe.
    pub(crate) fn leave_picture(&mut self) {
        let Some(r) = self.editor.selected_image() else {
            return;
        };
        if r.offset.is_some() {
            return;
        }
        let leaves = self.editor.doc.leaves_of(&r.block);
        let next = leaves
            .iter()
            .position(|b| b.id == r.block)
            .and_then(|i| leaves.get(i + 1))
            .filter(|b| b.content().is_some())
            .map(|b| b.id.clone());
        match next {
            Some(id) => self
                .editor
                .set_selection(Selection::caret(Pos::new(&id, 0))),
            None => {
                self.editor
                    .set_selection(Selection::caret(Pos::new(&r.block, 1)));
                self.act("text.split_paragraph", &Value::Null);
            }
        }
        self.cropping = false;
    }

    /// Avant d'insérer : ce qui arrive se pose après l'image sélectionnée, sans l'écraser.
    pub(crate) fn past_picture(&mut self) {
        match self.editor.selected_image() {
            Some(r) if r.offset.is_some() => {
                let end = r.selection().focus;
                self.editor.set_selection(Selection::caret(end));
            }
            Some(_) => self.leave_picture(),
            None => {}
        }
    }

    pub(crate) fn picture_action(&mut self, action: PictureAction) {
        self.menu = None;
        match action {
            PictureAction::FromFile => {
                if let Some(path) = self.host.pick_open(true) {
                    self.insert_file(&path);
                }
                return;
            }
            PictureAction::FromClipboard => {
                if !self.paste_picture() {
                    self.message = Some("Aucune image dans le presse-papiers".into());
                }
                return;
            }
            _ => {}
        }
        let Some(r) = self.editor.selected_image() else {
            return;
        };
        let Some(img) = self.editor.image(&r.block, r.offset).cloned() else {
            return;
        };
        let mut at = json!({"block": r.block});
        if let Some(n) = r.offset {
            at["offset"] = n.into();
        }
        match action {
            PictureAction::Wrap(w) => {
                let mut props = json!({"wrap": w});
                // Une image en ligne qui se met à flotter reste à peu près à sa place.
                if img.float.is_none()
                    && w != "inline"
                    && r.offset.is_some()
                    && let Some(p) = self.placed_selected()
                {
                    let left = self.editor.doc.sections[self.editor.section_index()]
                        .page
                        .margins[3];
                    props["x"] = json!((f64::from(p.rect.x) - left).max(0.0));
                }
                self.set_image(&props);
            }
            PictureAction::Align(a) => self.set_image(&json!({"align": a})),
            PictureAction::Turn(0) => self.set_image(&json!({"rot": 0})),
            PictureAction::Turn(by) => {
                let rot = img.extra.get("rot").and_then(Value::as_f64).unwrap_or(0.0);
                self.set_image(&json!({"rot": rot + f64::from(by)}));
            }
            PictureAction::Crop => {
                self.cropping = !self.cropping;
            }
            PictureAction::Reset => {
                self.cropping = false;
                let mut props = json!({"rot": 0, "crop": null});
                if let Some((w, h)) = self.natural_size(&img.src) {
                    let max = self.editor.doc.sections[self.editor.section_index()]
                        .page
                        .text_width();
                    let k = (max / w).min(1.0);
                    props["width"] = json!(w * k);
                    props["height"] = json!(h * k);
                }
                self.set_image(&props);
            }
            PictureAction::Compress => self.compress(&img.src, img.width, at),
            PictureAction::Replace => {
                let Some(path) = self.host.pick_open(true) else {
                    return;
                };
                match prepare_file(&path) {
                    Ok(p) => {
                        let mut params = p.params();
                        params["block"] = at["block"].clone();
                        if let Some(n) = r.offset {
                            params["offset"] = n.into();
                        }
                        self.act("image.replace", &params);
                    }
                    Err(e) => self.message = Some(e),
                }
            }
            PictureAction::SaveAs => self.save_picture(&img.src),
            PictureAction::Delete => {
                self.cropping = false;
                self.act("image.delete", &at);
                self.follow_context(false);
            }
            PictureAction::FromFile | PictureAction::FromClipboard => {}
        }
    }

    /// Taille d'origine en points.
    fn natural_size(&self, src: &str) -> Option<(f64, f64)> {
        let data = self.editor.doc.media.get(src)?;
        let (w, h) = ImageReader::new(Cursor::new(&data[..]))
            .with_guessed_format()
            .ok()?
            .into_dimensions()
            .ok()?;
        Some((f64::from(w) * 0.75, f64::from(h) * 0.75))
    }

    /// Ramène l'image à 220 points par pouce de sa taille affichée.
    fn compress(&mut self, src: &str, width: f64, at: Value) {
        let Some(data) = self.editor.doc.media.get(src).cloned() else {
            return;
        };
        let done = (|| -> Result<Option<(Vec<u8>, &'static str)>, String> {
            let (img, format, _) = decode(&data)?;
            let kept = at["block"]
                .as_str()
                .and_then(|b| {
                    let n = at["offset"].as_u64().map(|n| n as usize);
                    self.editor.image(b, n)
                })
                .map_or(1.0, |i| {
                    let c = cahier_layout::Look::of(i, None).crop;
                    f64::from(1.0 - c[0] - c[2])
                });
            let target = (width / 72.0 * 220.0 / kept.max(0.05)).round() as u32;
            if f64::from(img.width()) <= f64::from(target) * 1.1 {
                return Ok(None);
            }
            let small = img.resize(target, u32::MAX, image::imageops::FilterType::Lanczos3);
            let (out, ext) = encode(&small, format == ImageFormat::Jpeg)?;
            Ok((out.len() < data.len()).then_some((out, ext)))
        })();
        match done {
            Ok(Some((out, ext))) => {
                let saved = (data.len() - out.len()) / 1024;
                let mut params = at;
                params["data"] = cahier_core::base64::encode(&out).into();
                params["ext"] = ext.into();
                self.act("image.replace", &params);
                // L'original ne sera plus écrit dans le fichier ; Annuler le retrouve en mémoire.
                self.discarded.push(src.to_string());
                self.message = Some(format!("Image compressée : {saved} Ko de moins"));
            }
            Ok(None) => self.message = Some("Image déjà à la bonne taille".into()),
            Err(e) => self.message = Some(e),
        }
    }

    fn save_picture(&mut self, src: &str) {
        let Some(data) = self.editor.doc.media.get(src).cloned() else {
            return;
        };
        let ext = src.rsplit('.').next().unwrap_or("png").to_string();
        let Some(mut path) = self.host.pick_save(&format!("image.{ext}")) else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension(&ext);
        }
        // Une erreur d'aiguillage ne doit pas écraser un document.
        if path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("dpr"))
        {
            self.message = Some("Ce nom est celui d’un document".into());
            return;
        }
        if let Err(e) = std::fs::write(&path, &data[..]) {
            self.message = Some(format!("Enregistrement impossible : {e}"));
        }
    }

    pub(crate) fn insert_picture(&mut self, p: Prepared, alt: Option<&str>) {
        if self.editor.in_equation() {
            self.message = Some("Pas d’image dans une équation".into());
            return;
        }
        let mut params = p.params();
        if let Some(a) = alt.filter(|a| !a.is_empty()) {
            params["alt"] = a.into();
        }
        self.inserted = None;
        self.act("insert.image", &params);
        // Comme Word : l'image posée est sélectionnée, son onglet ouvert.
        if let Some(block) = self.inserted.take() {
            let r = ImageRef {
                block,
                offset: None,
            };
            self.editor.set_selection(r.selection());
            self.follow_context(false);
            self.tab = Tab::Picture;
            self.ribbon = true;
            self.reveal_caret();
        }
    }

    pub(crate) fn insert_file(&mut self, path: &Path) {
        match prepare_file(path) {
            Ok(p) => self.insert_picture(p, None),
            Err(e) => self.message = Some(e),
        }
    }

    /// Image du presse-papiers, s'il y en a une.
    pub(crate) fn paste_picture(&mut self) -> bool {
        let Some(data) = self.host.clipboard_image() else {
            return false;
        };
        match prepare(data) {
            Ok(p) => self.insert_picture(p, None),
            Err(e) => self.message = Some(e),
        }
        true
    }

    /// Fichier déposé depuis l'Explorateur, en `(x, y)`.
    pub(crate) fn drop_file(&mut self, path: &Path, x: f32, y: f32) {
        if self.dialog.is_some() {
            return;
        }
        self.menu = None;
        let document = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dpr") || e.eq_ignore_ascii_case("docx"));
        if document {
            self.tab = Tab::Home;
            self.guard(crate::Pending::Open(Some(path.to_path_buf())));
            return;
        }
        if self.tab == Tab::File {
            self.tab = Tab::Home;
        }
        let prepared = match prepare_file(path) {
            Ok(p) => p,
            Err(e) => {
                self.message = Some(e);
                return;
            }
        };
        if self.doc_area().contains(x, y)
            && let Some(mut pos) = self.pos_at(x, y)
        {
            // L'image prend son propre paragraphe : lâchée au milieu d'un texte, elle se pose
            // avant ou après lui plutôt que de couper un mot en deux.
            if let Some(content) = self.editor.doc.block(&pos.block).and_then(|b| b.content()) {
                let len = cahier_core::inline::len(content);
                pos.offset = if pos.offset * 2 < len { 0 } else { len };
                pos.math = None;
            }
            self.editor.set_selection(Selection::caret(pos));
        }
        self.insert_picture(prepared, None);
    }

    /// La légende de l'image sélectionnée fait-elle partie de l'image ?
    pub(crate) fn picture_captioned(&self) -> bool {
        self.editor
            .selected_image()
            .and_then(|r| self.editor.image(&r.block, r.offset))
            .is_some_and(|i| i.float.is_some() || i.caption.is_some())
    }

    /// La légende et le texte de remplacement de l'image sélectionnée.
    pub(crate) fn picture_texts(&self) -> Option<(String, String)> {
        let r = self.editor.selected_image()?;
        let img = self.editor.image(&r.block, r.offset)?;
        let caption = img
            .caption
            .as_ref()
            .and_then(|c| cahier_core::inline::from_json(c).ok())
            .map(|c| cahier_core::inline::plain(&c))
            .unwrap_or_default();
        Some((img.alt.clone().unwrap_or_default(), caption))
    }

    /// Largeur, hauteur et angle de l'image sélectionnée (boîte « Taille »).
    pub(crate) fn picture_size(&self) -> Option<(f64, f64, f64)> {
        let r = self.editor.selected_image()?;
        let img = self.editor.image(&r.block, r.offset)?;
        let rot = img.extra.get("rot").and_then(Value::as_f64).unwrap_or(0.0);
        Some((img.width, img.height, rot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(w, h)
            .write_to(&mut out, ImageFormat::Png)
            .expect("png");
        out.into_inner()
    }

    #[test]
    fn small_images_are_kept_and_huge_ones_reduced() {
        let small = png(200, 100);
        let p = prepare(small.clone()).expect("petite");
        assert_eq!((p.ext, p.width, p.height), ("png", 150.0, 75.0));
        assert_eq!(p.data, small);
        let p = prepare(png(6000, 3000)).expect("grande");
        let (img, ..) = decode(&p.data).expect("relue");
        assert_eq!((img.width(), img.height()), (2400, 1200));
        assert!(prepare(b"texte".to_vec()).is_err());
    }

    #[test]
    fn svg_is_rasterized() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="red"/></svg>"#;
        let p = prepare(svg.to_vec()).expect("svg");
        assert_eq!((p.ext, p.width, p.height), ("png", 30.0, 15.0));
    }
}
