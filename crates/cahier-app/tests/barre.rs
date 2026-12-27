//! La barre d'état et l'animation d'ouverture, sans fenêtre. Textes inventés.

use std::path::{Path, PathBuf};

use cahier_app::scene::status::StatusItem;
use cahier_app::{App, InputEvent, Modifiers, SPLASH_MS};
use serde_json::{Value, json};

fn dir() -> PathBuf {
    std::env::temp_dir().join(cahier_core::id::new('t'))
}

fn send(app: &mut App, event: InputEvent) {
    app.handle(&event).unwrap();
}

fn command(app: &mut App, id: &str, params: Value) {
    send(
        app,
        InputEvent::Command {
            id: id.into(),
            params,
        },
    );
}

fn typed(app: &mut App, text: &str) {
    send(app, InputEvent::Type { text: text.into() });
}

fn key(app: &mut App, key: &str) {
    send(
        app,
        InputEvent::Key {
            key: key.into(),
            mods: Modifiers::default(),
            text: None,
        },
    );
}

fn click(app: &mut App, on: &str) {
    send(app, InputEvent::Click { on: on.into() });
}

fn names(app: &mut App) -> Vec<String> {
    app.targets().into_iter().map(|h| h.name).collect()
}

fn text(app: &App) -> Vec<String> {
    app.editor
        .doc
        .leaves()
        .iter()
        .filter_map(|b| b.content())
        .map(|c| cahier_core::inline::plain(c))
        .collect()
}

fn two_pages(state: &Path) -> App {
    let mut app = App::blank(state.to_path_buf());
    typed(&mut app, "Premiere page");
    command(&mut app, "insert.page_break", json!({}));
    typed(&mut app, "Seconde page");
    app
}

#[test]
fn right_click_chooses_what_the_bar_shows_and_it_is_kept() {
    let state = dir();
    let mut app = App::blank(state.clone());
    let shown = names(&mut app);
    for name in ["état:page", "état:mots", "état:orthographe", "état:zoom"] {
        assert!(shown.iter().any(|n| n == name), "{name}");
    }
    assert!(!shown.iter().any(|n| n == "état:section"));
    let y = app.height - 10.0;
    send(&mut app, InputEvent::ContextMenu { x: 300.0, y });
    click(&mut app, "item:Section");
    // Le menu reste ouvert, comme dans Word.
    click(&mut app, "item:Nombre de mots");
    key(&mut app, "Échap");
    let mut again = App::blank(state);
    let shown = names(&mut again);
    assert!(shown.iter().any(|n| n == "état:section"));
    assert!(!shown.iter().any(|n| n == "état:mots"));
    assert!(!again.status.shows(StatusItem::Words));
}

#[test]
fn page_opens_go_to_and_goes_there() {
    let mut app = two_pages(&dir());
    command(&mut app, "cursor.document_start", json!({}));
    let first = app.editor.selection().focus.block.clone();
    click(&mut app, "état:page");
    typed(&mut app, "2");
    key(&mut app, "Entrée");
    assert_ne!(app.editor.selection().focus.block, first);
    key(&mut app, "F5");
    typed(&mut app, "1");
    key(&mut app, "Entrée");
    assert_eq!(app.editor.selection().focus.block, first);
}

#[test]
fn words_open_statistics_and_percentage_opens_zoom() {
    let mut app = two_pages(&dir());
    click(&mut app, "état:mots");
    assert!(names(&mut app).iter().any(|n| n == "annuler"));
    click(&mut app, "annuler");
    click(&mut app, "état:zoom");
    click(&mut app, "item:75 %");
    command(&mut app, "view.zoom", json!({"fit": "width"}));
    command(&mut app, "view.zoom", json!({"fit": "page"}));
    click(&mut app, "état:zoom");
    click(&mut app, "item:Personnalisé…");
    typed(&mut app, "130");
    key(&mut app, "Entrée");
    click(&mut app, "état:zoom");
    assert!(names(&mut app).iter().any(|n| n == "item:Page entière"));
}

#[test]
fn overtype_replaces_and_stops_at_the_end_of_the_paragraph() {
    let mut app = App::blank(dir());
    typed(&mut app, "Abcd");
    key(&mut app, "Entrée");
    typed(&mut app, "suite");
    command(&mut app, "cursor.document_start", json!({}));
    // Masqué, la touche Inser ne fait rien.
    key(&mut app, "Insert");
    typed(&mut app, "x");
    assert_eq!(text(&app)[0], "xAbcd");
    command(
        &mut app,
        "view.status_bar",
        json!({"item": "overtype", "show": true}),
    );
    key(&mut app, "Insert");
    typed(&mut app, "12");
    assert_eq!(text(&app)[0], "x12cd");
    typed(&mut app, "345");
    assert_eq!(text(&app), ["x12345", "suite"]);
    click(&mut app, "état:refrappe");
    command(&mut app, "cursor.document_start", json!({}));
    typed(&mut app, "y");
    assert_eq!(text(&app)[0], "yx12345");
}

#[test]
fn focus_hides_the_ribbon_until_escape() {
    let mut app = App::blank(dir());
    let home = "Accueil";
    assert!(names(&mut app).iter().any(|n| n.contains(home)));
    click(&mut app, "état:concentration");
    assert!(!names(&mut app).iter().any(|n| n.contains(home)));
    key(&mut app, "Échap");
    assert!(names(&mut app).iter().any(|n| n.contains(home)));
}

#[test]
fn a_click_or_a_key_cuts_the_opening_animation() {
    let mut app = App::blank(dir());
    app.set_splash(0.0);
    app.width = 900.0;
    app.height = 600.0;
    let first = app.render();
    app.set_splash(SPLASH_MS - 1.0);
    let last = app.render();
    assert_ne!(first.data_as_u8_slice(), last.data_as_u8_slice());
    app.set_splash(SPLASH_MS);
    assert!(!app.splash_active());

    app.set_splash(100.0);
    typed(&mut app, "a");
    assert!(!app.splash_active());
    assert_eq!(text(&app)[0], "a");

    app.set_splash(100.0);
    let zoom = app.targets().into_iter().find(|h| h.name == "view.zoom_in");
    let r = zoom.unwrap().r;
    let before = app.render();
    send(
        &mut app,
        InputEvent::MouseDown {
            x: r.x + 2.0,
            y: r.y + 2.0,
            mods: Modifiers::default(),
            clicks: 1,
        },
    );
    assert!(!app.splash_active());
    assert_ne!(before.data_as_u8_slice(), app.render().data_as_u8_slice());
    assert!(names(&mut app).iter().any(|n| n == "état:zoom"));
}
