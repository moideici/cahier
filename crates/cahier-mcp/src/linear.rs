//! Maths écrites par l'assistant : forme linéaire de Word, noms (`\alpha`) compris, ou un peu de
//! LaTeX. Un nom inconnu est une erreur, jamais du texte silencieux.

use cahier_core::Seq;

use crate::{Error, Result};

/// Remplace les noms comme la correction automatique de Word ; l'espace qui suit un nom est
/// consommée, comme à la frappe.
pub fn expand(linear: &str) -> Result<String> {
    let chars: Vec<char> = linear.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let mut quoted = false;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            quoted = !quoted;
        }
        if c != '\\' || quoted || !chars.get(i + 1).is_some_and(char::is_ascii_alphabetic) {
            out.push(c);
            i += 1;
            continue;
        }
        let mut end = i + 1;
        while chars.get(end).is_some_and(char::is_ascii_alphabetic) {
            end += 1;
        }
        let name: String = chars[i..end].iter().collect();
        let value = cahier_math::replacement(&name).ok_or_else(|| {
            Error::new("math_error", format!("nom inconnu : {name}"))
                .with("hint", "outil math, action search_symbols")
        })?;
        out.push_str(value);
        i = end + usize::from(chars.get(end) == Some(&' '));
    }
    Ok(out)
}

/// Le groupe `{…}` qui commence à `at`, et la position qui le suit.
fn group(s: &[char], at: usize) -> Option<(String, usize)> {
    if s.get(at) != Some(&'{') {
        return None;
    }
    let mut depth = 0;
    for (i, c) in s.iter().enumerate().skip(at) {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((s[at + 1..i].iter().collect(), i + 1));
                }
            }
            _ => {}
        }
    }
    None
}

/// `\frac{a}{b}`, `\sqrt{x}` et les accolades de groupement vers le linéaire.
pub fn from_latex(latex: &str) -> String {
    let s: Vec<char> = latex.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        let rest: String = s[i..].iter().take(6).collect();
        if rest.starts_with("\\frac")
            && let Some((num, next)) = group(&s, i + 5)
            && let Some((den, end)) = group(&s, next)
        {
            out.push_str(&format!("({})/({})", from_latex(&num), from_latex(&den)));
            i = end;
        } else if rest.starts_with("\\sqrt")
            && let Some((body, end)) = group(&s, i + 5)
        {
            out.push_str(&format!("\\sqrt({})", from_latex(&body)));
            i = end;
        } else if let Some((body, end)) = group(&s, i) {
            out.push_str(&format!("({})", from_latex(&body)));
            i = end;
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    out
}

/// L'arbre d'une équation.
pub fn parse(text: &str, latex: bool) -> Result<Seq> {
    let text = if latex {
        from_latex(text)
    } else {
        text.to_string()
    };
    let seq = cahier_math::parse_linear(&expand(&text)?);
    if seq.is_empty() {
        return Err(Error::new("math_error", "équation vide"));
    }
    Ok(seq)
}
