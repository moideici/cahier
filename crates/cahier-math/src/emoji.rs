//! Emojis en couleurs : la police de Windows (Segoe UI Emoji), lue sur place et jamais copiée.
//! Les polices de maths n'en ont pas ; une équation les dessine avec celle-ci.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use harfrust::{Buffer, Font, ShapeOptions, ShaperFont};

const PATH: &str = r"C:\Windows\Fonts\seguiemj.ttf";

struct Face {
    data: &'static [u8],
    font: Font,
    upem: f32,
    /// Groupes déjà mis en forme.
    known: Mutex<HashMap<String, Option<Shaped>>>,
}

fn face() -> Option<&'static Face> {
    static FACE: OnceLock<Option<Face>> = OnceLock::new();
    FACE.get_or_init(|| {
        // Une seule lecture par programme : les octets vivent autant que lui.
        let data: &'static [u8] = std::fs::read(PATH).ok()?.leak();
        Some(Face {
            data,
            font: Font::new(data, 0)?,
            upem: f32::from(ttf_parser::Face::parse(data, 0).ok()?.units_per_em()),
            known: Mutex::default(),
        })
    })
    .as_ref()
}

/// Octets de la police d'emojis, pour dessiner les glyphes par leur numéro. `None` hors Windows.
pub fn font() -> Option<&'static [u8]> {
    face().map(|f| f.data)
}

/// Un emoji mis en forme. Windows en compose certains (les familles) de plusieurs glyphes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shaped {
    /// Glyphes et origine de chacun, en cadratins ; y vers le bas.
    pub glyphs: Vec<(u16, f32, f32)>,
    /// Largeur totale, en cadratins.
    pub advance: f32,
}

/// La mise en forme d'un groupe. `None` quand il manque un dessin à la police.
pub fn shape(cluster: &str) -> Option<Shaped> {
    let face = face()?;
    let mut known = face.known.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = known.get(cluster) {
        return found.clone();
    }
    let found = run(face, cluster);
    known.insert(cluster.into(), found.clone());
    found
}

/// L'emoji se dessine-t-il d'un seul tenant, dans une seule case ? Non pour les drapeaux de pays
/// et les emojis plus récents que la police, qui s'écrivent en plusieurs dessins côte à côte.
pub fn is_whole(cluster: &str) -> bool {
    shape(cluster).is_some_and(|s| s.advance > 0.0 && s.advance < 1.9)
}

fn run(face: &Face, cluster: &str) -> Option<Shaped> {
    let font = ShaperFont::new(&face.font);
    let mut buffer = Buffer::new();
    buffer.push_str(cluster);
    buffer.guess_segment_properties();
    harfrust::shape(&font, &mut buffer, ShapeOptions::default()).ok()?;
    let mut out = Shaped::default();
    let k = 1.0 / face.upem;
    for (info, p) in buffer.glyph_infos().iter().zip(buffer.glyph_positions()) {
        if info.glyph_id == 0 {
            return None;
        }
        out.glyphs.push((
            u16::try_from(info.glyph_id).ok()?,
            out.advance + p.x_offset as f32 * k,
            -(p.y_offset as f32) * k,
        ));
        out.advance += p.x_advance as f32 * k;
    }
    (!out.glyphs.is_empty()).then_some(out)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn windows_font_composes_sequences() {
        for whole in ["🙂", "👍🏽", "👩🏽‍🚒", "👨‍👩‍👧‍👦", "❤️", "1️⃣", "🏳️‍🌈"]
        {
            assert!(is_whole(whole), "{whole} : {:?}", shape(whole));
        }
    }
}
