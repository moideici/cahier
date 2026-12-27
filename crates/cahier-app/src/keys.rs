//! Du clavier à la commande. Les combinaisons viennent du registre (donc de
//! `docs/reference-word/raccourcis.json`) ; AltGr est toujours une saisie.

use std::collections::HashMap;

use cahier_core::Registry;

use crate::input::Modifiers;

/// Notation de Word en français : `Ctrl+Alt+Maj+Touche`.
pub fn combo(key: &str, mods: Modifiers) -> String {
    let mut s = String::new();
    if mods.ctrl {
        s.push_str("Ctrl+");
    }
    if mods.alt {
        s.push_str("Alt+");
    }
    if mods.shift {
        s.push_str("Maj+");
    }
    s.push_str(key);
    s
}

/// `Ctrl+Alt` qui produit un autre caractère que la touche elle-même : c'est AltGr.
pub fn is_alt_gr(key: &str, mods: Modifiers, text: Option<&str>) -> bool {
    mods.ctrl
        && mods.alt
        && text.is_some_and(|t| {
            !t.is_empty() && !t.chars().any(char::is_control) && !t.eq_ignore_ascii_case(key)
        })
}

/// Raccourcis que Word donne à une commande que le registre ne leur rattache pas.
const EXTRA: &[(&str, &str)] = &[
    ("Ctrl+F", "view.find"),
    ("Ctrl+H", "edit.replace_all"),
    ("Ctrl+K", "insert.link"),
    ("Ctrl+O", "file.open"),
    ("Ctrl+V", "edit.paste"),
    ("Maj+Insert", "edit.paste"),
    ("Ctrl+D", "format.set"),
    ("Ctrl+Maj+P", "format.size"),
    ("Ctrl+Maj+E", "format.size"),
    ("Ctrl+Maj+L", "para.bullets"),
    ("Ctrl+Maj+S", "style.apply"),
];

pub struct Shortcuts(HashMap<String, &'static str>);

impl Default for Shortcuts {
    fn default() -> Self {
        let mut map = HashMap::new();
        for command in Registry.all() {
            for s in command.shortcuts() {
                map.entry(s.to_string()).or_insert(command.id);
            }
        }
        for (s, id) in EXTRA {
            map.insert((*s).to_string(), *id);
        }
        Shortcuts(map)
    }
}

impl Shortcuts {
    pub fn command(&self, key: &str, mods: Modifiers) -> Option<&'static str> {
        self.0.get(&combo(key, mods)).copied()
    }

    /// Première combinaison d'une commande, pour les infobulles.
    pub fn of(&self, id: &str) -> Option<&str> {
        Registry
            .get(id)?
            .shortcuts()
            .first()
            .copied()
            .or_else(|| EXTRA.iter().find(|e| e.1 == id).map(|e| e.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: Modifiers = Modifiers {
        ctrl: true,
        shift: false,
        alt: false,
    };
    const ALTGR: Modifiers = Modifiers {
        ctrl: true,
        shift: false,
        alt: true,
    };

    #[test]
    fn french_word_shortcuts() {
        let s = Shortcuts::default();
        assert_eq!(s.command("G", CTRL), Some("format.bold"));
        assert_eq!(s.command("S", CTRL), Some("file.save"));
        assert_eq!(s.command("Z", CTRL), Some("edit.undo"));
        assert_eq!(s.command("F", CTRL), Some("view.find"));
        let alt = Modifiers {
            alt: true,
            ..Default::default()
        };
        assert_eq!(s.command("=", alt), Some("equation.toggle"));
    }

    #[test]
    fn alt_gr_types_a_character() {
        assert!(is_alt_gr("E", ALTGR, Some("€")));
        assert!(is_alt_gr("0", ALTGR, Some("@")));
        assert!(!is_alt_gr("E", ALTGR, None));
        assert!(!is_alt_gr("E", ALTGR, Some("e")));
        assert!(!is_alt_gr("E", CTRL, Some("€")));
    }
}
