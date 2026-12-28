//! Correcteur orthographique et correction automatique, sans fenêtre. Textes inventés.

use std::ffi::OsString;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

use cahier_app::proofing::external::factory_with;
use cahier_app::proofing::speller::{Factory, Issue, Speller};
use cahier_app::{App, InputEvent};
use serde_json::{Value, json};

/// Un correcteur factice : chaque langue connaît ses quelques mots.
struct Fake;

impl Speller for Fake {
    fn languages(&mut self) -> Vec<String> {
        vec!["fr-FR".into(), "en-US".into()]
    }
    fn check(&mut self, lang: &str, text: &str) -> Vec<Issue> {
        let known: &[&str] = if lang == "en-US" {
            &["the", "cat", "sleeps", "on", "mat"]
        } else {
            &["le", "chat", "dort", "sur", "tapis", "un", "été"]
        };
        let chars: Vec<char> = text.chars().collect();
        let mut out = Vec::new();
        let mut start = 0;
        for i in 0..=chars.len() {
            if i == chars.len() || !(chars[i].is_alphanumeric() || chars[i] == '’') {
                let word: String = chars[start..i].iter().collect();
                if !word.is_empty() && !known.contains(&word.to_lowercase().as_str()) {
                    out.push(Issue {
                        start,
                        len: i - start,
                        ..Issue::default()
                    });
                }
                start = i + 1;
            }
        }
        out
    }
    fn suggest(&mut self, _lang: &str, word: &str) -> Vec<String> {
        if word == "chta" {
            vec!["chat".into()]
        } else {
            Vec::new()
        }
    }
}

fn fake() -> Factory {
    Box::new(|| Some(Box::new(Fake)))
}

fn dir() -> PathBuf {
    std::env::temp_dir().join(cahier_core::id::new('t'))
}

fn app(factory: Option<Factory>) -> App {
    let mut app = App::blank(dir());
    if let Some(f) = factory {
        // Les fautes factices sont en minuscules : pas de majuscule automatique ici.
        run(&mut app, "review.autocorrect", Value::Null);
        click(&mut app, "auto:majuscule");
        key(&mut app, "Échap");
        app.start_spelling(f);
        app.finish_checking();
    }
    app
}

fn typed(app: &mut App, text: &str) {
    app.handle(&InputEvent::Type { text: text.into() }).unwrap();
}

fn key(app: &mut App, key: &str) {
    app.handle(&InputEvent::Key {
        key: key.into(),
        mods: Default::default(),
        text: None,
    })
    .unwrap();
    app.finish_checking();
}

fn click(app: &mut App, on: &str) {
    app.handle(&InputEvent::Click { on: on.into() }).unwrap();
    app.finish_checking();
}

fn run(app: &mut App, id: &str, params: Value) {
    app.command(id, &params).unwrap();
    app.finish_checking();
}

fn text(app: &App) -> String {
    app.editor
        .doc
        .leaves()
        .iter()
        .filter_map(|b| b.content())
        .map(|c| cahier_core::inline::plain(c))
        .collect::<Vec<_>>()
        .join("\n")
}

fn words(app: &mut App) -> Vec<String> {
    app.finish_checking();
    app.document_mistakes()
        .into_iter()
        .map(|m| m.word)
        .collect()
}

#[test]
fn abbreviations_expand_and_ctrl_z_undoes_only_that() {
    let mut a = app(None);
    typed(&mut a, "cmt ");
    assert_eq!(text(&a), "Comment ");
    // Chaque correction a son pas : la majuscule, puis l'abréviation.
    run(&mut a, "edit.undo", Value::Null);
    assert_eq!(text(&a), "comment ");
    run(&mut a, "edit.undo", Value::Null);
    assert_eq!(text(&a), "cmt ");
    typed(&mut a, "Pk, BCP DS pcq.");
    assert_eq!(text(&a), "cmt Pourquoi, BCP DS parce que.");
    key(&mut a, "Entrée");
    typed(&mut a, "tjs");
    key(&mut a, "Entrée");
    assert_eq!(text(&a), "cmt Pourquoi, BCP DS parce que.\nToujours\n");
}

#[test]
fn a_sentence_takes_its_capital() {
    let mut a = app(None);
    typed(
        &mut a,
        "bonjour. pcq oui ! voir p. deux, etc. puis l’école ",
    );
    assert_eq!(
        text(&a),
        "Bonjour. Parce que oui\u{a0}! Voir p. deux, etc. puis l’école "
    );
    key(&mut a, "Entrée");
    typed(&mut a, "été");
    key(&mut a, "Entrée");
    assert!(text(&a).ends_with("\nÉté\n"), "{}", text(&a));
    // Désactivée dans la fenêtre Correction automatique ; le remplacement reste.
    run(&mut a, "review.autocorrect", Value::Null);
    click(&mut a, "auto:majuscule");
    key(&mut a, "Échap");
    typed(&mut a, "cmt ");
    assert!(text(&a).ends_with("\ncomment "), "{}", text(&a));
}

#[test]
fn not_in_equations() {
    let mut a = app(None);
    run(&mut a, "equation.toggle", Value::Null);
    typed(&mut a, "pr cmt ");
    let block = a.editor.doc.leaves()[0].to_json().to_string();
    assert!(
        !block.contains("comment") && !block.contains("pour"),
        "{block}"
    );
}

#[test]
fn own_entries_and_the_window() {
    let mut a = app(None);
    run(&mut a, "review.autocorrect", Value::Null);
    typed(&mut a, "stt");
    click(&mut a, "champ:Par");
    typed(&mut a, "statistiques");
    key(&mut a, "Entrée");
    // Désactiver une entrée intégrée en cliquant sa case.
    typed(&mut a, "cmt");
    click(&mut a, "auto:case:cmt");
    key(&mut a, "Échap");
    typed(&mut a, "stt cmt ");
    assert_eq!(text(&a), "Statistiques cmt ");
    // Les choix sont gardés dans les données de la personne.
    let rows = a.autocorrect.rows("stt");
    assert_eq!(rows[0].to, "statistiques");
    assert!(!a.autocorrect.rows("cmt")[0].enabled);
}

#[test]
fn completion_of_a_day() {
    let mut a = app(None);
    typed(&mut a, "merc");
    key(&mut a, "Entrée");
    assert_eq!(text(&a), "mercredi");
}

#[test]
fn mistakes_suggestions_ignore_add() {
    let mut a = app(Some(fake()));
    typed(&mut a, "le chta dort sur le zorg et le blip ");
    assert_eq!(words(&mut a), ["chta", "zorg", "et", "blip"]);
    // F7 : la première faute après le curseur, en reprenant au début.
    key(&mut a, "F7");
    click(&mut a, "item:chat");
    assert_eq!(text(&a), "le chat dort sur le zorg et le blip ");
    // Le menu suit sur la faute suivante.
    click(&mut a, "item:Ignorer");
    click(&mut a, "item:Ajouter au dictionnaire");
    click(&mut a, "item:Ignorer tout");
    assert!(words(&mut a).is_empty());
    assert_eq!(a.status(), Some("Vérification terminée : aucune faute"));
    typed(&mut a, " zorg et blip ");
    assert_eq!(words(&mut a), ["zorg"]);
}

#[test]
fn language_is_detected_or_chosen() {
    let mut a = app(Some(fake()));
    typed(&mut a, "the cat sleeps on the mat ");
    assert!(words(&mut a).is_empty(), "{:?}", words(&mut a));
    key(&mut a, "Entrée");
    typed(&mut a, "le cat ");
    assert_eq!(words(&mut a), ["cat"]);
    run(&mut a, "format.language", json!({"lang": "zxx"}));
    // Au curseur, la langue vaut pour ce qui suit ; le menu l'applique au paragraphe.
    click(&mut a, "menu:Language");
    click(&mut a, "item:Ne pas vérifier");
    assert!(words(&mut a).is_empty());
    click(&mut a, "menu:Language");
    click(&mut a, "item:Anglais");
    assert_eq!(words(&mut a), ["le"]);
}

#[test]
fn right_click_opens_the_suggestions() {
    let mut a = app(Some(fake()));
    typed(&mut a, "chta ");
    a.finish_checking();
    let hit = a.document_mistakes()[0].clone();
    assert_eq!((hit.from, hit.to), (0, 4));
    key(&mut a, "F7");
    key(&mut a, "Échap");
    let caret = a.targets();
    assert!(!caret.iter().any(|h| h.name == "item:chat"));
    // Le mot reste sélectionné : un clic droit dessus rouvre ses corrections.
    let (x, y) = word_point(&mut a);
    a.handle(&InputEvent::ContextMenu { x, y }).unwrap();
    a.finish_checking();
    click(&mut a, "item:chat");
    assert_eq!(text(&a), "chat ");
}

/// Un point sur le premier mot : on balaie le haut de la page jusqu'à ce que le menu s'ouvre.
fn word_point(a: &mut App) -> (f32, f32) {
    for y in (150..500).step_by(4) {
        for x in (100..900).step_by(12) {
            let (x, y) = (x as f32, y as f32);
            a.handle(&InputEvent::ContextMenu { x, y }).unwrap();
            let open = a.targets().iter().any(|h| h.name == "item:Ignorer");
            if open {
                key(a, "Échap");
                return (x, y);
            }
        }
    }
    panic!("aucun point ne propose de correction");
}

/// Le vrai correcteur de Windows, s'il a le français.
#[cfg(windows)]
#[test]
fn windows_speller_in_french() {
    let mut a = app(Some(cahier_app::proofing::windows::factory()));
    typed(
        &mut a,
        "Aujourd'hui l'élève apprend la géométrie ; le le triangle a une aire é l'ortografe est fausse 😀 mintenant.",
    );
    let found = a.document_mistakes();
    let found = if found.is_empty() {
        a.finish_checking();
        a.document_mistakes()
    } else {
        found
    };
    let words: Vec<&str> = found.iter().map(|m| m.word.as_str()).collect();
    assert!(words.contains(&"mintenant"), "{words:?}");
    assert!(words.iter().any(|w| w.contains("ortografe")), "{words:?}");
    assert!(found.iter().any(|m| m.repeated), "{found:?}");
    assert!(
        !words
            .iter()
            .any(|w| w.contains("Aujourd") || w.contains("élève")),
        "{words:?}"
    );
}

/// Le vrai correcteur Hunspell ; sauté sans le dictionnaire français, sauf en intégration
/// continue, qui doit l'avoir.
#[cfg(not(windows))]
#[test]
fn hunspell_speller_in_french() {
    if !std::path::Path::new("/usr/share/hunspell/fr_FR.dic").is_file() {
        assert!(std::env::var_os("CI").is_none(), "hunspell-fr manque");
        return;
    }
    let mut a = app(Some(cahier_app::proofing::hunspell::factory()));
    typed(
        &mut a,
        "Aujourd’hui l’élève apprend la géométrie ; nous nous exerçons et le le triangle a \
         peut-être une aire. L'ortografe est fausse 😀 mintenant, voir https://exemple.fr/zzqx.",
    );
    a.finish_checking();
    let found = a.document_mistakes();
    let words: Vec<&str> = found.iter().map(|m| m.word.as_str()).collect();
    assert_eq!(words.len(), 3, "{words:?}");
    assert_eq!(words[0], "le", "{words:?}");
    assert!(found[0].repeated);
    assert!(words[1].contains("ortografe"), "{words:?}");
    assert_eq!(words[2], "mintenant");
}

/// Importation réelle depuis Word, à la demande : `cargo test --test correcteur -- --ignored`.
#[cfg(windows)]
#[test]
#[ignore = "lance Word (invisible)"]
fn imports_word_entries() {
    let mut a = app(None);
    run(&mut a, "review.autocorrect", Value::Null);
    click(&mut a, "auto:importer");
    for _ in 0..3000 {
        a.poll_background();
        if !a.background_pending() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(a.autocorrect.imported() > 500, "{:?}", a.status());
}

/// Un vérificateur externe factice : ce binaire de test, relancé avec un mode en argument.
#[test]
fn fake_verifier() {
    let Some(mode) = std::env::args().find(|a| a.starts_with("mode-")) else {
        return;
    };
    let mut out = std::io::stdout();
    // Les lignes du banc d'essai ne sont pas des réponses.
    writeln!(out).unwrap();
    for line in std::io::stdin().lock().lines() {
        let q: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let mut reply = match q["op"].as_str().unwrap() {
            "languages" => json!({"languages": ["fr-FR"]}),
            _ if mode == "mode-panne" => std::process::exit(3),
            _ if mode == "mode-muet" => continue,
            "suggest" => json!({"suggestions": ["chat"]}),
            _ => {
                let text = q["text"].as_str().unwrap();
                let issues: Vec<Value> = text
                    .find("les cahier ")
                    .map(|at| {
                        json!({"start": text[..at].chars().count(), "len": 10,
                            "kind": "grammar", "suggestions": ["les cahiers"],
                            "explanation": "Les mots du groupe nominal s’accordent entre eux."})
                    })
                    .into_iter()
                    .collect();
                json!({"issues": issues})
            }
        };
        reply["id"] = q["id"].clone();
        writeln!(out, "{reply}").unwrap();
        out.flush().unwrap();
    }
    std::process::exit(0);
}

fn external(mode: &str) -> Factory {
    let mut command: Vec<OsString> = vec![std::env::current_exe().unwrap().into()];
    command.extend(
        [
            "fake_verifier",
            mode,
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ]
        .map(OsString::from),
    );
    factory_with(command, Duration::from_secs(3), fake())
}

#[test]
fn grammar_from_the_external_checker() {
    let mut a = app(Some(external("mode-juste")));
    typed(&mut a, "Range les cahier ");
    run(&mut a, "format.bold", Value::Null);
    typed(&mut a, "rouges ");
    a.finish_checking();
    let found = a.document_mistakes();
    a.finish_checking();
    let found = if found.is_empty() {
        a.document_mistakes()
    } else {
        found
    };
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].grammar);
    assert_eq!(found[0].word, "les cahier");
    key(&mut a, "F7");
    let names: Vec<String> = a.targets().into_iter().map(|h| h.name).collect();
    assert!(
        names.iter().any(|n| n == "item:Ignorer une fois"),
        "{names:?}"
    );
    assert!(!names.iter().any(|n| n == "item:Ignorer tout"), "{names:?}");
    click(&mut a, "item:les cahiers");
    assert_eq!(text(&a), "Range les cahiers rouges ");
    // Le gras de la suite est resté.
    let block = a.editor.doc.leaves()[0].to_json().to_string();
    assert!(block.contains("\"rouges \""), "{block}");
    typed(&mut a, "");
    run(&mut a, "edit.undo", Value::Null);
    key(&mut a, "F7");
    click(&mut a, "item:Ignorer une fois");
    assert!(words(&mut a).is_empty(), "{:?}", words(&mut a));
}

/// Absent, planté ou muet : le correcteur du système prend le relais.
#[test]
fn falls_back_without_the_external_checker() {
    let absent = factory_with(
        vec!["programme-absent-xyz".into()],
        Duration::from_secs(1),
        fake(),
    );
    for factory in [absent, external("mode-panne"), external("mode-muet")] {
        let mut a = app(Some(factory));
        typed(&mut a, "Le chta dort ");
        assert_eq!(words(&mut a), ["chta"]);
    }
}
