//! Trois cours inventés (maths, histoire, physique-chimie) pris au clavier et à la souris, puis
//! enregistrés, rouverts et exportés. Les frappes sont dans `tests/cours/*.json`, écrites par
//! `tests/cours/generer.py` ; les captures se refont avec `cahier --rejouer`.
//! `PLAN=1 cargo test --test trois_cours -- --nocapture` écrit le plan de chaque cours.
//! Les fichiers de travail restent dans le dossier temporaire du système.

use std::path::Path;

use cahier_app::{App, InputEvent};
use cahier_core::{Block, BlockKind, Inline, format};

struct Lesson {
    app: App,
}

fn play(name: &str) -> Lesson {
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cours");
    let dir = std::env::temp_dir().join(cahier_core::id::new('t'));
    std::fs::create_dir_all(&dir).unwrap();
    let slashes = |p: &Path| p.display().to_string().replace('\\', "/");
    let script = std::fs::read_to_string(here.join(format!("{name}.json")))
        .unwrap()
        .replace("$COURS", &slashes(&here))
        .replace("$DOSSIER", &slashes(&dir));
    let events: Vec<InputEvent> = serde_json::from_str(&script).unwrap();
    let mut app = App::blank(dir.join("etat"));
    for (i, event) in events.iter().enumerate() {
        app.handle(event)
            .unwrap_or_else(|e| panic!("{name}, événement {} ({event:?}) : {e}", i + 1));
        // Une commande refusée se lit dans la barre d'état : aucune n'est attendue.
        if let Some(message) = app.status() {
            assert!(
                message.starts_with("PDF écrit"),
                "{name}, événement {} ({event:?}) : {message}",
                i + 1
            );
        }
        if matches!(event, InputEvent::Click { on } if on == "ok") {
            assert!(
                !app.targets().iter().any(|h| h.name == "voile"),
                "{name}, événement {} : la boîte est restée",
                i + 1
            );
        }
    }
    if std::env::var_os("PLAN").is_some() {
        println!("===== {name}");
        for b in app.editor.doc.leaves() {
            println!("{}", line(b));
        }
    }
    // Ce qu'on rouvre est ce qu'on avait.
    let again = format::open(&dir.join(format!("{name}.dpr"))).unwrap();
    assert_eq!(again.sections, app.editor.doc.sections, "{name}");
    assert_eq!(again.media.len(), app.editor.doc.media.len(), "{name}");
    assert!(!app.dirty());
    let pdf = std::fs::read(dir.join(format!("{name}.pdf"))).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    let mut reopened = App::blank(dir.join("etat2"));
    reopened.open(&dir.join(format!("{name}.dpr")));
    assert_eq!(reopened.status(), None);
    assert!(!reopened.dirty());
    Lesson { app }
}

fn line(b: &Block) -> String {
    let text = match &b.kind {
        BlockKind::Math { m, .. } => format!("$${}$$", cahier_math::linear(m)),
        BlockKind::Image(_) => "[image]".into(),
        _ => b
            .content()
            .into_iter()
            .flatten()
            .map(|x| match x {
                Inline::Text { text, .. } => text.clone(),
                Inline::Math { m } => format!("${}$", cahier_math::linear(m)),
                Inline::Break => "⏎".into(),
                _ => "¤".into(),
            })
            .collect(),
    };
    let list = b
        .list
        .as_ref()
        .map_or(String::new(), |l| format!(" {}{}", l.id, l.level));
    format!("{}{list} | {text}", b.style.as_deref().unwrap_or("-"))
}

impl Lesson {
    fn lines(&self) -> Vec<String> {
        self.app.editor.doc.leaves().into_iter().map(line).collect()
    }
    #[track_caller]
    fn has(&self, expected: &str) {
        let lines = self.lines();
        assert!(
            lines.iter().any(|l| l == expected),
            "manque « {expected} » dans :\n{}",
            lines.join("\n")
        );
    }
    /// Aucun nom en `\` resté en toutes lettres dans une équation.
    fn everything_built(&self) {
        for l in self.lines() {
            for (i, part) in l.split('$').enumerate() {
                let linear = part.replace("\\/", "").replace("∖{0}", "");
                assert!(
                    i % 2 == 0 || !linear.contains('\\'),
                    "équation non construite : {l}"
                );
            }
        }
    }
    fn count(&self, kind: fn(&BlockKind) -> bool) -> usize {
        self.app
            .editor
            .doc
            .sections
            .iter()
            .flat_map(|s| s.blocks.iter())
            .filter(|b| kind(&b.kind))
            .count()
    }
}

fn is_table(k: &BlockKind) -> bool {
    matches!(k, BlockKind::Table { .. })
}
fn is_image(k: &BlockKind) -> bool {
    matches!(k, BlockKind::Image(_))
}

#[test]
fn a_maths_lesson() {
    let lesson = play("maths");
    lesson.everything_built();
    assert_eq!((lesson.count(is_table), lesson.count(is_image)), (1, 1));
    lesson.has("listBullet bullet0 | Si $r>0 $, la suite est croissante\u{a0};");
    lesson.has("listNumber number0 | Calculer la raison.");
    lesson.has("caption | Tableau 1 — dérivées usuelles");
    lesson.has("caption | Figure 1 — allure de la courbe");
    lesson.has("heading2 | Pour aller plus loin");
    lesson.has("bodyText | $$x_1,2=(-b±√Δ)/2a$$");
    lesson.has("bodyText | $$√(n&x)=x^(1/n)$$");
}

#[test]
fn a_history_lesson() {
    let lesson = play("histoire");
    lesson.has("listBullet bullet1 | Sur le sel et sur le vin,");
    lesson.has("listNumber number0 | L’évêque contrôle les écoles.");
    lesson.has("bodyText | On note\u{a0}: ville → commune → puissance.");
    lesson.has("caption | Figure 1 — frise de Valbrune");
    assert_eq!((lesson.count(is_table), lesson.count(is_image)), (1, 1));
}

#[test]
fn a_physics_and_chemistry_lesson() {
    let lesson = play("physique");
    lesson.everything_built();
    assert_eq!((lesson.count(is_table), lesson.count(is_image)), (1, 1));
}
