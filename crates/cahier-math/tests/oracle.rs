//! Les 110 cas relevés dans Word (`docs/etude/maths-cas-oracle.json`).

mod commun;

use cahier_core::Seq;
use cahier_math::{linear, parse_linear};
use commun::tree;
use serde_json::Value;

const ORACLE: &str = include_str!("../../../docs/etude/maths-cas-oracle.json");

/// Cas non reproduits, avec la raison.
const SKIPPED: [(&str, &str); 8] = [
    ("M012", "extension Cahier : \\choose"),
    ("M022", "bizarrerie de Word (base vide)"),
    ("M068", "extension Cahier : \\bmatrix"),
    ("M069", "extension Cahier : \\vmatrix"),
    ("M103", "bizarrerie de Word (préscript)"),
    ("M104", "bizarrerie de Word (instable)"),
    ("M086", "Word met ∈ dans le run en ℝ"),
    ("M048", "Word met ∈ dans le run en ℝ"),
];

/// Retire les différences de notation : propriétés de colonnes, découpage des suites.
fn simplify(s: &str) -> String {
    let s = s.replace("{mcs=mc:}", "").replace("\\\\", "\\");
    join_plain_runs(&s)
}

/// Deux suites sans style qui se suivent n'en font qu'une (Word les sépare parfois).
fn join_plain_runs(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut open: Option<bool> = None; // suite en cours : sans style ?
    let mut i = 0;
    while i < c.len() {
        match (c[i], open) {
            ('"', None) => {
                open = Some(!out.ends_with(']'));
                out.push('"');
            }
            ('"', Some(true)) if c.get(i + 1) == Some(&' ') && c.get(i + 2) == Some(&'"') => i += 2,
            ('"', Some(_)) => {
                open = None;
                out.push('"');
            }
            (x, _) => out.push(x),
        }
        i += 1;
    }
    out
}

fn cases() -> Vec<(String, String, String)> {
    let v: Value = serde_json::from_str(ORACLE).unwrap();
    v["cas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let s = |k: &str| c[k].as_str().unwrap().to_string();
            (s("id"), s("entree_word"), simplify(&s("arbre")))
        })
        .filter(|c| !SKIPPED.iter().any(|x| x.0 == c.0))
        .collect()
}

#[test]
fn parse_matches_word() {
    let failures: Vec<String> = cases()
        .iter()
        .filter_map(|(id, input, expected)| {
            let got = tree(&parse_linear(input));
            (join_plain_runs(&got) != *expected)
                .then(|| format!("{id} {input}\n  Word   {expected}\n  Cahier {got}"))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} écarts :\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn linear_form_reads_back() {
    let failures: Vec<String> = cases()
        .iter()
        .filter_map(|(id, input, _)| {
            let first: Seq = parse_linear(input);
            let written = linear(&first);
            let again = parse_linear(&written);
            (again != first).then(|| {
                format!(
                    "{id} {input} -> {written}\n  avant {}\n  après {}",
                    tree(&first),
                    tree(&again)
                )
            })
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} écarts :\n{}",
        failures.len(),
        failures.join("\n")
    );
}
