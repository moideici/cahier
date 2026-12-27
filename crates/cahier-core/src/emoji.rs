//! Ce qu'on voit comme un seul caractère. Les positions du document comptent des scalaires
//! Unicode ; le curseur et l'effacement, eux, avancent par groupe (emoji composé, lettre et son
//! accent combinant).

use unicode_segmentation::UnicodeSegmentation;

/// Positions (en scalaires) qui commencent un groupe, fin du texte comprise.
pub fn boundaries(text: &str) -> Vec<usize> {
    let mut out = vec![0];
    let mut at = 0;
    for g in text.graphemes(true) {
        at += g.chars().count();
        out.push(at);
    }
    out
}

/// Première frontière après `offset` ; la fin du texte au-delà.
pub fn next_boundary(text: &str, offset: usize) -> usize {
    let all = boundaries(text);
    all.iter()
        .copied()
        .find(|&b| b > offset)
        .unwrap_or_else(|| all.last().copied().unwrap_or(0))
}

/// Dernière frontière avant `offset` ; 0 au début.
pub fn prev_boundary(text: &str, offset: usize) -> usize {
    boundaries(text)
        .into_iter()
        .rev()
        .find(|&b| b < offset)
        .unwrap_or(0)
}

/// Caractères que Windows montre en couleur sans qu'on le demande (`Emoji_Presentation`, plus le
/// bloc des pictogrammes).
fn pictograph(c: char) -> bool {
    matches!(u32::from(c),
        0x1F004 | 0x1F0CF | 0x1F18E | 0x1F191..=0x1F19A | 0x1F1E6..=0x1F1FF | 0x1F201 | 0x1F21A
        | 0x1F22F | 0x1F232..=0x1F236 | 0x1F238..=0x1F23A | 0x1F250..=0x1F251
        | 0x1F300..=0x1F5FF | 0x1F600..=0x1F64F | 0x1F680..=0x1F6FF | 0x1F7E0..=0x1F7F0
        | 0x1F900..=0x1F9FF | 0x1FA70..=0x1FAFF
        | 0x231A..=0x231B | 0x23E9..=0x23EC | 0x23F0 | 0x23F3 | 0x25FD..=0x25FE | 0x2614..=0x2615
        | 0x2648..=0x2653 | 0x267F | 0x2693 | 0x26A1 | 0x26AA..=0x26AB | 0x26BD..=0x26BE
        | 0x26C4..=0x26C5 | 0x26CE | 0x26D4 | 0x26EA | 0x26F2..=0x26F3 | 0x26F5 | 0x26FA | 0x26FD
        | 0x2705 | 0x270A..=0x270B | 0x2728 | 0x274C | 0x274E | 0x2753..=0x2755 | 0x2757
        | 0x2795..=0x2797 | 0x27B0 | 0x27BF | 0x2B1B..=0x2B1C | 0x2B50 | 0x2B55)
}

/// Le groupe se dessine-t-il en emoji de couleur ? `❤` seul reste du texte, `❤️` (avec son
/// sélecteur) devient un emoji ; `U+FE0E` force la forme texte.
pub fn is_color(cluster: &str) -> bool {
    !cluster.contains('\u{FE0E}')
        && (cluster.contains('\u{FE0F}')
            || cluster.contains('\u{20E3}')
            || cluster.chars().next().is_some_and(pictograph))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_composed_emoji_is_one_step() {
        let s = "a👨‍👩‍👧👍🏽❤️é";
        // a, famille (5), pouce teinté (2), cœur (2), é précomposé.
        assert_eq!(boundaries(s), [0, 1, 6, 8, 10, 11]);
        assert_eq!(next_boundary(s, 1), 6);
        assert_eq!(prev_boundary(s, 6), 1);
        assert_eq!(prev_boundary(s, 0), 0);
        assert!(is_color("❤️") && !is_color("❤") && is_color("🙂") && !is_color("a"));
    }
}
