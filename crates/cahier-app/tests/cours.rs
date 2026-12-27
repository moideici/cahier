//! De bout en bout : prendre un cours au clavier, l'enregistrer, le rouvrir, l'exporter.

use std::path::PathBuf;

use cahier_app::scene::dialogs::DialogKind;
use cahier_app::{App, InputEvent, Modifiers};
use cahier_core::{BlockKind, Inline, format, template};
use serde_json::json;

struct Dir(PathBuf);
impl Dir {
    fn new() -> Dir {
        let dir = std::env::temp_dir().join(cahier_core::id::new('t'));
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Comme la fenêtre : un événement par caractère.
fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle(&InputEvent::Text { text: c.into() }).unwrap();
    }
}
fn key(app: &mut App, name: &str, mods: Modifiers) {
    app.handle(&InputEvent::Key {
        key: name.into(),
        mods,
        text: None,
    })
    .unwrap();
}
fn press(app: &mut App, name: &str) {
    key(app, name, Modifiers::default());
}
fn alt_equals(app: &mut App) {
    key(
        app,
        "=",
        Modifiers {
            alt: true,
            ..Default::default()
        },
    );
}
fn click(app: &mut App, on: &str) {
    app.handle(&InputEvent::Click { on: on.into() })
        .unwrap_or_else(|e| panic!("{e}"));
}
fn field(app: &mut App, label: &str, value: &str) {
    click(app, &format!("champ:{label}"));
    typed(app, value);
}
/// La boîte s'est fermée : la commande a été acceptée.
fn accept(app: &mut App) {
    click(app, "ok");
    assert!(
        !app.targets().iter().any(|h| h.name == "voile"),
        "la boîte est restée : {:?}",
        app.status()
    );
}

fn equations(app: &App) -> Vec<String> {
    let mut out = Vec::new();
    for b in app.editor.doc.leaves() {
        match &b.kind {
            BlockKind::Math { m, .. } => out.push(cahier_math::linear(m)),
            _ => {
                for i in b.content().into_iter().flatten() {
                    if let Inline::Math { m, .. } = i {
                        out.push(cahier_math::linear(m));
                    }
                }
            }
        }
    }
    out
}

#[test]
fn a_whole_lesson_saved_reopened_and_exported() {
    let dir = Dir::new();
    let png = dir.0.join("schema.png");
    let jpg = dir.0.join("photo.jpg");
    let picture = image::RgbImage::from_fn(120, 60, |x, _| image::Rgb([x as u8 * 2, 60, 140]));
    picture.save(&png).unwrap();
    picture.save(&jpg).unwrap();

    let mut app = App::blank(dir.0.join("etat"));
    click(&mut app, "style:heading1");
    typed(&mut app, "Les fonctions");
    press(&mut app, "Entrée");
    typed(
        &mut app,
        "Une fonction associe à chaque réel un seul réel. On note ",
    );
    alt_equals(&mut app);
    typed(&mut app, "f(x)=x^2 -1 ");
    alt_equals(&mut app);
    typed(&mut app, " cette règle.");
    press(&mut app, "Entrée");
    alt_equals(&mut app);
    typed(&mut app, "x=(-b\\pm \\sqrt(b^2-4ac))/2a ");
    press(&mut app, "Échap");
    press(&mut app, "Fin");
    press(&mut app, "Entrée");

    click(&mut app, "tab:Insertion");
    click(&mut app, "menu:Table");
    click(&mut app, "tableau:2x2");
    for cell in ["x", "f(x)", "2", "3"] {
        typed(&mut app, cell);
        if cell != "3" {
            press(&mut app, "Tab");
        }
    }
    assert!(app.editor.is_in_table());
    app.command("cursor.document_end", &json!({})).unwrap();

    for path in [&png, &jpg] {
        app.open_dialog(DialogKind::Image);
        field(&mut app, "Fichier", path.to_str().unwrap());
        accept(&mut app);
    }

    let equations_typed = equations(&app);
    assert_eq!(equations_typed.len(), 2, "{equations_typed:?}");
    assert!(equations_typed[0].contains('^'), "{equations_typed:?}");
    assert!(equations_typed[1].contains('√'), "{equations_typed:?}");

    let file = dir.0.join("cours.dpr");
    app.command("file.save_as", &json!({"path": file})).unwrap();
    assert!(!app.dirty());
    let again = format::open(&file).unwrap();
    assert_eq!(again.sections, app.editor.doc.sections);
    assert_eq!(again.media.len(), app.editor.doc.media.len());

    let pdf = dir.0.join("cours.pdf");
    app.command("file.export_pdf", &json!({"path": pdf}))
        .unwrap();
    let bytes = std::fs::read(&pdf).unwrap_or_else(|_| panic!("{:?}", app.status()));
    assert!(bytes.starts_with(b"%PDF"));
    // Un export ne touche ni au document ni à son nom.
    assert!(!app.dirty());
    assert_eq!(app.document_name(), "cours");
}

#[test]
fn keys_act_on_the_structures_of_an_equation() {
    let dir = Dir::new();
    let mut app = App::blank(dir.0.join("etat"));
    alt_equals(&mut app);
    app.command(
        "equation.structure",
        &json!({"kind": "m", "rows": 1, "cols": 2}),
    )
    .unwrap();
    typed(&mut app, "a");
    press(&mut app, "Tab");
    typed(&mut app, "b");
    // Entrée ajoute une ligne à la matrice au lieu de sortir de l'équation.
    press(&mut app, "Entrée");
    typed(&mut app, "c");
    assert!(app.editor.in_equation());
    let linear = equations(&app).concat();
    assert!(linear.contains('@'), "{linear}");
    // Origine : début de la case, sans quitter l'équation.
    press(&mut app, "Origine");
    typed(&mut app, "d");
    assert!(equations(&app).concat().contains('d'));
    assert!(!equations(&app).concat().contains('\t'));
}

#[test]
fn every_dialog_applies() {
    let dir = Dir::new();
    let mut app = App::new(
        cahier_core::Editor::new(template::blank()),
        dir.0.join("etat"),
    );
    typed(&mut app, "Un paragraphe d’essai.");
    let cases: [(DialogKind, &[(&str, &str)]); 13] = [
        (DialogKind::Font, &[("Taille", "14")]),
        (DialogKind::Paragraph, &[("Espace avant (pt)", "12")]),
        (DialogKind::PageSetup, &[("Marge haute (mm)", "30")]),
        (DialogKind::Link, &[("Adresse", "https://exemple.fr")]),
        (DialogKind::Comment, &[("Commentaire", "à revoir")]),
        (DialogKind::Table, &[]),
        (DialogKind::Header, &[("Texte", "Cours")]),
        (DialogKind::Footer, &[("Texte", "Page")]),
        (DialogKind::Footnote, &[("Texte de la note", "note")]),
        (DialogKind::Endnote, &[("Texte de la note", "fin")]),
        (DialogKind::Caption, &[]),
        (DialogKind::SectionTitle, &[("Titre", "Suite")]),
        (
            DialogKind::LessonHeader,
            &[("Matière — chapitre", "Essai — 1")],
        ),
    ];
    for (kind, fields) in cases {
        app.command("cursor.document_end", &json!({})).unwrap();
        // Sur un simple curseur, la police ne change que la frappe suivante.
        if kind == DialogKind::Font {
            app.command("edit.select_all", &json!({})).unwrap();
        }
        let before = app.editor.revision();
        app.open_dialog(kind.clone());
        for (label, value) in fields {
            field(&mut app, label, value);
        }
        accept(&mut app);
        assert!(app.editor.revision() > before, "{kind:?}");
    }
}
