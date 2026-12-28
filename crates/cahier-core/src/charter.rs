//! Jetons de la charte des cours (`design/charte/charte-cours.md` et `gabarit-lecon.docx`).
//! L'interface et le document utilisent les mêmes.

/// Bleu nuit : ce qu'il faut savoir.
pub const NAVY: &str = "#19325B";
/// Rose : ce qu'il faut éviter.
pub const ROSE: &str = "#C13D68";
/// Gris ardoise : légendes et métadonnées.
pub const SLATE: &str = "#444E5E";
/// Encre : texte et traits.
pub const INK: &str = "#11161F";
/// Fond « Attention - Remarque ».
pub const ROSE_PALE: &str = "#EFE6ED";
/// Fond « Correction ».
pub const LAVENDER: &str = "#F0EAF0";
/// Filet du pied de page.
pub const RULE: &str = "#CACED4";
/// Liens (couleur du gabarit).
pub const LINK: &str = "#0563C1";
pub const PAPER: &str = "#FFFFFF";

pub const SANS: &str = "IBM Plex Sans";
/// Titres : la police que son Word affiche. Lue dans Windows, jamais copiée ; si elle manque,
/// Caladea, embarquée et aux mêmes dimensions, prend sa place.
pub const HEADING: &str = "Cambria";
pub const MONO: &str = "IBM Plex Mono";
pub const MATH: &str = "Cambria Math";

/// `#RRGGBB` vers composantes.
pub fn rgb(hex: &str) -> Option<[u8; 3]> {
    let h = hex.strip_prefix('#')?;
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}
