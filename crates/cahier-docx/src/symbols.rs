//! Polices symboles de Word (`Symbol`, `Wingdings`) vers Unicode.

/// `None` : police ordinaire, ou glyphe sans équivalent connu.
pub fn map(font: &str, code: u32) -> Option<String> {
    let low = if (0xF000..=0xF0FF).contains(&code) {
        code - 0xF000
    } else {
        code
    };
    let c = match font.to_ascii_lowercase().as_str() {
        "wingdings" => match low {
            0x6C => '●',
            0x6E => '■',
            0x6F => '□',
            0x71 => '❑',
            0x75 => '◆',
            0x76 => '❖',
            0x9F => '•',
            0xA7 => '▪',
            0xA8 => '◻',
            0xD8 => '➢',
            0xDF => '←',
            0xE0 => '→',
            0xE1 => '↑',
            0xE2 => '↓',
            0xE8 => '➔',
            0xEF => '⇦',
            0xF0 => '⇨',
            0xF1 => '⇧',
            0xF2 => '⇩',
            0xF3 => '⬄',
            0xFB => '✗',
            0xFC => '✓',
            0xFD => '☒',
            0xFE => '☑',
            0x4A => '☺',
            0x4C => '☹',
            0x22 => '✂',
            0x28 => '☎',
            0x2A => '✉',
            _ => return None,
        },
        "wingdings 3" => match low {
            0x22 => '→',
            0x75 => '►',
            0x7D => '▶',
            _ => return None,
        },
        "symbol" => {
            const GREEK: &str = "ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ";
            const SMALL: &str = "αβχδεφγηιϕκλμνοπθρστυϖωξψζ";
            match low {
                0x41..=0x5A => GREEK.chars().nth((low - 0x41) as usize)?,
                0x61..=0x7A => SMALL.chars().nth((low - 0x61) as usize)?,
                0x22 => '∀',
                0x24 => '∃',
                0x27 => '∋',
                0x2D => '−',
                0x40 => '≅',
                0x5C => '∴',
                0x5E => '⊥',
                0xA3 => '≤',
                0xA5 => '∞',
                0xAB => '↔',
                0xAC => '←',
                0xAD => '↑',
                0xAE => '→',
                0xAF => '↓',
                0xB0 => '°',
                0xB1 => '±',
                0xB3 => '≥',
                0xB4 => '×',
                0xB5 => '∝',
                0xB6 => '∂',
                0xB7 => '•',
                0xB8 => '÷',
                0xB9 => '≠',
                0xBA => '≡',
                0xBB => '≈',
                0xC6 => '∅',
                0xC7 => '∩',
                0xC8 => '∪',
                0xCE => '∈',
                0xCF => '∉',
                0xD6 => '√',
                0xD7 => '⋅',
                0xDB => '⇔',
                0xDE => '⇒',
                0xE5 => '∑',
                0xF2 => '∫',
                0x20..=0x3F => char::from_u32(low)?,
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(c.to_string())
}
