//! Expressions de lycée frappées touche à touche (`saisie.txt` : frappe, tabulation, arbre).

mod commun;

use cahier_math::{linear, parse_linear};
use commun::{root, tree, type_keys};

const CASES: &str = include_str!("saisie.txt");

fn cases() -> impl Iterator<Item = (&'static str, &'static str)> {
    CASES.lines().filter_map(|l| l.split_once('\t'))
}

#[test]
fn keystrokes_build_the_expected_tree() {
    assert!(cases().count() >= 150);
    let failures: Vec<String> = cases()
        .filter_map(|(keys, expected)| {
            let got = tree(&root(&type_keys(keys)));
            (got != expected).then(|| format!("{keys:?}\n  attendu {expected}\n  obtenu  {got}"))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} écarts :\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Professionnel → linéaire → professionnel ne change pas la structure.
#[test]
fn typed_equations_survive_the_linear_form() {
    let failures: Vec<String> = cases()
        .filter_map(|(keys, _)| {
            let mut first = root(&type_keys(keys));
            // Ce qui est encore linéaire se construit d'abord.
            let mut assist = cahier_math::Assist;
            cahier_core::MathAssist::build_up(&mut assist, &mut first);
            let written = linear(&first);
            let again = parse_linear(&written);
            // Les espaces restées dans une suite ne comptent pas.
            let norm = |s: &cahier_core::Seq| tree(s).replace(' ', "").replace("\"\"", "");
            (norm(&again) != norm(&first)).then(|| {
                format!(
                    "{keys:?} -> {written:?}\n  avant {}\n  après {}",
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
