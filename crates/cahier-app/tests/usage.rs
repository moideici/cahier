//! Prendre un cours, sans fenêtre : les mêmes événements que ceux de la fenêtre.

use std::path::PathBuf;

use cahier_app::scene::{Action, Tab};
use cahier_app::{App, InputEvent, Modifiers, WindowRequest};
use cahier_core::{Block, BlockKind, Editor, Inline, Registry, template};
use serde_json::{Value, json};

struct Dir(PathBuf);
impl Dir {
    fn new() -> Dir {
        let dir = std::env::temp_dir().join(cahier_core::id::new('t'));
        std::fs::create_dir_all(&dir).expect("dossier");
        Dir(dir)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn app(dir: &Dir) -> App {
    App::blank(dir.0.join("etat"))
}

fn send(app: &mut App, event: InputEvent) {
    app.handle(&event).expect("événement");
}
fn text(app: &mut App, t: &str) {
    send(app, InputEvent::Text { text: t.into() });
}
fn key(app: &mut App, name: &str, ctrl: bool, shift: bool, alt: bool) {
    send(
        app,
        InputEvent::Key {
            key: name.into(),
            mods: Modifiers { ctrl, shift, alt },
            text: None,
        },
    );
}
fn press(app: &mut App, name: &str) {
    key(app, name, false, false, false);
}
fn ctrl(app: &mut App, name: &str) {
    key(app, name, true, false, false);
}
fn click(app: &mut App, on: &str) {
    send(app, InputEvent::Click { on: on.into() });
}

fn plain(block: &Block) -> String {
    block
        .content()
        .map(|c| cahier_core::inline::plain(c))
        .unwrap_or_default()
}
fn lines(app: &App) -> Vec<String> {
    app.editor.doc.leaves().iter().map(|b| plain(b)).collect()
}
fn body(app: &App) -> Vec<String> {
    app.editor.doc.sections[0]
        .blocks
        .iter()
        .map(|b| plain(b))
        .collect()
}

#[test]
fn a_lesson_typed_with_keyboard_and_ribbon() {
    let dir = Dir::new();
    let mut app = app(&dir);
    click(&mut app, "style:heading1");
    text(&mut app, "Optique");
    press(&mut app, "Entrée");
    text(&mut app, "La lumière ");
    ctrl(&mut app, "G");
    text(&mut app, "se propage");
    ctrl(&mut app, "G");
    text(&mut app, " en ligne droite.");
    press(&mut app, "Entrée");
    click(&mut app, "tab:Insertion");
    click(&mut app, "encadré:definition");
    text(&mut app, "Un rayon lumineux.");

    let got = body(&app);
    assert_eq!(got[0], "Optique");
    assert_eq!(got[1], "La lumière se propage en ligne droite.");
    assert!(
        got.iter().any(|l| l.ends_with("Un rayon lumineux.")),
        "{got:?}"
    );
    let blocks = &app.editor.doc.sections[0].blocks;
    assert_eq!(blocks[0].style.as_deref(), Some("heading1"));
    let bold = blocks[1].content().is_some_and(|c| {
        c.iter().any(|x| matches!(x, Inline::Text { text, marks } if text == "se propage" && marks.b == Some(true)))
    });
    assert!(bold);
    ctrl(&mut app, "Z");
    assert!(app.editor.can_redo());
}

#[test]
fn alt_gr_is_typing_and_control_is_a_shortcut() {
    let dir = Dir::new();
    let mut app = app(&dir);
    send(
        &mut app,
        InputEvent::Key {
            key: "E".into(),
            mods: Modifiers {
                ctrl: true,
                alt: true,
                shift: false,
            },
            text: Some("€".into()),
        },
    );
    assert_eq!(body(&app), ["€"]);
}

#[test]
fn clipboard_keeps_formatting_and_stays_private() {
    let dir = Dir::new();
    let mut app = app(&dir);
    ctrl(&mut app, "I");
    text(&mut app, "mot");
    ctrl(&mut app, "A");
    ctrl(&mut app, "C");
    assert_eq!(app.host.clipboard_text().as_deref(), Some("mot"));
    press(&mut app, "Fin");
    press(&mut app, "Droite");
    press(&mut app, "Droite");
    press(&mut app, "Droite");
    ctrl(&mut app, "V");
    assert_eq!(body(&app).concat(), "motmot");
    let all_italic = app.editor.doc.sections[0].blocks[0]
        .content()
        .is_some_and(|c| {
            c.iter()
                .all(|x| matches!(x, Inline::Text { marks, .. } if marks.i == Some(true)))
        });
    assert!(all_italic);
}

#[test]
fn save_reopen_recent_and_unsaved_question() {
    let dir = Dir::new();
    let file = dir.0.join("cours.dpr");
    let mut app = app(&dir);
    text(&mut app, "Premier cours");
    assert!(app.dirty());
    app.command("file.save_as", &json!({"path": file}))
        .expect("enregistrer");
    assert!(!app.dirty() && file.exists());
    assert_eq!(app.document_name(), "cours");
    text(&mut app, " suite");
    // Changer de document demande d'abord.
    app.command("file.new", &Value::Null).expect("nouveau");
    assert_eq!(body(&app).concat(), "Premier cours suite");
    click(&mut app, "ignorer");
    assert_eq!(body(&app).concat(), "");
    click(&mut app, "tab:Fichier");
    click(&mut app, "récent:cours");
    assert_eq!(body(&app).concat(), "Premier cours");
    ctrl(&mut app, "W");
    assert_eq!(app.requests, [WindowRequest::Close]);
}

#[test]
fn closing_with_changes_waits_for_an_answer() {
    let dir = Dir::new();
    let mut app = app(&dir);
    text(&mut app, "x");
    click(&mut app, "fenêtre:Fermer");
    assert!(app.requests.is_empty());
    click(&mut app, "annuler");
    assert!(app.requests.is_empty());
}

#[test]
fn recovery_after_a_crash() {
    let dir = Dir::new();
    {
        let mut app = app(&dir);
        text(&mut app, "Pas encore enregistré");
        app.autosave();
        assert!(!app.needs_autosave());
    }
    let mut again = app(&dir);
    click(&mut again, "récupération:ouvrir");
    assert_eq!(body(&again).concat(), "Pas encore enregistré");
    assert!(again.dirty());
}

#[test]
fn find_and_replace() {
    let dir = Dir::new();
    let mut app = app(&dir);
    text(&mut app, "un chat et un chien");
    ctrl(&mut app, "H");
    text(&mut app, "un");
    press(&mut app, "Tab");
    text(&mut app, "le");
    click(&mut app, "remplacer-tout");
    assert_eq!(body(&app).concat(), "le chat et le chien");
}

#[test]
fn dialogs_report_errors_and_apply() {
    let dir = Dir::new();
    let mut app = app(&dir);
    click(&mut app, "tab:Insertion");
    click(&mut app, "menu:Table");
    click(&mut app, "item:Insérer un tableau…");
    text(&mut app, "900");
    press(&mut app, "Entrée");
    // Refusé : la boîte reste, et le document n'a pas changé.
    assert!(!app.dirty());
    click(&mut app, "champ:Nombre de colonnes");
    text(&mut app, "2");
    press(&mut app, "Entrée");
    assert!(app.editor.is_in_table());
    click(&mut app, "tab:Disposition du tableau");
    click(&mut app, "table.row_below");
    let rows = app.editor.doc.sections[0]
        .blocks
        .iter()
        .find_map(|b| match &b.kind {
            BlockKind::Table { rows, .. } => Some(rows.len()),
            _ => None,
        });
    assert_eq!(rows, Some(3));
}

#[test]
fn equation_tab_and_structures() {
    let dir = Dir::new();
    let mut app = app(&dir);
    key(&mut app, "=", false, false, true);
    assert!(app.editor.in_equation());
    click(&mut app, "menu:Structure(0)");
    click(&mut app, "item:Fraction empilée");
    text(&mut app, "1");
    press(&mut app, "Droite");
    text(&mut app, "2");
    click(&mut app, "symbole:π");
    press(&mut app, "Échap");
    assert!(!app.editor.in_equation());
}

/// Chaque bouton, de chaque onglet et de chaque menu, vise une commande du registre avec des
/// paramètres qu'elle connaît.
#[test]
fn every_button_is_a_registry_command() {
    let dir = Dir::new();
    let mut app = App::new(Editor::new(template::sample()), dir.0.join("etat"));
    app.width = 2400.0;
    let mut checked = 0;
    let mut tabs: Vec<Tab> = Tab::FIXED.to_vec();
    tabs.extend([Tab::Equation, Tab::TableDesign, Tab::TableLayout]);
    for tab in tabs {
        if tab == Tab::File {
            click(&mut app, "tab:Fichier");
        } else {
            app.command("view.tab", &json!({"tab": tab.name()}))
                .expect("onglet");
        }
        let hits = app.targets();
        let menus: Vec<String> = hits
            .iter()
            .filter(|h| matches!(h.action, Action::Menu(_)))
            .map(|h| h.name.clone())
            .collect();
        let mut all = hits;
        for menu in menus {
            click(&mut app, &menu);
            all.extend(app.targets());
            press(&mut app, "Échap");
        }
        for hit in all {
            let Action::Cmd(id, params) = hit.action else {
                continue;
            };
            let command = Registry.get(id).unwrap_or_else(|| panic!("{id} inconnue"));
            for name in params.as_object().into_iter().flatten().map(|p| p.0) {
                assert!(
                    command.params.iter().any(|p| p.name == name),
                    "{id} : paramètre {name}"
                );
            }
            checked += 1;
        }
    }
    assert!(checked > 200, "{checked}");
}

/// Toutes les tailles et tous les onglets se dessinent.
#[test]
fn renders_at_any_size() {
    let dir = Dir::new();
    let mut app = App::new(Editor::new(template::sample()), dir.0.join("etat"));
    for (w, h, scale) in [(760.0, 520.0, 1.0), (1440.0, 900.0, 1.5), (90.0, 60.0, 1.0)] {
        send(
            &mut app,
            InputEvent::Resize {
                width: w,
                height: h,
                scale,
            },
        );
        for tab in Tab::FIXED.into_iter().skip(1) {
            app.command("view.tab", &json!({"tab": tab.name()}))
                .expect("onglet");
        }
        let pix = app.render();
        assert_eq!(f32::from(pix.width()), (w * scale).round());
    }
}

#[test]
fn zoom_and_wheel() {
    let dir = Dir::new();
    let mut app = App::new(Editor::new(template::sample()), dir.0.join("etat"));
    ctrl(&mut app, "=");
    let ctrl_wheel = Modifiers {
        ctrl: true,
        ..Default::default()
    };
    send(
        &mut app,
        InputEvent::Wheel {
            dy: 60.0,
            mods: ctrl_wheel,
        },
    );
    send(
        &mut app,
        InputEvent::Wheel {
            dy: -500.0,
            mods: Default::default(),
        },
    );
    ctrl(&mut app, "0");
    app.render();
}

/// Le clic dans la page dépend de la géométrie de `cahier-layout`.
#[test]
fn a_click_in_the_page_moves_the_caret() {
    let dir = Dir::new();
    let mut app = app(&dir);
    text(&mut app, "Un");
    press(&mut app, "Entrée");
    text(&mut app, "deux");
    // La page est centrée ; les marges du gabarit valent 61,2 pt.
    let page_w = 595.3 * 96.0 / 72.0;
    let x = (app.width - page_w) / 2.0 + 62.0 * 96.0 / 72.0;
    let top = 40.0 + 34.0 + 112.0 + 20.0;
    let first_line = top + 70.0 * 96.0 / 72.0;
    send(
        &mut app,
        InputEvent::MouseDown {
            x,
            y: first_line,
            mods: Default::default(),
            clicks: 1,
        },
    );
    send(&mut app, InputEvent::MouseUp { x, y: first_line });
    text(&mut app, "D’");
    assert_eq!(
        lines(&app).iter().filter(|l| *l == "D’Un").count(),
        1,
        "{:?}",
        lines(&app)
    );
}

/// Mesure, à lancer à la main : `cargo test --release -p cahier-app -- --ignored --nocapture`.
#[test]
#[ignore]
fn timing_of_a_keystroke_in_a_long_course() {
    let dir = Dir::new();
    let mut app = app(&dir);
    for i in 0..400 {
        text(
            &mut app,
            &format!("Paragraphe {i} d’un cours assez long pour remplir des pages entières."),
        );
        press(&mut app, "Entrée");
    }
    app.render();
    let start = std::time::Instant::now();
    for _ in 0..50 {
        text(&mut app, "a");
        app.render();
    }
    let per_key = start.elapsed() / 50;
    let start = std::time::Instant::now();
    for i in 0..100 {
        send(
            &mut app,
            InputEvent::MouseMove {
                x: 100.0 + i as f32,
                y: 100.0,
                mods: Default::default(),
            },
        );
        app.targets();
    }
    println!(
        "frappe + image : {per_key:?} ; survol : {:?}",
        start.elapsed() / 100
    );
}

fn open_header(app: &mut App) {
    click(app, "tab:Insertion");
    click(app, "menu:Header");
    click(app, "item:Modifier l’en-tête");
}

#[test]
fn on_sort_de_l_en_tete() {
    let dir = Dir::new();
    let mut app = app(&dir);
    open_header(&mut app);
    assert!(app.editor.in_margin());
    press(&mut app, "Échap");
    assert!(!app.editor.in_margin(), "Échap ramène au texte");

    open_header(&mut app);
    text(&mut app, "Ma classe");
    send(
        &mut app,
        InputEvent::MouseDown {
            x: 720.0,
            y: 500.0,
            mods: Modifiers::default(),
            clicks: 1,
        },
    );
    assert!(
        !app.editor.in_margin(),
        "un clic dans le texte ramène au texte"
    );
    text(&mut app, "Bonjour");
    assert_eq!(body(&app)[0], "Bonjour");
}
