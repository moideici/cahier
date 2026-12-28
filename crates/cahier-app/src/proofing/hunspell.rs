//! Le correcteur sous Linux : les dictionnaires Hunspell du système (`hunspell-fr`,
//! `hunspell-en-us`…), lus par `spellbook`. Orthographe et mots répétés ; pas de grammaire.

use std::collections::HashMap;
use std::path::PathBuf;

use spellbook::Dictionary;

use super::speller::{Factory, Issue, Speller};

const FOLDERS: [&str; 2] = ["/usr/share/hunspell", "/usr/share/myspell/dicts"];

/// Mots qu'on double à bon droit (« nous nous levons »).
const DOUBLED: [&str; 2] = ["nous", "vous"];

struct System {
    /// Étiquette (`fr-FR`) et chemin du dictionnaire, sans extension.
    installed: Vec<(String, PathBuf)>,
    loaded: HashMap<String, Option<Dictionary>>,
}

/// `fr_FR.aff` et `fr_FR.dic` donnent `fr-FR`. Les noms sans région sont des doublons.
fn installed() -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for folder in FOLDERS {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "aff") || !path.with_extension("dic").is_file() {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some((lang, region)) = name.split_once('_') else {
                continue;
            };
            let tag = format!("{lang}-{region}");
            if !out.iter().any(|(t, _)| *t == tag) {
                out.push((tag, path.with_extension("")));
            }
        }
    }
    out.sort();
    out
}

/// En UTF-8, ou à défaut en Latin-1 (certains dictionnaires anciens).
fn read(path: PathBuf) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(
        String::from_utf8(bytes)
            .unwrap_or_else(|e| e.into_bytes().iter().map(|&b| char::from(b)).collect()),
    )
}

/// Mots d'un texte, en positions de caractères : lettres, chiffres, et apostrophes ou traits
/// d'union intérieurs. Les adresses sont laissées de côté.
fn words(text: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let end = at
            + text[at..]
                .iter()
                .position(|c| c.is_whitespace())
                .unwrap_or(text.len() - at);
        let chunk: String = text[at..end].iter().collect();
        if !(chunk.contains("://") || chunk.contains('@') || chunk.contains("www.")) {
            let inner = |c: char| c.is_alphanumeric() || matches!(c, '\'' | '’' | '-');
            let mut i = at;
            while i < end {
                if !text[i].is_alphanumeric() {
                    i += 1;
                    continue;
                }
                let mut j = i;
                while j < end && inner(text[j]) {
                    j += 1;
                }
                let next = j;
                while !text[j - 1].is_alphanumeric() {
                    j -= 1;
                }
                out.push((i, j));
                i = next;
            }
        }
        at = end + 1;
    }
    out
}

/// Le mot, ou chacune de ses parties entre traits d'union.
fn known(dictionary: &Dictionary, word: &str) -> bool {
    let word = word.replace('’', "'");
    dictionary.check(&word)
        || (word.contains('-') && word.split('-').all(|p| p.is_empty() || dictionary.check(p)))
}

impl System {
    fn dictionary(&mut self, lang: &str) -> Option<&Dictionary> {
        let installed = &self.installed;
        self.loaded
            .entry(lang.to_string())
            .or_insert_with(|| {
                let (_, path) = installed.iter().find(|(t, _)| t == lang)?;
                let aff = read(path.with_extension("aff"))?;
                let dic = read(path.with_extension("dic"))?;
                Dictionary::new(&aff, &dic).ok()
            })
            .as_ref()
    }
}

impl Speller for System {
    fn languages(&mut self) -> Vec<String> {
        self.installed.iter().map(|(t, _)| t.clone()).collect()
    }

    fn check(&mut self, lang: &str, text: &str) -> Vec<Issue> {
        let Some(dictionary) = self.dictionary(lang) else {
            return Vec::new();
        };
        let chars: Vec<char> = text.chars().collect();
        let mut out = Vec::new();
        let mut previous: Option<(String, usize)> = None;
        for (start, end) in words(&chars) {
            let word: String = chars[start..end].iter().collect();
            let lower = word.to_lowercase();
            let repeated = previous.as_ref().is_some_and(|(w, to)| {
                *w == lower
                    && chars[*to..start].iter().all(|c| c.is_whitespace())
                    && lower.chars().all(char::is_alphabetic)
                    && !DOUBLED.contains(&lower.as_str())
            });
            previous = Some((lower, end));
            if repeated || !known(dictionary, &word) {
                out.push(Issue {
                    start,
                    len: end - start,
                    repeated,
                    ..Issue::default()
                });
            }
        }
        out
    }

    fn suggest(&mut self, lang: &str, word: &str) -> Vec<String> {
        let Some(dictionary) = self.dictionary(lang) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        dictionary.suggest(&word.replace('’', "'"), &mut out);
        if word.contains('’') {
            out.iter_mut().for_each(|s| *s = s.replace('\'', "’"));
        }
        out
    }
}

/// Sans aucun dictionnaire installé, pas de correcteur.
pub fn factory() -> Factory {
    Box::new(|| {
        let installed = installed();
        (!installed.is_empty()).then(|| {
            Box::new(System {
                installed,
                loaded: HashMap::new(),
            }) as Box<dyn Speller>
        })
    })
}
