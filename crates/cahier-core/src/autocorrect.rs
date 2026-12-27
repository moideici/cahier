//! Correction automatique comme Word : une abréviation suivie d'une espace ou d'une ponctuation
//! est remplacée. La table est fournie par l'application (entrées de Word, abréviations d'élève,
//! entrées de la personne) ; ce module ne dit que quand et comment remplacer.

use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
struct Target {
    to: String,
    /// Tapée tout en majuscules, l'abréviation reste telle quelle (`DS` : devoir surveillé).
    keep_caps: bool,
}

#[derive(Clone, Debug, Default)]
pub struct AutoCorrect {
    entries: HashMap<String, Target>,
    /// Longueur de la plus longue abréviation, en caractères.
    longest: usize,
    /// Majuscule en début de phrase.
    pub capitals: bool,
}

/// Ce qui, avant l'abréviation, la détache du texte.
fn opens(c: char) -> bool {
    c.is_whitespace() || "([{«\"'’“‘—–".contains(c)
}

/// Ce qui, après un mot, déclenche le remplacement.
fn closes(c: char) -> bool {
    c.is_whitespace() || ".,;:!?)]}»\"'’”…".contains(c)
}

/// Ce qui termine un mot au point de lui donner sa majuscule. Pas le point : « www. », « etc. »
/// ne sont pas finis ; l'espace qui suit s'en charge.
fn ends_word(c: char) -> bool {
    c.is_whitespace() || ",;:!?".contains(c)
}

/// Abréviations après lesquelles la phrase continue.
const ABBREVIATIONS: &[&str] = &[
    "apr", "av", "cf", "chap", "dr", "env", "etc", "ex", "fig", "hab", "mlle", "mm", "mme", "pp",
    "ref", "réf", "st", "ste", "tél", "vol", "vs", "éd",
];

/// Le point en `dot` finit-il une phrase ?
fn full_stop(chars: &[char], dot: usize) -> bool {
    let from = chars[..dot]
        .iter()
        .rposition(|c| c.is_whitespace() || "([{«\"'’“‘".contains(*c))
        .map_or(0, |i| i + 1);
    let word: String = chars[from..dot].iter().collect();
    let initial = word.chars().count() == 1 && word.chars().all(char::is_alphabetic);
    // « J.-C. », « c.-à-d. » et les points de suspension ne finissent rien ici.
    !(initial || word.contains('.') || ABBREVIATIONS.contains(&word.to_lowercase().as_str()))
}

/// Une phrase commence-t-elle en `start` : début du paragraphe, ou après « . », « ! », « ? ».
fn starts_sentence(chars: &[char], start: usize) -> bool {
    let mut at = start;
    let mut spaced = false;
    while at > 0 {
        let c = chars[at - 1];
        if c == '\n' || !(c.is_whitespace() || "([{«\"“‘-–—".contains(c)) {
            break;
        }
        spaced |= c.is_whitespace();
        at -= 1;
    }
    if at == 0 {
        return true;
    }
    while at > 0 && ")]\"”’".contains(chars[at - 1]) {
        at -= 1;
    }
    spaced
        && at > 0
        && (matches!(chars[at - 1], '!' | '?') || chars[at - 1] == '.' && full_stop(chars, at - 1))
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

impl AutoCorrect {
    pub fn add(&mut self, from: &str, to: &str, keep_caps: bool) {
        if from.is_empty() || from == to {
            return;
        }
        self.longest = self.longest.max(from.chars().count());
        let to = to.into();
        self.entries.insert(from.into(), Target { to, keep_caps });
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Remplacement d'une abréviation telle que tapée, majuscules comprises, comme Word :
    /// « cmt » → « comment », « Cmt » → « Comment », « CMT » → « COMMENT ».
    pub fn replacement(&self, typed: &str) -> Option<String> {
        if let Some(t) = self.entries.get(typed) {
            return Some(t.to.clone());
        }
        let lower = typed.to_lowercase();
        let target = self.entries.get(&lower)?;
        let letters: Vec<char> = typed.chars().filter(|c| c.is_alphabetic()).collect();
        let first_upper = letters.first().is_some_and(|c| c.is_uppercase());
        let all_upper = letters.len() > 1 && letters.iter().all(|c| c.is_uppercase());
        let initial_only = first_upper && letters[1..].iter().all(|c| c.is_lowercase());
        if all_upper {
            (!target.keep_caps).then(|| target.to.to_uppercase())
        } else if initial_only {
            Some(capitalize(&target.to))
        } else {
            None
        }
    }

    /// Le mot qui vient d'être fini au curseur `at` (`typed` : le caractère qui le termine est
    /// juste avant) : sa position.
    pub fn finished_word(&self, chars: &[char], at: usize, typed: bool) -> Option<usize> {
        let mut end = at.min(chars.len());
        if typed {
            if end < 2 || !ends_word(chars[end - 1]) || ends_word(chars[end - 2]) {
                return None;
            }
            end -= 1;
        }
        // Le trait d'union ne coupe pas : « peut-être » prend sa majuscule au début.
        let start = chars[..end]
            .iter()
            .rposition(|c| c.is_whitespace() || "([{«\"“‘".contains(*c))
            .map_or(0, |i| i + 1);
        (start < end).then_some(start)
    }

    /// La majuscule du mot qui commence en `start`, s'il ouvre une phrase. Un mot qui porte déjà
    /// une majuscule ou un chiffre (« pH », « H2O »), une adresse ou un repère « a) » restent.
    pub fn capital(&self, chars: &[char], start: usize) -> Option<String> {
        if !self.capitals || !chars.get(start)?.is_lowercase() {
            return None;
        }
        let word: String = chars[start..]
            .iter()
            .take_while(|c| !c.is_whitespace())
            .collect();
        let kept = word.chars().any(|c| c.is_uppercase() || c.is_numeric())
            || word.contains('@')
            || word.contains("://")
            || word.starts_with("www.")
            || word.chars().nth(1) == Some(')');
        if kept || !starts_sentence(chars, start) {
            return None;
        }
        let mut upper = chars[start].to_uppercase();
        let first = upper.next()?;
        // Une position pour une : sinon on ne touche pas.
        upper.next().is_none().then(|| first.to_string())
    }

    /// L'abréviation qui finit juste avant la position `end` : début et remplacement.
    fn word_before(&self, chars: &[char], end: usize) -> Option<(usize, String)> {
        // La plus longue d'abord : « a t il » avant « il ».
        let first = end.saturating_sub(self.longest);
        (first..end).find_map(|start| {
            if start > 0 && !opens(chars[start - 1]) {
                return None;
            }
            let typed: String = chars[start..end].iter().collect();
            Some((start, self.replacement(&typed)?))
        })
    }

    /// Après la frappe du caractère qui précède `at` : `(début, fin, texte)` à remplacer.
    pub fn after_typed(&self, chars: &[char], at: usize) -> Option<(usize, usize, String)> {
        if at == 0 || at > chars.len() || !closes(chars[at - 1]) {
            return None;
        }
        // Les signes comme « (c) », « ... » ou « --> » finissent par le caractère tapé.
        let typed = chars[at - 1];
        if !typed.is_alphanumeric() && !typed.is_whitespace() {
            let first = at.saturating_sub(self.longest);
            for start in first..at.saturating_sub(1) {
                let from: String = chars[start..at].iter().collect();
                if let Some(t) = self.entries.get(&from) {
                    let letter = from.starts_with(char::is_alphanumeric);
                    if !letter || start == 0 || opens(chars[start - 1]) {
                        return Some((start, at, t.to.clone()));
                    }
                }
            }
        }
        let (start, to) = self.word_before(chars, at - 1)?;
        Some((start, at - 1, to))
    }

    /// L'abréviation au curseur, sans caractère de fin (Entrée).
    pub fn at_end(&self, chars: &[char], at: usize) -> Option<(usize, usize, String)> {
        let (start, to) = self.word_before(chars, at.min(chars.len()))?;
        Some((start, at, to))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> AutoCorrect {
        let mut a = AutoCorrect::default();
        a.add("cmt", "comment", true);
        a.add("abcisse", "abscisse", false);
        a.add("a t il", "a-t-il", false);
        a.add("(c)", "©", false);
        a
    }

    fn after(text: &str) -> Option<String> {
        let chars: Vec<char> = text.chars().collect();
        table().after_typed(&chars, chars.len()).map(|(a, b, to)| {
            let mut out: String = chars[..a].iter().collect();
            out.push_str(&to);
            out.extend(&chars[b..]);
            out
        })
    }

    /// Ce que devient le mot fini par le dernier caractère.
    fn capital(text: &str) -> bool {
        let mut a = table();
        a.capitals = true;
        let chars: Vec<char> = text.chars().collect();
        a.finished_word(&chars, chars.len(), true)
            .and_then(|at| a.capital(&chars, at))
            .is_some()
    }

    #[test]
    fn capitals_like_word() {
        for yes in [
            "bonjour ",
            "Oui. ensuite ",
            "Quoi ? rien,",
            "« voici ",
            "- premier ",
            "l’école ",
            "peut-être ",
            "En 1914. la ",
            "(Voir.) puis ",
        ] {
            assert!(capital(yes), "{yes:?}");
        }
        for no in [
            "Il dit ",
            "Des pommes, etc. puis ",
            "Voir p. suivante ",
            "M. durand ",
            "Vers 50 av. J.-C. environ ",
            "Attends... encore ",
            "pH ",
            "www.exemple.fr ",
            "a) ",
            "Il dit « non ! » puis ",
            "bonjour.",
            "bonjour  ",
        ] {
            assert!(!capital(no), "{no:?}");
        }
    }

    #[test]
    fn replaces_like_word() {
        assert_eq!(after("cmt ").as_deref(), Some("comment "));
        assert_eq!(after("Cmt,").as_deref(), Some("Comment,"));
        assert_eq!(after("l’abcisse ").as_deref(), Some("l’abscisse "));
        assert_eq!(after("ABCISSE ").as_deref(), Some("ABSCISSE "));
        assert_eq!(after("y a t il ").as_deref(), Some("y a-t-il "));
        assert_eq!(after("voir (c)").as_deref(), Some("voir ©"));
        assert_eq!(after("CMT "), None);
        assert_eq!(after("cMt "), None);
        assert_eq!(after("acmt "), None);
        assert_eq!(after("au-cmt "), None);
        assert_eq!(after("cmt"), None);
    }
}
