//! Couleurs et mesures de l'interface : celles de la charte des cours (`cahier_core::charter`),
//! et leurs teintes.

use cahier_core::charter;

pub type Rgba = [u8; 4];

pub const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
    [r, g, b, 255]
}

/// `#RRGGBB` opaque ; noir si la valeur est invalide.
pub fn hex(s: &str) -> Rgba {
    let [r, g, b] = charter::rgb(s).unwrap_or_default();
    [r, g, b, 255]
}

pub const NAVY: Rgba = rgb(0x19, 0x32, 0x5B);
pub const ROSE: Rgba = rgb(0xC1, 0x3D, 0x68);
pub const SLATE: Rgba = rgb(0x44, 0x4E, 0x5E);
pub const INK: Rgba = rgb(0x11, 0x16, 0x1F);
pub const PAPER: Rgba = rgb(0xFF, 0xFF, 0xFF);
/// Filet du pied de page de la charte.
pub const RULE: Rgba = rgb(0xCA, 0xCE, 0xD4);
pub const LINE: Rgba = rgb(0xE4, 0xE6, 0xEB);
pub const DESK: Rgba = rgb(0xEC, 0xEE, 0xF2);
/// Survol : bleu nuit très clair.
pub const HOVER: Rgba = rgb(0xEE, 0xF1, 0xF7);
/// Bouton enfoncé.
pub const PRESSED: Rgba = rgb(0xDB, 0xE2, 0xEF);
pub const DISABLED: Rgba = rgb(0xB4, 0xB9, 0xC2);
pub const SELECTION: Rgba = [0x19, 0x32, 0x5B, 46];
pub const FOUND: Rgba = [0xC1, 0x3D, 0x68, 46];

pub const UI: &str = charter::SANS;
/// Symboles de maths dans l’interface.
pub const MATH_UI: &str = charter::MATH;
pub const HEADING: &str = charter::HEADING;
pub const MONO: &str = charter::MONO;

pub const TITLE_H: f32 = 40.0;
pub const TABS_H: f32 = 34.0;
pub const RIBBON_H: f32 = 112.0;
pub const STATUS_H: f32 = 28.0;
pub const NAV_W: f32 = 264.0;
pub const PAGE_GAP: f32 = 20.0;
