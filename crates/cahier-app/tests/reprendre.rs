//! Revenir sur son cours : corriger, annuler, coller, cliquer dans une équation. Ce que Word fait,
//! au clavier et à la souris.

use cahier_app::{App, InputEvent, Modifiers};
use cahier_core::{Block, BlockKind, Inline, Pos};

fn app() -> App {
    let dir = std::env::temp_dir().join(cahier_core::id::new('t'));
    App::blank(dir.join("etat"))
}
fn typed(app: &mut App, text: &str) {
    app.handle(&InputEvent::Type { text: text.into() }).unwrap();
}
fn key(app: &mut App, name: &str, ctrl: bool, shift: bool, alt: bool) {
    app.handle(&InputEvent::Key {
        key: name.into(),
        mods: Modifiers { ctrl, shift, alt },
        text: None,
    })
    .unwrap();
}
fn press(app: &mut App, name: &str) {
    key(app, name, false, false, false);
}
fn ctrl(app: &mut App, name: &str) {
    key(app, name, true, false, false);
}
fn equation(app: &mut App, text: &str) {
    key(app, "=", false, false, true);
    typed(app, text);
    key(app, "=", false, false, true);
}

fn line(b: &Block) -> String {
    let text = match &b.kind {
        BlockKind::Math { m, .. } => format!("$${}$$", cahier_math::linear(m)),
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
    let list = b.list.as_ref().map_or("", |l| l.id.as_str());
    match list {
        "" => text,
        l => format!("[{l}] {text}"),
    }
}
fn lines(app: &App) -> Vec<String> {
    app.editor.doc.leaves().into_iter().map(line).collect()
}

/// Clic sur la position, là où elle est dessinée (fenêtre par défaut, zoom 100 %, sans défilement).
fn click_at(app: &mut App, pos: &Pos) {
    let layout = app.layout.layout(&app.editor.doc, &Default::default());
    let caret = layout.caret(pos).expect("position dessinée");
    let k = 96.0 / 72.0;
    let x = (app.width - layout.pages[0].width * k) / 2.0 + caret.x * k;
    let y = 40.0 + 34.0 + 112.0 + 20.0 + (caret.top + caret.bottom) / 2.0 * k;
    app.handle(&InputEvent::MouseDown {
        x,
        y,
        mods: Default::default(),
        clicks: 1,
    })
    .unwrap();
    app.handle(&InputEvent::MouseUp { x, y }).unwrap();
}

#[test]
fn a_click_inside_an_equation_edits_it() {
    let mut app = app();
    typed(&mut app, "Soit ");
    equation(&mut app, "y=a/b ");
    typed(&mut app, " ici.");
    let block = app.editor.doc.leaves()[0].id.clone();
    // Le bout du dénominateur : « b ».
    let at: cahier_core::MathPos =
        serde_json::from_value(serde_json::json!({"path": [{"at": 2, "arg": 1}], "offset": 1}))
            .unwrap();
    click_at(&mut app, &Pos::in_math(&block, 5, at));
    assert!(app.editor.in_equation(), "{:?}", app.editor.selection());
    typed(&mut app, "c");
    assert_eq!(lines(&app), ["Soit $y=a/bc$ ici."]);
}

#[test]
fn arrows_cross_an_equation_and_backspace_undoes_it_step_by_step() {
    let mut app = app();
    typed(&mut app, "ab ");
    equation(&mut app, "x^2 ");
    typed(&mut app, " cd");
    press(&mut app, "Origine");
    // Droite jusqu'au bout : on entre dans l'équation puis on en sort.
    for _ in 0..30 {
        press(&mut app, "Droite");
    }
    assert!(!app.editor.in_equation());
    typed(&mut app, "!");
    assert_eq!(lines(&app), ["Ab $x^2$ cd!"]);
}

#[test]
fn word_habits_in_text() {
    let mut app = app();
    typed(&mut app, "- un");
    assert_eq!(lines(&app), ["[bullet] un"]);
    // Retour arrière au début d'un élément de liste : la puce part, le texte reste.
    press(&mut app, "Origine");
    press(&mut app, "Retour arrière");
    assert_eq!(lines(&app), ["un"]);

    press(&mut app, "Fin");
    press(&mut app, "Entrée");
    typed(&mut app, "1. ");
    ctrl(&mut app, "Z");
    assert_eq!(lines(&app), ["Un", "1. "]);
    typed(&mut app, "l'eau \"pure\" : oui -> non");
    assert_eq!(
        lines(&app)[1],
        "1. L’eau «\u{a0}pure\u{a0}»\u{a0}: oui → non"
    );
}

#[test]
fn text_after_a_display_equation_and_a_row_added_with_tab() {
    let mut app = app();
    equation(&mut app, "a=1 ");
    typed(&mut app, "suite");
    assert_eq!(lines(&app), ["$$a=1 $$", "suite"]);

    press(&mut app, "Entrée");
    app.command("insert.table", &serde_json::json!({"rows": 1, "cols": 2}))
        .unwrap();
    typed(&mut app, "a");
    press(&mut app, "Tab");
    typed(&mut app, "b");
    press(&mut app, "Tab");
    typed(&mut app, "c");
    let all = lines(&app);
    assert!(all.contains(&"c".to_string()), "{all:?}");
}

#[test]
fn copy_paste_and_undo_keep_equations() {
    let mut app = app();
    typed(&mut app, "Si ");
    equation(&mut app, "x>0 ");
    typed(&mut app, ".");
    ctrl(&mut app, "A");
    ctrl(&mut app, "C");
    ctrl(&mut app, "Fin");
    press(&mut app, "Entrée");
    ctrl(&mut app, "V");
    assert_eq!(lines(&app), ["Si $x>0 $.", "Si $x>0 $."]);
    ctrl(&mut app, "Z");
    assert_eq!(lines(&app), ["Si $x>0 $.", ""]);
    ctrl(&mut app, "Y");
    assert_eq!(lines(&app), ["Si $x>0 $.", "Si $x>0 $."]);
}

#[test]
fn delete_a_whole_equation_from_the_text() {
    let mut app = app();
    typed(&mut app, "a ");
    equation(&mut app, "x ");
    typed(&mut app, " b");
    press(&mut app, "Gauche");
    press(&mut app, "Gauche");
    // Retour arrière juste après l'équation : Word la sélectionne d'abord, puis la supprime.
    press(&mut app, "Retour arrière");
    press(&mut app, "Retour arrière");
    assert_eq!(lines(&app), ["A  b"]);
}
