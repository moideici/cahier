//! Lecture de la police : métriques, table MATH et variantes `ssty`, `flac`, `dtls`.

use ttf_parser::{Face, GlyphId, Tag, gsub::SubstitutionSubtable, math};

pub struct Font<'a> {
    pub face: Face<'a>,
    pub math: math::Table<'a>,
    pub upem: f32,
}

#[derive(Clone, Copy, Debug)]
pub enum Corner {
    TopRight,
    BottomRight,
    TopLeft,
    BottomLeft,
}

impl<'a> Font<'a> {
    /// Ouvre la police d'une collection qui porte une table MATH (Cambria Math est dans cambria.ttc).
    pub fn parse(data: &'a [u8]) -> Result<Self, String> {
        let count = ttf_parser::fonts_in_collection(data).unwrap_or(1);
        for index in 0..count {
            let face = Face::parse(data, index).map_err(|e| e.to_string())?;
            if let Some(math) = face.tables().math {
                if math.constants.is_some() && math.variants.is_some() {
                    let upem = face.units_per_em() as f32;
                    return Ok(Font { face, math, upem });
                }
            }
        }
        Err("aucune table MATH dans ce fichier de police".into())
    }

    pub fn c(&self) -> math::Constants<'a> {
        self.math.constants.expect("vérifié dans parse")
    }
    pub fn variants(&self) -> math::Variants<'a> {
        self.math.variants.expect("vérifié dans parse")
    }
    pub fn gid(&self, ch: char) -> u16 {
        self.face.glyph_index(ch).map_or(0, |g| g.0)
    }
    pub fn advance(&self, g: u16) -> f32 {
        self.face.glyph_hor_advance(GlyphId(g)).unwrap_or(0) as f32
    }
    /// Encre du glyphe : (gauche, bas, droite, haut).
    pub fn ink(&self, g: u16) -> (f32, f32, f32, f32) {
        self.face
            .glyph_bounding_box(GlyphId(g))
            .map_or((0.0, 0.0, 0.0, 0.0), |r| {
                (
                    r.x_min as f32,
                    r.y_min as f32,
                    r.x_max as f32,
                    r.y_max as f32,
                )
            })
    }
    pub fn italic_correction(&self, g: u16) -> f32 {
        self.math
            .glyph_info
            .and_then(|i| i.italic_corrections)
            .and_then(|t| t.get(GlyphId(g)))
            .map_or(0.0, |v| v.value as f32)
    }
    pub fn accent_attach(&self, g: u16) -> Option<f32> {
        self.math
            .glyph_info?
            .top_accent_attachments?
            .get(GlyphId(g))
            .map(|v| v.value as f32)
    }
    /// Crénage mathématique d'un coin à la hauteur `h` (unités de la police).
    pub fn kern(&self, g: u16, corner: Corner, h: f32) -> f32 {
        let Some(info) = self
            .math
            .glyph_info
            .and_then(|i| i.kern_infos)
            .and_then(|k| k.get(GlyphId(g)))
        else {
            return 0.0;
        };
        let table = match corner {
            Corner::TopRight => info.top_right,
            Corner::BottomRight => info.bottom_right,
            Corner::TopLeft => info.top_left,
            Corner::BottomLeft => info.bottom_left,
        };
        let Some(t) = table else { return 0.0 };
        let mut i = 0;
        while i < t.count() && t.height(i).is_some_and(|v| (v.value as f32) <= h) {
            i += 1;
        }
        t.kern(i).map_or(0.0, |v| v.value as f32)
    }
    /// Applique une substitution GSUB simple ou à alternatives ; `alt` choisit l'alternative.
    pub fn substitute(&self, g: u16, tag: &[u8; 4], alt: u16) -> u16 {
        let Some(gsub) = self.face.tables().gsub else {
            return g;
        };
        let Some(feature) = gsub.features.find(Tag::from_bytes(tag)) else {
            return g;
        };
        for index in feature.lookup_indices {
            let Some(lookup) = gsub.lookups.get(index) else {
                continue;
            };
            for sub in lookup.subtables.into_iter::<SubstitutionSubtable>() {
                match sub {
                    SubstitutionSubtable::Single(s) => {
                        use ttf_parser::gsub::SingleSubstitution as S;
                        match s {
                            S::Format1 { coverage, delta } => {
                                if coverage.get(GlyphId(g)).is_some() {
                                    return g.wrapping_add(delta as u16);
                                }
                            }
                            S::Format2 {
                                coverage,
                                substitutes,
                            } => {
                                if let Some(r) =
                                    coverage.get(GlyphId(g)).and_then(|i| substitutes.get(i))
                                {
                                    return r.0;
                                }
                            }
                        }
                    }
                    SubstitutionSubtable::Alternate(a) => {
                        if let Some(set) = a
                            .coverage
                            .get(GlyphId(g))
                            .and_then(|i| a.alternate_sets.get(i))
                        {
                            let n = set.alternates.len();
                            if n > 0 {
                                return set.alternates.get(alt.min(n - 1)).map_or(g, |x| x.0);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        g
    }
}
