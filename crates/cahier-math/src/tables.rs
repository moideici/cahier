//! Tables de Word, lues dans `docs/reference-word/` à la compilation (jamais retapées).

use std::collections::HashMap;
use std::sync::OnceLock;

const AUTOCORRECT: &str = include_str!("../../../docs/reference-word/math-autocorrect.json");
const FUNCTIONS: &str = include_str!("../../../docs/reference-word/math-functions.json");

/// Entrées que ce Word n'a pas et que Cahier ajoute (`docs/etude/maths.md` § 3.2). Elles ne
/// changent le sens d'aucune entrée de Word : un test le vérifie.
const EXTENSIONS: [(&str, &str); 5] = [
    ("\\bmatrix", "ⓢ"),
    ("\\vmatrix", "⒱"),
    ("\\Bmatrix", "Ⓢ"),
    ("\\choose", "⒞"),
    ("\\over", "/"),
];

/// Les 780 corrections automatiques de Word : nom → remplacement.
pub fn autocorrect() -> &'static HashMap<String, String> {
    static T: OnceLock<HashMap<String, String>> = OnceLock::new();
    T.get_or_init(|| {
        let v: serde_json::Value = serde_json::from_str(AUTOCORRECT.trim_start_matches('\u{feff}'))
            .expect("math-autocorrect.json");
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| {
                Some((
                    e["name"].as_str()?.to_string(),
                    e["value"].as_str()?.to_string(),
                ))
            })
            .collect()
    })
}

/// Remplacement d'un nom : la liste de Word d'abord, puis les ajouts de Cahier.
pub fn replacement(name: &str) -> Option<&'static str> {
    autocorrect()
        .get(name)
        .map(String::as_str)
        .or_else(|| EXTENSIONS.iter().find(|(n, _)| *n == name).map(|(_, v)| *v))
}

pub(crate) fn extensions() -> &'static [(&'static str, &'static str)] {
    &EXTENSIONS
}

/// Les 55 fonctions reconnues par Word.
pub fn functions() -> &'static [String] {
    static T: OnceLock<Vec<String>> = OnceLock::new();
    T.get_or_init(|| {
        serde_json::from_str(FUNCTIONS.trim_start_matches('\u{feff}')).expect("math-functions.json")
    })
}
