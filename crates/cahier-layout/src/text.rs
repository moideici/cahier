//! Mise en lignes d'un paragraphe (Parley) : mise en forme de caractères, objets en ligne,
//! tabulations, retraits, alignement. Le résultat ne dépend plus de Parley : des éléments à
//! dessiner et, pour chaque ligne, l'abscisse de chaque position du curseur.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use cahier_core::model::{Image, LineSpacing, Tab};
use cahier_core::styles::StyleSheet;
use cahier_core::{Inline, Marks, ParProps, Seq};
use cahier_math::{MathBox, MathFont};
use parley::{
    Affinity, Alignment, AlignmentOptions, Cursor, FontContext, FontFamily, FontFeatures,
    FontStyle, FontWeight, IndentOptions, InlineBox, Layout, LayoutContext, LineHeight,
    PositionedLayoutItem, StyleProperty, VerticalAlign,
};
use unicode_segmentation::UnicodeSegmentation;
use vello_cpu::kurbo::BezPath;

use crate::{Color, DisplayItem, FontData, Rect};

/// Polices d'emojis, dans l'ordre de préférence.
const EMOJI_FAMILIES: &str = "\"Segoe UI Emoji\", \"Noto Color Emoji\", \"Segoe UI Symbol\", emoji";
/// Tabulation par défaut de Word (708 twips).
const DEFAULT_TAB: f32 = 35.4;
const DEFAULT_SIZE: f32 = 11.0;

/// Équation posée dans une ligne.
#[derive(Clone)]
pub struct PlacedMath {
    pub offset: usize,
    /// Origine : bord gauche, ligne de base.
    pub x: f32,
    pub baseline: f32,
    pub bx: Arc<MathBox>,
}

impl PlacedMath {
    pub fn shift(&mut self, dx: f32, dy: f32) {
        self.x += dx;
        self.baseline += dy;
    }
}

#[derive(Clone, Default)]
pub struct TextLine {
    pub top: f32,
    pub bottom: f32,
    pub baseline: f32,
    /// Hauteur du curseur au-dessus et au-dessous de la ligne de base.
    pub ascent: f32,
    pub descent: f32,
    pub items: Vec<DisplayItem>,
    pub stops: Vec<(usize, f32)>,
    pub math: Vec<PlacedMath>,
    pub notes: Vec<String>,
}

/// Rectangle que le texte contourne, en points, depuis le bord de la colonne et le haut du
/// paragraphe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wrap {
    pub x0: f32,
    pub x1: f32,
    pub top: f32,
    pub bottom: f32,
}

/// Blanc entre une image habillée et le texte, comme dans Word.
const WRAP_GAP: f32 = 9.0;
/// En deçà, on ne loge pas de texte à côté d'une image.
const WRAP_MIN: f32 = 40.0;

/// Met en lignes, en contournant `wrap` (abscisses depuis le bord du texte).
fn break_lines(layout: &mut Layout<u32>, reach: f32, wrap: Option<(Wrap, f32)>, height: f32) {
    let Some((w, left)) = wrap else {
        layout.break_all_lines(Some(reach + 0.05));
        return;
    };
    let mut lines = layout.break_lines();
    lines.state_mut().set_layout_max_advance(reach + 0.05);
    loop {
        let y = lines.committed_y() as f32;
        let (mut x, mut width) = (0.0, reach);
        if y < w.bottom && y + height > w.top {
            let before = w.x0 - WRAP_GAP - left;
            let after = reach - (w.x1 + WRAP_GAP - left);
            if before.max(after) < WRAP_MIN.min(reach) {
                lines.state_mut().set_line_y(f64::from(w.bottom));
            } else if before >= after {
                width = before.min(reach);
            } else {
                width = after.min(reach);
                x = reach - width;
            }
        }
        lines.state_mut().set_line_x(x);
        lines.state_mut().set_line_max_advance(width + 0.05);
        if lines.break_next().is_none() {
            break;
        }
    }
    lines.finish();
}

#[derive(Clone, Default)]
pub struct Para {
    pub lines: Vec<TextLine>,
    /// Les lignes contournent une image : elles peuvent ne pas se toucher.
    pub wrapped: bool,
    /// Images flottantes, en coordonnées de la page ; `true` : derrière le texte.
    pub floats: Vec<(DisplayItem, bool)>,
}

/// Ce qu'il faut pour mettre un paragraphe en lignes.
pub struct ParaInput<'a> {
    pub content: &'a [Inline],
    pub par: &'a ParProps,
    pub base: &'a Marks,
    /// Largeur de la colonne ; les retraits s'y appliquent.
    pub width: f32,
    /// Puce ou numéro.
    pub label: Option<&'a str>,
    /// Image à contourner.
    pub wrap: Option<Wrap>,
    pub page: usize,
    pub pages: usize,
    pub date: &'a str,
    pub show_marks: bool,
    /// Couleur et gras imposés (ligne d'en-tête d'un tableau).
    pub force: Option<(Color, bool)>,
}

/// Tout ce dont la mise en lignes a besoin, hors du paragraphe lui-même.
pub struct Shaper<'a> {
    pub fonts: &'a mut FontContext,
    pub cx: &'a mut LayoutContext<u32>,
    pub math: &'a MathFont,
    pub math_data: &'a FontData,
    pub sheet: &'a StyleSheet,
    pub notes: &'a HashMap<String, String>,
}

#[derive(Clone, PartialEq)]
struct RunStyle {
    family: String,
    size: f32,
    bold: bool,
    italic: bool,
    spacing: f32,
    color: Color,
    highlight: Option<Color>,
    underline: Option<&'static str>,
    strike: bool,
    /// Décalage de la ligne de base (positif vers le bas).
    shift: f32,
}

enum Boxed<'a> {
    Tab,
    Math(Arc<MathBox>),
    Image(&'a Image),
}

struct Obj<'a> {
    byte: usize,
    offset: usize,
    kind: Boxed<'a>,
    color: Color,
}

pub fn rgba(sheet: &StyleSheet, value: &str) -> Option<Color> {
    let [r, g, b] = sheet.color(value)?;
    Some([r, g, b, 255])
}

/// Surlignage : couleur écrite, ou nom d'une couleur de surlignage de Word.
fn highlight(sheet: &StyleSheet, value: &str) -> Option<Color> {
    let named = match value {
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
        other => other,
    };
    rgba(sheet, named)
}

fn family_list(name: &str) -> String {
    // Le nom vient du document : on retire ce qui casserait la liste.
    let clean: String = name
        .chars()
        .filter(|c| !matches!(c, '"' | '\'' | ',' | '\\'))
        .collect();
    format!("\"{clean}\", \"IBM Plex Sans\", \"Cambria Math\", \"Segoe UI Symbol\", sans-serif")
}

/// Corps écrit sur le premier caractère d'une équation (marque `size`, venue de Word).
pub fn math_size(m: &Seq) -> Option<f32> {
    m.0.iter().find_map(|x| match x {
        // Le corps d'une espace seule ne décide pas de celui de l'équation.
        cahier_core::MathItem::Run { text, .. } if text.trim().is_empty() => None,
        cahier_core::MathItem::Run { marks, .. } => marks
            .get("size")
            .and_then(serde_json::Value::as_f64)
            .map(|s| (s as f32).clamp(1.0, 400.0)),
        cahier_core::MathItem::Node(n) => n.args.iter().find_map(math_size),
        cahier_core::MathItem::Unknown(_) => None,
    })
}

/// La police d'emojis prête à dessiner ; toujours la même valeur, pour les caches.
pub(crate) fn emoji_data() -> Option<&'static FontData> {
    static DATA: std::sync::OnceLock<Option<FontData>> = std::sync::OnceLock::new();
    DATA.get_or_init(|| {
        let data = cahier_math::emoji::font()?;
        Some(FontData::new(
            vello_cpu::peniko::Blob::new(Arc::new(data)),
            0,
        ))
    })
    .as_ref()
}

/// Dessine une équation à partir de son origine.
pub fn math_items(
    font: &FontData,
    bx: &MathBox,
    x: f32,
    baseline: f32,
    color: Color,
    out: &mut Vec<DisplayItem>,
) {
    let plain = color;
    let mut color = color;
    for item in &bx.items {
        match *item {
            cahier_math::Item::Paint(rgb) => {
                // Le blanc imposé par une ligne d'en-tête l'emporte.
                color = match rgb {
                    Some([r, g, b]) if plain != [255; 4] => [r, g, b, plain[3]],
                    _ => plain,
                };
            }
            cahier_math::Item::Glyph {
                glyph,
                x: gx,
                y: gy,
                size,
            } => out.push(DisplayItem::Glyphs {
                font: font.clone(),
                size,
                color,
                coords: Vec::new(),
                skew: None,
                glyphs: vec![(u32::from(glyph), x + gx, baseline + gy)],
            }),
            cahier_math::Item::Emoji {
                glyph,
                x: gx,
                y: gy,
                size,
            } => {
                if let Some(font) = emoji_data() {
                    out.push(DisplayItem::Glyphs {
                        font: font.clone(),
                        size,
                        color,
                        coords: Vec::new(),
                        skew: None,
                        glyphs: vec![(u32::from(glyph), x + gx, baseline + gy)],
                    });
                }
            }
            cahier_math::Item::Rule(r) => out.push(DisplayItem::Rect {
                rect: Rect {
                    x: x + r.x,
                    y: baseline + r.y,
                    w: r.w,
                    h: r.h,
                },
                color,
            }),
        }
    }
}

struct Built<'a> {
    text: String,
    /// Position du document vers octet du texte (longueur + 1 entrées).
    map: Vec<usize>,
    runs: Vec<(std::ops::Range<usize>, u32)>,
    styles: Vec<RunStyle>,
    objects: Vec<Obj<'a>>,
    notes: Vec<(usize, String)>,
}

impl Built<'_> {
    fn style(&mut self, s: RunStyle) -> u32 {
        let i = self.styles.iter().position(|x| *x == s).unwrap_or_else(|| {
            self.styles.push(s);
            self.styles.len() - 1
        });
        i as u32
    }
    fn push(&mut self, c: char, style: u32) {
        let from = self.text.len();
        self.text.push(c);
        match self.runs.last_mut() {
            Some((r, s)) if *s == style && r.end == from => r.end = self.text.len(),
            _ => self.runs.push((from..self.text.len(), style)),
        }
    }
}

impl Shaper<'_> {
    fn run_style(&self, m: &Marks, force: Option<(Color, bool)>) -> RunStyle {
        let sheet = self.sheet;
        let size = (m.size.unwrap_or(f64::from(DEFAULT_SIZE)) as f32).clamp(1.0, 400.0);
        let font = m.font.as_deref().unwrap_or(cahier_core::charter::SANS);
        let font = match font.strip_prefix('@') {
            Some(token) => sheet.theme.fonts.get(token).map_or(font, String::as_str),
            None => font,
        };
        let (mut size_shown, mut shift) = (size, 0.0);
        match m.va.as_deref() {
            Some("sup") => (size_shown, shift) = (size * 0.65, -size * 0.36),
            Some("sub") => (size_shown, shift) = (size * 0.65, size * 0.13),
            _ => {}
        }
        let mut color = m
            .color
            .as_deref()
            .and_then(|c| rgba(sheet, c))
            .unwrap_or([0x11, 0x16, 0x1F, 255]);
        let mut bold = m.b == Some(true);
        if let Some((c, b)) = force {
            color = c;
            bold |= b;
        }
        let underline = m.is_underlined().then_some(match &m.u {
            Some(serde_json::Value::String(s)) => match s.as_str() {
                "double" => "double",
                "wave" => "wave",
                "dotted" => "dotted",
                "dashed" | "dash" => "dashed",
                "thick" => "thick",
                _ => "single",
            },
            _ => "single",
        });
        RunStyle {
            family: family_list(font),
            size: size_shown,
            bold,
            italic: m.i == Some(true),
            spacing: (m.spacing.unwrap_or(0.0) as f32).clamp(-20.0, 100.0),
            color,
            highlight: m.hl.as_deref().and_then(|h| highlight(sheet, h)),
            underline,
            strike: m.s == Some(true),
            shift,
        }
    }

    fn build<'i>(&self, input: &ParaInput<'i>) -> Built<'i> {
        let sheet = self.sheet;
        let mut b = Built {
            text: String::new(),
            map: Vec::new(),
            runs: Vec::new(),
            styles: Vec::new(),
            objects: Vec::new(),
            notes: Vec::new(),
        };
        let base = self.run_style(input.base, input.force);
        let paragraph_color = base.color;
        let fill = input.par.shading.as_deref().and_then(|c| rgba(sheet, c));
        let base = b.style(base);
        let mut offset = 0;
        let object = |b: &mut Built<'i>, offset, style: u32, kind| {
            let color = b.styles[style as usize].color;
            b.objects.push(Obj {
                byte: b.text.len(),
                offset,
                kind,
                color,
            });
            b.push('\u{FFFC}', style);
        };
        for x in input.content {
            match x {
                Inline::Text { text, marks } => {
                    let mut m = sheet.resolve_marks(input.base, marks);
                    if m.link.is_some() && marks.style.is_none() {
                        let link = Marks {
                            style: Some("hyperlink".into()),
                            ..Default::default()
                        };
                        m = sheet.resolve_marks(&m, &link);
                    }
                    let hidden = m.hidden == Some(true);
                    let mut s = self.run_style(&m, input.force);
                    if Some(s.color) == fill {
                        s.color = paragraph_color;
                    }
                    if hidden {
                        s.underline = Some("dotted");
                    }
                    let style = b.style(s.clone());
                    let small = m.small_caps == Some(true) && m.caps != Some(true);
                    let small_style = small.then(|| {
                        s.size *= 0.78;
                        b.style(s)
                    });
                    for c in text.chars() {
                        b.map.push(b.text.len());
                        offset += 1;
                        if hidden && !input.show_marks {
                            continue;
                        }
                        if c == '\t' {
                            object(&mut b, offset - 1, style, Boxed::Tab);
                        } else if m.caps == Some(true) {
                            c.to_uppercase().for_each(|u| b.push(u, style));
                        } else if let Some(small) = small_style.filter(|_| c.is_lowercase()) {
                            c.to_uppercase().for_each(|u| b.push(u, small));
                        } else {
                            b.push(c, style);
                        }
                    }
                    continue;
                }
                Inline::Break => {
                    b.map.push(b.text.len());
                    // Le saut prend la mise en forme du texte qui le précède : une étiquette
                    // en petit corps ne prend pas la hauteur du paragraphe, comme dans Word.
                    let style = b.runs.last().map_or(base, |r| r.1);
                    b.push('\n', style);
                }
                Inline::Math { m } => {
                    b.map.push(b.text.len());
                    let size = math_size(m).unwrap_or(b.styles[base as usize].size);
                    let room = input.width
                        - input.par.indent_left.unwrap_or(0.0) as f32
                        - input.par.indent_right.unwrap_or(0.0) as f32;
                    let bx = Arc::new(cahier_math::layout_within(self.math, m, size, false, room));
                    object(&mut b, offset, base, Boxed::Math(bx));
                }
                Inline::Image(img) => {
                    b.map.push(b.text.len());
                    object(&mut b, offset, base, Boxed::Image(img));
                }
                Inline::Note(id) => {
                    b.map.push(b.text.len());
                    let mut s = b.styles[base as usize].clone();
                    s.shift = -s.size * 0.36;
                    s.size *= 0.65;
                    let style = b.style(s);
                    b.notes.push((b.text.len(), id.clone()));
                    let label = self.notes.get(id).map_or("*", String::as_str);
                    label.chars().for_each(|c| b.push(c, style));
                }
                Inline::Field(f) => {
                    b.map.push(b.text.len());
                    let value = match f.as_str() {
                        "page" => input.page.to_string(),
                        "pages" => input.pages.to_string(),
                        "date" => input.date.to_string(),
                        _ => String::new(),
                    };
                    // Un champ n'a pas de marques : il prend celles du texte qui le précède,
                    // comme le numéro de page au milieu d'un pied de page.
                    let style = b.runs.last().map_or(base, |r| r.1);
                    value.chars().for_each(|c| b.push(c, style));
                }
                Inline::Object(v) if v.get("draw").is_some() => {
                    // Forme ancrée : dessinée par `flow`, elle ne prend pas de place ici.
                    b.map.push(b.text.len());
                    b.push('\u{200B}', base);
                }
                Inline::Object(v) => {
                    b.map.push(b.text.len());
                    let shown = v["text"].as_str().unwrap_or("□");
                    shown.chars().for_each(|c| b.push(c, base));
                }
            }
            offset += 1;
        }
        b.map.push(b.text.len());
        // Un paragraphe vide, ou fini par un saut de ligne, garde une ligne à sa hauteur.
        if b.text.is_empty() || b.text.ends_with('\n') {
            b.push('\u{200B}', base);
        }
        b
    }

    fn shape(&mut self, b: &Built, par: &ParProps) -> Layout<u32> {
        let families: Vec<&str> = b.styles.iter().map(|s| s.family.as_str()).collect();
        let mut builder = self.cx.ranged_builder(self.fonts, &b.text, 1.0, false);
        let base = &b.styles[0];
        builder.push_default(StyleProperty::LineHeight(match par.line {
            Some(LineSpacing::Exact { exact }) => LineHeight::Absolute(exact as f32),
            Some(LineSpacing::Multiple(m)) => LineHeight::MetricsRelative(m as f32),
            None => LineHeight::MetricsRelative(1.0),
        }));
        // Comme Word par défaut : ni crénage ni ligatures.
        builder.push_default(StyleProperty::FontFeatures(FontFeatures::Source(
            Cow::Borrowed("\"kern\" 0, \"liga\" 0, \"calt\" 0"),
        )));
        builder.push_default(StyleProperty::FontFamily(FontFamily::Source(
            Cow::Borrowed(families[0]),
        )));
        // Parley garde sous chaque ligne la hauteur du style par défaut. Tout le texte est dans des
        // plages : on donne par défaut le plus petit corps, pour qu'une ligne en petit (étiquette
        // d'encadré) ne prenne pas la hauteur du paragraphe, comme dans Word.
        let smallest = b
            .runs
            .iter()
            .map(|r| b.styles[r.1 as usize].size)
            .fold(base.size, f32::min);
        builder.push_default(StyleProperty::FontSize(smallest));
        for (range, i) in &b.runs {
            let s = &b.styles[*i as usize];
            let r = range.clone();
            builder.push(
                StyleProperty::FontFamily(FontFamily::Source(Cow::Borrowed(families[*i as usize]))),
                r.clone(),
            );
            builder.push(StyleProperty::FontSize(s.size), r.clone());
            if s.bold {
                builder.push(StyleProperty::FontWeight(FontWeight::BOLD), r.clone());
            }
            if s.italic {
                builder.push(StyleProperty::FontStyle(FontStyle::Italic), r.clone());
            }
            if s.spacing != 0.0 {
                builder.push(StyleProperty::LetterSpacing(s.spacing), r.clone());
            }
            builder.push(StyleProperty::Brush(*i), r);
        }
        for (id, o) in b.objects.iter().enumerate() {
            let (width, height, ascent) = match &o.kind {
                Boxed::Tab => (0.0, 0.0, 0.0),
                Boxed::Math(m) => (m.width, m.ascent + m.descent, m.ascent),
                Boxed::Image(i) if i.float.is_some() => (0.0, 0.0, 0.0),
                Boxed::Image(i) => {
                    let (w, h) = crate::rotated_size(
                        i.width as f32,
                        i.height as f32,
                        crate::Look::of(i, None).rot,
                    );
                    (w, h, h)
                }
            };
            builder.push_inline_box(InlineBox {
                id: id as u64,
                index: o.byte,
                width,
                height,
                baseline: Some(ascent),
                vertical_align: VerticalAlign::BASELINE,
            });
        }
        // Emojis : la police en couleurs de Windows, avant les polices de symboles qui en ont une
        // forme en noir.
        for (at, cluster) in b.text.grapheme_indices(true) {
            if cahier_core::emoji::is_color(cluster) {
                builder.push(
                    StyleProperty::FontFamily(FontFamily::Source(Cow::Borrowed(EMOJI_FAMILIES))),
                    at..at + cluster.len(),
                );
            }
        }
        builder.build(&b.text)
    }

    pub fn paragraph(&mut self, input: &ParaInput) -> Para {
        let mut b = self.build(input);
        let par = input.par;
        let left = par.indent_left.unwrap_or(0.0) as f32;
        let right = par.indent_right.unwrap_or(0.0) as f32;
        let mut first = par.indent_first.unwrap_or(0.0) as f32;

        // Puce ou numéro : posé au retrait négatif, le texte reste au retrait.
        let label = input.label.map(|text| {
            let hanging = (-first).max(0.0);
            let content = [Inline::text(text)];
            let inner = ParProps {
                line: par.line,
                ..Default::default()
            };
            let para = self.paragraph(&ParaInput {
                content: &content,
                par: &inner,
                label: None,
                width: 1000.0,
                wrap: None,
                ..*input
            });
            let width = para
                .lines
                .first()
                .and_then(|l| l.stops.last())
                .map_or(0.0, |s| s.1);
            first = (width + 4.0 - hanging).max(0.0);
            (para, left - hanging)
        });

        // Images trop larges : ramenées à la colonne.
        let avail = (input.width - left - right).max(12.0);
        let mut scaled: HashMap<usize, (f32, f32)> = HashMap::new();
        for (i, o) in b.objects.iter().enumerate() {
            if let Boxed::Image(img) = &o.kind
                && img.float.is_none()
            {
                let (w, h) = crate::rotated_size(
                    img.width as f32,
                    img.height as f32,
                    crate::Look::of(img, None).rot,
                );
                if w > avail {
                    scaled.insert(i, (avail, h * avail / w));
                }
            }
        }

        let mut layout = self.shape(&b, par);
        for (i, size) in &scaled {
            layout.edit_inline_box(*i, |bx| {
                bx.width = size.0;
                bx.height = size.1;
                bx.baseline = Some(size.1);
            });
        }
        if first != 0.0 {
            layout.set_text_indent(first, IndentOptions::default());
        }
        let align = match par.align.as_deref() {
            Some("center") => Alignment::Center,
            Some("right") => Alignment::End,
            Some("justify" | "distribute") => Alignment::Justify,
            _ => Alignment::Start,
        };
        layout.set_alignment(align, AlignmentOptions::default());
        // La marge de 0,05 pt évite qu'un arrondi renvoie à la ligne une tabulation de droite.
        let reach = if b.objects.iter().any(|o| matches!(o.kind, Boxed::Tab)) {
            par.tabs
                .iter()
                .flatten()
                .map(|t| t.pos as f32 - left)
                .fold(avail, f32::max)
                .min(avail + 72.0)
        } else {
            avail
        };
        let wrap = input.wrap.map(|w| (w, left));
        // Hauteur d'une ligne, pour savoir si elle touche l'image.
        let tall = b.styles.iter().map(|s| s.size).fold(0.0, f32::max) * 1.3;
        break_lines(&mut layout, reach, wrap, tall);

        // Tabulations : la largeur dépend de l'abscisse, on converge en quelques passes.
        let mut stops: Vec<Tab> = par.tabs.clone().unwrap_or_default();
        if first < 0.0 {
            stops.push(Tab {
                pos: f64::from(left),
                align: "left".into(),
                leader: None,
            });
        }
        stops.sort_by(|a, b| a.pos.total_cmp(&b.pos));
        let tabs: Vec<usize> = (0..b.objects.len())
            .filter(|&i| matches!(b.objects[i].kind, Boxed::Tab))
            .collect();
        let mut leaders: HashMap<usize, String> = HashMap::new();
        if !tabs.is_empty() {
            for &tab in &tabs {
                let Some((x, follow)) = measure_tab(&layout, tab as u64, &tabs) else {
                    continue;
                };
                let x = x + left;
                let found = stops.iter().find(|s| s.pos as f32 > x + 0.1);
                let width = match found {
                    Some(s) => {
                        if let Some(l) = &s.leader {
                            leaders.insert(tab, l.clone());
                        }
                        // Une tabulation de droite placée après la marge s'arrête à la marge.
                        let pos = match s.align.as_str() {
                            "right" | "decimal" => (s.pos as f32).min(left + avail),
                            _ => s.pos as f32,
                        };
                        let target = pos - x;
                        match s.align.as_str() {
                            "right" | "decimal" => target - follow,
                            "center" => target - follow / 2.0,
                            _ => target,
                        }
                    }
                    None => (((x + 0.1) / DEFAULT_TAB).floor() + 1.0) * DEFAULT_TAB - x,
                };
                layout.edit_inline_box(tab, |bx| bx.width = width.max(0.0));
                break_lines(&mut layout, reach, wrap, tall);
            }
        }
        b.notes.sort_by_key(|n| n.0);
        self.extract(&b, &layout, input, left, label, &leaders)
    }

    fn extract(
        &mut self,
        b: &Built,
        layout: &Layout<u32>,
        input: &ParaInput,
        left: f32,
        label: Option<(Para, f32)>,
        leaders: &HashMap<usize, String>,
    ) -> Para {
        let mut out = Para {
            wrapped: input.wrap.is_some(),
            ..Default::default()
        };
        // Boîtes posées : numéro d'objet vers (ligne, x, largeur).
        let mut placed: HashMap<usize, (usize, f32, f32)> = HashMap::new();
        for (li, line) in layout.lines().enumerate() {
            let m = line.metrics();
            let size = b.styles[0].size;
            // Comme Word, le supplément d'un interligne multiple va sous le texte : Parley le
            // partage, on remonte donc le contenu de la moitié.
            let lift = match input.par.line {
                Some(LineSpacing::Multiple(k)) if k > 1.0 => {
                    (m.line_height - m.line_height / k as f32) / 2.0
                }
                _ => 0.0,
            };
            let base = m.baseline - lift;
            let mut t = TextLine {
                top: m.block_min_coord,
                bottom: m.block_max_coord,
                baseline: base,
                ascent: size * 1.02,
                descent: size * 0.3,
                ..Default::default()
            };
            let mut under = Vec::new();
            let mut over = Vec::new();
            let mut tallest: f32 = 0.0;
            // Traits de soulignement et de rature : ceux du texte, pas de la police d'emojis.
            let mut rules: Option<[f32; 4]> = None;
            for item in line.items() {
                match item {
                    PositionedLayoutItem::GlyphRun(gr) => {
                        let s = &b.styles[gr.style().brush as usize];
                        let run = gr.run();
                        let fm = run.font_metrics();
                        let (x, y) = (left + gr.offset(), gr.baseline() - lift + s.shift);
                        let w = gr.advance();
                        if s.shift == 0.0 {
                            tallest = tallest.max(run.font_size());
                        }
                        if let Some(c) = s.highlight {
                            under.push(DisplayItem::Rect {
                                rect: Rect {
                                    x,
                                    y: y - fm.ascent,
                                    w,
                                    h: fm.ascent + fm.descent,
                                },
                                color: c,
                            });
                        }
                        let glyphs: Vec<(u32, f32, f32)> = gr
                            .positioned_glyphs()
                            .map(|g| (g.id, left + g.x, g.y - lift + s.shift))
                            .collect();
                        let synth = run.synthesis();
                        let coords: Vec<i16> = run
                            .normalized_coords()
                            .iter()
                            .map(|c| c.to_bits())
                            .collect();
                        let color_font =
                            emoji_data().is_some_and(|e| e.data.len() == run.font().data.len());
                        let skew = synth.skew().filter(|_| !color_font);
                        if synth.embolden() && !color_font {
                            over.push(DisplayItem::Glyphs {
                                font: run.font().clone(),
                                size: run.font_size(),
                                color: s.color,
                                coords: coords.clone(),
                                skew,
                                glyphs: glyphs
                                    .iter()
                                    .map(|g| (g.0, g.1 + run.font_size() / 40.0, g.2))
                                    .collect(),
                            });
                        }
                        over.push(DisplayItem::Glyphs {
                            font: run.font().clone(),
                            size: run.font_size(),
                            color: s.color,
                            coords,
                            skew,
                            glyphs,
                        });
                        let own = [
                            fm.underline_offset,
                            fm.underline_size,
                            fm.strikethrough_offset,
                            fm.strikethrough_size,
                        ];
                        let [under_at, under_size, strike_at, strike_size] = if color_font {
                            let k = run.font_size();
                            rules.unwrap_or([-0.14 * k, 0.07 * k, 0.28 * k, 0.07 * k])
                        } else {
                            rules = Some(own);
                            own
                        };
                        let thick = under_size.max(0.5);
                        if let Some(kind) = s.underline {
                            underline(&mut over, kind, x, y - under_at, w, thick, s.color);
                        }
                        if s.strike {
                            over.push(DisplayItem::Rect {
                                rect: Rect {
                                    x,
                                    y: y - strike_at,
                                    w,
                                    h: strike_size.max(0.5),
                                },
                                color: s.color,
                            });
                        }
                    }
                    PositionedLayoutItem::InlineBox(p) => {
                        let id = p.id as usize;
                        let o = &b.objects[id];
                        let x = left + p.x;
                        placed.insert(id, (li, x, p.width));
                        match &o.kind {
                            Boxed::Tab => {
                                if let Some(l) = leaders.get(&id) {
                                    let dash = match l.as_str() {
                                        "dot" => Some((0.8, 2.6)),
                                        "hyphen" => Some((3.0, 2.0)),
                                        _ => None,
                                    };
                                    over.push(DisplayItem::Line {
                                        from: (x + 2.0, base - 0.5),
                                        to: (x + p.width - 2.0, base - 0.5),
                                        width: 0.8,
                                        color: o.color,
                                        dash,
                                    });
                                }
                                if input.show_marks && p.width > 4.0 {
                                    arrow(&mut over, x + 1.0, base - size * 0.3, p.width - 2.0);
                                }
                            }
                            Boxed::Math(bx) => {
                                let baseline = base;
                                math_items(self.math_data, bx, x, baseline, o.color, &mut over);
                                t.ascent = t.ascent.max(bx.ascent);
                                t.descent = t.descent.max(bx.descent);
                                t.math.push(PlacedMath {
                                    offset: o.offset,
                                    x,
                                    baseline,
                                    bx: bx.clone(),
                                });
                            }
                            Boxed::Image(img) => match &img.float {
                                // Ancrée au paragraphe : posée par `flow`.
                                Some(f) if f["rel"] == "paragraph" => {}
                                Some(f) => {
                                    let rect = Rect {
                                        x: f["x"].as_f64().unwrap_or(0.0) as f32,
                                        y: f["y"].as_f64().unwrap_or(0.0) as f32,
                                        w: img.width as f32,
                                        h: img.height as f32,
                                    };
                                    let item = DisplayItem::Image {
                                        src: img.src.clone(),
                                        rect,
                                        look: crate::Look::of(img, Some(o.offset)),
                                    };
                                    out.floats.push((item, f["wrap"] != "front"));
                                }
                                None => {
                                    let look = crate::Look::of(img, Some(o.offset));
                                    let (iw, ih) = (img.width as f32, img.height as f32);
                                    let (bw, _) = crate::rotated_size(iw, ih, look.rot);
                                    let k = p.width / bw;
                                    let (w, h) = (iw * k, ih * k);
                                    over.push(DisplayItem::Image {
                                        src: img.src.clone(),
                                        rect: Rect {
                                            x: x + (p.width - w) / 2.0,
                                            y: p.y - lift + (p.height - h) / 2.0,
                                            w,
                                            h,
                                        },
                                        look,
                                    });
                                    t.ascent = t.ascent.max(p.height);
                                }
                            },
                        }
                    }
                }
            }
            if tallest > 0.0 {
                t.ascent = t.ascent.max(tallest * 1.02);
                t.descent = t.descent.max(tallest * 0.3);
            }
            under.extend(over);
            t.items = under;
            out.lines.push(t);
        }
        self.stops(b, layout, left, &placed, &mut out);
        if input.show_marks {
            space_dots(b, &mut out);
        }
        for (byte, id) in &b.notes {
            let li = line_of(layout, *byte);
            if let Some(l) = out.lines.get_mut(li) {
                l.notes.push(id.clone());
            }
        }
        if let Some((label, x)) = label
            && let (Some(src), Some(dst)) = (label.lines.first(), out.lines.first_mut())
        {
            let dy = dst.baseline - src.baseline;
            dst.items.extend(src.items.iter().map(|i| i.moved(x, dy)));
        }
        out
    }

    fn stops(
        &mut self,
        b: &Built,
        layout: &Layout<u32>,
        left: f32,
        placed: &HashMap<usize, (usize, f32, f32)>,
        out: &mut Para,
    ) {
        let by_byte: HashMap<usize, usize> = b
            .objects
            .iter()
            .enumerate()
            .map(|(i, o)| (o.byte, i))
            .collect();
        let starts: std::collections::HashSet<usize> = b
            .text
            .grapheme_indices(true)
            .map(|g| g.0)
            .chain([b.text.len()])
            .collect();
        for (offset, &byte) in b.map.iter().enumerate() {
            if !starts.contains(&byte) && !by_byte.contains_key(&byte) {
                continue;
            }
            let li = line_of(layout, byte);
            if li >= out.lines.len() {
                continue;
            }
            let at = |i: Option<&usize>| i.and_then(|i| placed.get(i)).filter(|p| p.0 == li);
            let before = offset.checked_sub(1).map(|o| b.map[o]);
            let x = if let Some(p) = at(by_byte.get(&byte)) {
                p.1
            } else if let Some(p) = before.and_then(|p| at(by_byte.get(&p))) {
                p.1 + p.2
            } else {
                let g = Cursor::from_byte_index(layout, byte, Affinity::Downstream)
                    .geometry(layout, 0.0);
                left + g.x0 as f32
            };
            out.lines[li].stops.push((offset, x));
        }
    }
}

/// « Afficher tout » : un point au milieu de chaque espace.
fn space_dots(b: &Built, out: &mut Para) {
    for line in &mut out.lines {
        let mut dots = Vec::new();
        for pair in line.stops.windows(2) {
            let (from, to) = (b.map[pair[0].0], b.map[pair[1].0]);
            if b.text.get(from..to) == Some(" ") && pair[1].1 > pair[0].1 {
                let size = b.styles[0].size;
                dots.push(DisplayItem::Rect {
                    rect: Rect {
                        x: (pair[0].1 + pair[1].1) / 2.0 - 0.6,
                        y: line.baseline - size * 0.3,
                        w: 1.2,
                        h: 1.2,
                    },
                    color: MARK,
                });
            }
        }
        line.items.extend(dots);
    }
}

/// Ligne qui contient un octet du texte ; la dernière au-delà.
fn line_of(layout: &Layout<u32>, byte: usize) -> usize {
    layout
        .lines()
        .position(|l| l.text_range().contains(&byte))
        .unwrap_or(layout.len().saturating_sub(1))
}

/// Abscisse d'une tabulation et largeur de ce qui la suit sur sa ligne.
fn measure_tab(layout: &Layout<u32>, id: u64, tabs: &[usize]) -> Option<(f32, f32)> {
    for line in layout.lines() {
        let mut start: Option<(f32, f32)> = None;
        let mut end = 0.0;
        for item in line.items() {
            match item {
                PositionedLayoutItem::InlineBox(p) => {
                    if p.id == id {
                        start = Some((p.x, p.x + p.width));
                        end = p.x + p.width;
                    } else if start.is_some() {
                        if tabs.contains(&(p.id as usize)) {
                            break;
                        }
                        end = p.x + p.width;
                    }
                }
                PositionedLayoutItem::GlyphRun(g) => {
                    if start.is_some() {
                        end = g.offset() + g.advance();
                    }
                }
            }
        }
        if let Some((x, after)) = start {
            let trailing = line.metrics().hanging_advance;
            return Some((x, (end - after - trailing).max(0.0)));
        }
    }
    None
}

fn underline(
    out: &mut Vec<DisplayItem>,
    kind: &str,
    x: f32,
    y: f32,
    w: f32,
    thick: f32,
    color: Color,
) {
    let mut line = |dy: f32, width: f32, dash| {
        out.push(DisplayItem::Line {
            from: (x, y + dy + width / 2.0),
            to: (x + w, y + dy + width / 2.0),
            width,
            color,
            dash,
        });
    };
    match kind {
        "double" => {
            line(0.0, thick * 0.8, None);
            line(thick * 2.0, thick * 0.8, None);
        }
        "thick" => line(0.0, thick * 2.0, None),
        "dotted" => line(0.0, thick, Some((thick, thick * 1.5))),
        "dashed" => line(0.0, thick, Some((thick * 4.0, thick * 2.0))),
        "wave" => {
            let mut path = BezPath::new();
            let base = f64::from(y + 1.0);
            let mut at = f64::from(x);
            let end = f64::from(x + w);
            path.move_to((at, base));
            let mut up = -1.6;
            while at < end - 0.1 {
                let next = (at + 2.4).min(end);
                path.quad_to(((at + next) / 2.0, base + up), (next, base));
                up = -up;
                at = next;
            }
            out.push(DisplayItem::Path {
                path,
                fill: None,
                stroke: Some((color, thick * 0.9)),
            });
        }
        _ => line(0.0, thick, None),
    }
}

/// Teinte des marques de mise en forme (« Afficher tout »).
pub const MARK: Color = [0x6B, 0x7A, 0x99, 255];

fn arrow(out: &mut Vec<DisplayItem>, x: f32, y: f32, w: f32) {
    let w = w.min(12.0);
    let mut path = BezPath::new();
    let (x, y, w) = (f64::from(x), f64::from(y), f64::from(w));
    path.move_to((x, y));
    path.line_to((x + w, y));
    path.move_to((x + w - 2.5, y - 2.0));
    path.line_to((x + w, y));
    path.line_to((x + w - 2.5, y + 2.0));
    out.push(DisplayItem::Path {
        path,
        fill: None,
        stroke: Some((MARK, 0.6)),
    });
}

/// Contenu d'une équation seule, pour un bloc hors texte.
pub fn display_math(math: &MathFont, m: &Seq, size: f32, width: f32) -> Arc<MathBox> {
    Arc::new(cahier_math::layout_within(math, m, size, true, width))
}
