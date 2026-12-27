//! Un emoji composé se comporte comme un seul caractère, dans le texte et dans une équation.

use cahier_app::{App, InputEvent, Modifiers};

fn key(app: &mut App, key: &str) {
    app.handle(&InputEvent::Key {
        key: key.into(),
        mods: Modifiers::default(),
        text: None,
    })
    .unwrap();
}

fn text(app: &mut App, text: &str) {
    app.handle(&InputEvent::Text { text: text.into() }).unwrap();
}

fn state(app: &App) -> (String, usize) {
    let focus = &app.editor.selection().focus;
    let block = app.editor.doc.block(&focus.block).unwrap().to_json();
    let offset = focus.math.as_ref().map_or(focus.offset, |m| m.offset);
    (block.to_string(), offset)
}

#[test]
fn caret_and_erasing_step_over_a_whole_emoji() {
    let dir = std::env::temp_dir().join(format!("cahier-emojis-{}", std::process::id()));
    for equation in [false, true] {
        let mut app = App::blank(dir.clone());
        if equation {
            app.command("equation.toggle", &serde_json::Value::Null)
                .unwrap();
        }
        text(&mut app, "a👨‍👩‍👧👍🏽❤️b");
        assert_eq!(state(&app).1, 11, "équation : {equation}");
        for expected in [10, 8, 6, 1, 0] {
            key(&mut app, "Gauche");
            assert_eq!(state(&app).1, expected, "équation : {equation}");
        }
        for expected in [1, 6, 8] {
            key(&mut app, "Droite");
            assert_eq!(state(&app).1, expected, "équation : {equation}");
        }
        key(&mut app, "Retour arrière");
        assert_eq!(state(&app).1, 6);
        assert!(!state(&app).0.contains('👍') && !state(&app).0.contains('🏽'));
        key(&mut app, "Suppr");
        assert!(!state(&app).0.contains('❤') && !state(&app).0.contains('\u{FE0F}'));
        assert!(state(&app).0.contains("👨‍👩‍👧b"));
        // La mise en page ne propose aucune position à l'intérieur d'un emoji.
        app.render();
    }
    let _ = std::fs::remove_dir_all(dir);
}
