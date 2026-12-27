//! Chaque bouton actif du ruban, de ses menus et de la page Fichier a un effet : on le clique
//! dans plusieurs situations, et il doit en changer au moins une.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use cahier_app::host::Host;
use cahier_app::proofing::speller::{Issue, Speller};
use cahier_app::scene::{Action, Tab, Ui};
use cahier_app::{App, InputEvent};
use cahier_core::Pos;
use serde_json::{Value, json};

/// Un système factice : presse-papiers en mémoire, et des choix de fichiers déjà faits.
struct Fake {
    clipboard: Rc<RefCell<String>>,
    dir: PathBuf,
}

impl Host for Fake {
    fn clipboard_text(&mut self) -> Option<String> {
        let c = self.clipboard.borrow();
        (!c.is_empty()).then(|| c.clone())
    }
    fn set_clipboard(&mut self, text: &str) {
        *self.clipboard.borrow_mut() = text.into();
    }
    fn clipboard_image(&mut self) -> Option<Vec<u8>> {
        Some(png(20, 20))
    }
    fn pick_open(&mut self, images: bool) -> Option<PathBuf> {
        Some(
            self.dir
                .join(if images { "autre.png" } else { "autre.dpr" }),
        )
    }
    fn pick_save(&mut self, name: &str) -> Option<PathBuf> {
        Some(self.dir.join(format!("choisi-{name}")))
    }
}

/// Un correcteur factice, qui trouve toujours quelque chose : F7 doit avoir où aller.
struct OneFault;

impl Speller for OneFault {
    fn languages(&mut self) -> Vec<String> {
        vec!["fr-FR".into(), "en-US".into(), "it-IT".into()]
    }
    fn check(&mut self, _lang: &str, text: &str) -> Vec<Issue> {
        let len = text.chars().take_while(|c| c.is_alphabetic()).count();
        let issue = Issue {
            start: 0,
            len,
            repeated: false,
            ..Issue::default()
        };
        (len > 0).then_some(issue).into_iter().collect()
    }
    fn suggest(&mut self, _lang: &str, _word: &str) -> Vec<String> {
        Vec::new()
    }
}

const STATES: [&str; 9] = [
    "image",
    "texte",
    "sélection",
    "mise en forme",
    "équation",
    "sélection de maths",
    "linéaire",
    "tableau",
    "historique",
];

struct World {
    app: App,
    clipboard: Rc<RefCell<String>>,
    dir: PathBuf,
}

fn run(app: &mut App, id: &str, params: Value) {
    app.command(id, &params)
        .unwrap_or_else(|e| panic!("{id} : {e}"));
}
fn text(app: &mut App, t: &str) {
    app.handle(&InputEvent::Text { text: t.into() }).unwrap();
}
fn enter(app: &mut App) {
    run(app, "text.split_paragraph", Value::Null);
}
fn select(app: &mut App, block: usize, from: usize, to: usize) {
    let id = app.editor.doc.leaves()[block].id.clone();
    run(
        app,
        "cursor.set",
        json!({"anchor": Pos::new(&id, from), "focus": Pos::new(&id, to)}),
    );
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, 160])
    }))
    .write_to(&mut out, image::ImageFormat::Png)
    .unwrap();
    out.into_inner()
}

fn world(state: &str, root: &std::path::Path) -> World {
    let dir = root.join(cahier_core::id::new('w'));
    std::fs::create_dir_all(&dir).unwrap();
    let mut other = cahier_core::template::blank();
    other.manifest.title = "Autre".into();
    cahier_core::format::save(&other, &dir.join("autre.dpr")).unwrap();
    std::fs::write(dir.join("autre.png"), png(30, 60)).unwrap();
    let clipboard = Rc::new(RefCell::new("collé".to_string()));
    let mut app = App::blank(dir.join("etat"));
    app.width = 2400.0;
    app.host = Box::new(Fake {
        clipboard: clipboard.clone(),
        dir: dir.clone(),
    });
    app.start_spelling(Box::new(|| Some(Box::new(OneFault))));
    let a = &mut app;
    text(a, "un Premier paragraphe avec quelques mots.");
    enter(a);
    text(a, "zèbre ; la deuxième ligne.");
    enter(a);
    text(a, "abricot, la troisième.");
    match state {
        "texte" => select(a, 1, 3, 3),
        "sélection" => select(a, 0, 3, 10),
        "mise en forme" => {
            select(a, 0, 0, 20);
            for id in [
                "format.bold",
                "format.italic",
                "format.strikethrough",
                "format.superscript",
                "format.caps",
                "para.align_center",
                "para.indent",
                "para.indent",
            ] {
                run(a, id, Value::Null);
            }
            run(a, "format.underline", json!({"style": "wave"}));
            run(a, "format.color", json!({"color": "#C00000"}));
            run(a, "format.highlight", json!({"color": "#FFFF00"}));
            run(a, "format.font", json!({"name": "IBM Plex Mono"}));
            run(a, "format.size", json!({"size": 20}));
            run(a, "format.letter_spacing", json!({"points": 2}));
            run(a, "format.language", json!({"lang": "it-IT"}));
            run(a, "para.shading", json!({"color": "@lavender"}));
            run(
                a,
                "para.borders",
                json!({"borders": {"top": {"style": "single", "width": 1.5, "color": "@accent2"}}}),
            );
            run(a, "insert.comment", json!({"text": "à revoir"}));
            run(a, "page.margins", json!({"preset": "wide"}));
            run(a, "page.orientation", json!({"orientation": "landscape"}));
            run(a, "page.size", json!({"size": "A5"}));
            run(a, "page.columns", json!({"count": 2}));
            run(a, "design.page_color", json!({"color": "@lavender"}));
            select(a, 0, 0, 20);
            run(a, "view.zoom", json!({"percent": 150}));
        }
        "équation" | "sélection de maths" | "linéaire" => {
            enter(a);
            run(a, "equation.toggle", Value::Null);
            if state == "linéaire" {
                text(a, "a/b");
            } else {
                run(a, "equation.structure", json!({"kind": "f"}));
                text(a, "xy");
                run(a, "cursor.right", Value::Null);
                text(a, "2");
                run(a, "cursor.right", Value::Null);
                run(a, "cursor.right", Value::Null);
                run(
                    a,
                    "equation.structure",
                    json!({"kind": "m", "rows": 2, "cols": 2}),
                );
                text(a, "ab");
            }
            if state == "sélection de maths" {
                run(a, "view.zoom", json!({"percent": 125}));
                run(a, "cursor.left", json!({"extend": true}));
                run(a, "cursor.left", json!({"extend": true}));
            }
        }
        "tableau" => {
            enter(a);
            run(a, "view.zoom", json!({"percent": 125}));
            run(a, "insert.table", json!({"rows": 3, "cols": 3}));
            text(a, "case");
            run(a, "table.cell_fill", json!({"color": "#123456"}));
            run(
                a,
                "table.cell_borders",
                json!({"borders": {"top": {"style": "single", "width": 2.0, "color": "@accent2"}}}),
            );
        }
        "historique" => {
            run(a, "format.copy", Value::Null);
            text(a, " encore");
            run(a, "edit.undo", Value::Null);
        }
        "image" => {
            enter(a);
            let data = cahier_core::base64::encode(&png(1600, 800));
            run(
                a,
                "insert.image",
                json!({"data": data, "ext": "png", "width": 200, "height": 100}),
            );
            let image = a
                .editor
                .doc
                .leaves()
                .iter()
                .find(|b| matches!(b.kind, cahier_core::BlockKind::Image(_)))
                .map(|b| b.id.clone())
                .unwrap();
            run(
                a,
                "image.set",
                json!({"block": image, "props": {"rot": 10, "crop": [0.1, 0, 0, 0]}}),
            );
        }
        _ => unreachable!(),
    }
    World {
        app,
        clipboard,
        dir,
    }
}

fn open_tab(app: &mut App, tab: Tab) -> bool {
    // La page Fichier cache le ruban : on repart toujours d’Accueil.
    run(app, "view.tab", json!({"tab": Tab::Home.name()}));
    tab == Tab::Home
        || app
            .handle(&InputEvent::Click {
                on: format!("tab:{}", tab.name()),
            })
            .is_ok()
}

/// Ce qu'on peut observer du dehors, image comprise.
fn observe(w: &mut World) -> (u64, String, String, usize, Vec<String>) {
    let mut files: Vec<String> = std::fs::read_dir(&w.dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    (
        w.app.editor.revision(),
        format!("{:?}", w.app.editor.selection()),
        w.clipboard.borrow().clone(),
        w.app.requests.len(),
        files,
    )
}

fn picture(app: &mut App) -> Vec<u8> {
    // La souris hors de la fenêtre : un survol n'est pas un effet.
    app.handle(&InputEvent::MouseMove {
        x: -10.0,
        y: -10.0,
        mods: Default::default(),
    })
    .unwrap();
    app.render().data_as_u8_slice().to_vec()
}

#[derive(Clone)]
struct Button {
    tab: Tab,
    menu: Option<String>,
    name: String,
}

fn wanted(action: &Action) -> bool {
    !matches!(
        action,
        Action::None | Action::Ui(Ui::Nothing | Ui::CloseMenu | Ui::ScrollThumb | Ui::ZoomSlider)
    )
}

/// Tous les boutons actifs visibles dans une situation.
fn buttons(state: &str, root: &std::path::Path) -> Vec<Button> {
    let mut w = world(state, root);
    let mut out = Vec::new();
    let mut tabs = Tab::FIXED.to_vec();
    tabs.extend([
        Tab::Equation,
        Tab::TableDesign,
        Tab::TableLayout,
        Tab::Picture,
    ]);
    for tab in tabs {
        if !open_tab(&mut w.app, tab) {
            continue;
        }
        let hits = w.app.targets();
        for h in hits.iter().filter(|h| h.enabled && wanted(&h.action)) {
            // L'onglet courant ne change rien, par nature.
            if h.action == Action::Ui(Ui::Tab(tab)) {
                continue;
            }
            out.push(Button {
                tab,
                menu: None,
                name: h.name.clone(),
            });
            if !matches!(h.action, Action::Menu(_)) {
                continue;
            }
            w.app
                .handle(&InputEvent::Click { on: h.name.clone() })
                .unwrap();
            let inside = w.app.targets();
            // Les centaines de polices du PC et de symboles se valent : un échantillon.
            let mut taken = 0;
            for item in inside.iter().filter(|i| i.enabled && wanted(&i.action)) {
                if hits.iter().any(|o| o.name == item.name) {
                    continue;
                }
                taken += 1;
                if taken > 60 {
                    break;
                }
                out.push(Button {
                    tab,
                    menu: Some(h.name.clone()),
                    name: item.name.clone(),
                });
            }
            w.app
                .handle(&InputEvent::Key {
                    key: "Échap".into(),
                    mods: Default::default(),
                    text: None,
                })
                .unwrap();
        }
    }
    out
}

/// `Ok(true)` : effet. `Ok(false)` : rien, ou pas à l'écran dans cette situation.
fn attempt(button: &Button, state: &str, root: &std::path::Path) -> Result<bool, String> {
    let mut w = world(state, root);
    if !open_tab(&mut w.app, button.tab) {
        return Ok(false);
    }
    // L’image de référence est prise menu fermé : sa seule fermeture n’est pas un effet.
    let before_picture = picture(&mut w.app);
    if let Some(menu) = &button.menu
        && w.app
            .handle(&InputEvent::Click { on: menu.clone() })
            .is_err()
    {
        return Ok(false);
    }
    w.app.finish_checking();
    let before = observe(&mut w);
    let status = w.app.status().map(str::to_string);
    if w.app
        .handle(&InputEvent::Click {
            on: button.name.clone(),
        })
        .is_err()
    {
        return Ok(false);
    }
    w.app.finish_checking();
    if before != observe(&mut w) {
        return Ok(true);
    }
    // Un refus s'écrit dans la barre d'état : ce n'est pas un effet.
    if let Some(m) = w.app.status()
        && Some(m) != status.as_deref()
        && !m.starts_with("PDF écrit")
    {
        return Err(m.to_string());
    }
    Ok(before_picture != picture(&mut w.app))
}

#[test]
fn every_active_button_does_something() {
    let root = std::env::temp_dir().join(cahier_core::id::new('t'));
    let mut all: BTreeMap<String, Button> = BTreeMap::new();
    for state in STATES {
        for b in buttons(state, &root) {
            all.entry(format!("{} {:?} {}", b.tab.name(), b.menu, b.name))
                .or_insert(b);
        }
    }
    let mut dead = Vec::new();
    for (key, button) in &all {
        let mut refusals = Vec::new();
        let done = STATES
            .iter()
            .any(|state| match attempt(button, state, &root) {
                Ok(done) => done,
                Err(e) => {
                    refusals.push(format!("{state} : {e}"));
                    false
                }
            });
        if !done {
            dead.push(format!("{key} {refusals:?}"));
        }
    }
    let _ = std::fs::remove_dir_all(root);
    println!("{} boutons essayés", all.len());
    if all.len() <= 250 {
        println!("{:?}", all.keys().collect::<Vec<_>>());
    }
    assert!(all.len() > 250, "{}", all.len());
    assert!(dead.is_empty(), "sans effet :\n{}", dead.join("\n"));
}

/// Les deux poignées qui se font glisser : la barre de défilement et le curseur de zoom.
#[test]
fn drag_handles_move_something() {
    let root = std::env::temp_dir().join(cahier_core::id::new('t'));
    for name in ["défilement", "zoom"] {
        let mut w = world("texte", &root);
        run(&mut w.app, "view.zoom", json!({"percent": 200}));
        run(&mut w.app, "cursor.document_start", Value::Null);
        let hit = w
            .app
            .targets()
            .into_iter()
            .find(|h| h.name == name)
            .unwrap_or_else(|| panic!("{name} absent"));
        let (x, y) = (hit.r.x + hit.r.w / 2.0, hit.r.y + hit.r.h / 2.0);
        let before = picture(&mut w.app);
        for event in [
            InputEvent::MouseDown {
                x,
                y,
                mods: Default::default(),
                clicks: 1,
            },
            InputEvent::MouseMove {
                x: x + 30.0,
                y: y + 80.0,
                mods: Default::default(),
            },
            InputEvent::MouseUp {
                x: x + 30.0,
                y: y + 80.0,
            },
        ] {
            w.app.handle(&event).unwrap();
        }
        assert!(before != picture(&mut w.app), "{name}");
    }
    let _ = std::fs::remove_dir_all(root);
}
