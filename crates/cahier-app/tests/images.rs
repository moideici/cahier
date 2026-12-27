//! Images et menu du clic droit, à la souris et au clavier, sans fenêtre. Contenus inventés.

use std::path::PathBuf;

use cahier_app::scene::{Action, Ui};
use cahier_app::{App, InputEvent, Modifiers};
use cahier_core::model::Image;
use cahier_core::{BlockKind, Pos, Selection};
use serde_json::{Value, json};

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(cahier_core::id::new('t'));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn png(dir: &std::path::Path, name: &str, w: u32, h: u32) -> PathBuf {
    let path = dir.join(name);
    image::RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, 170])
    })
    .save(&path)
    .unwrap();
    path
}

const SHIFT: Modifiers = Modifiers {
    ctrl: false,
    shift: true,
    alt: false,
};

fn send(a: &mut App, e: InputEvent) {
    a.handle(&e).unwrap();
}

fn run(a: &mut App, id: &str, params: Value) {
    a.command(id, &params).unwrap();
}

fn key(a: &mut App, name: &str, mods: Modifiers) {
    send(
        a,
        InputEvent::Key {
            key: name.into(),
            mods,
            text: None,
        },
    );
}

fn click(a: &mut App, on: &str) {
    send(a, InputEvent::Click { on: on.into() });
}

fn type_in(a: &mut App, t: &str) {
    send(a, InputEvent::Type { text: t.into() });
}

fn drag(a: &mut App, from: (f32, f32), to: (f32, f32), mods: Modifiers) {
    send(
        a,
        InputEvent::MouseDown {
            x: from.0,
            y: from.1,
            mods,
            clicks: 1,
        },
    );
    send(
        a,
        InputEvent::MouseMove {
            x: to.0,
            y: to.1,
            mods,
        },
    );
    send(a, InputEvent::MouseUp { x: to.0, y: to.1 });
}

fn picture(a: &App) -> Image {
    a.editor
        .doc
        .leaves()
        .iter()
        .find_map(|b| match &b.kind {
            BlockKind::Image(i) => Some(i.clone()),
            _ => None,
        })
        .expect("une image")
}

fn images(a: &App) -> usize {
    a.editor
        .doc
        .leaves()
        .iter()
        .filter(|b| matches!(b.kind, BlockKind::Image(_)))
        .count()
}

/// Un paragraphe, une image posée par glisser-déposer, sélectionnée.
fn app() -> App {
    let d = dir();
    let file = png(&d, "essai.png", 400, 200);
    let mut a = App::blank(d.join("etat"));
    type_in(&mut a, "Avant l’image.");
    key(&mut a, "Entrée", Modifiers::default());
    send(
        &mut a,
        InputEvent::Drop {
            path: file,
            x: -1.0,
            y: -1.0,
        },
    );
    a
}

#[test]
fn drop_inserts_and_selects() {
    let a = app();
    let i = picture(&a);
    assert_eq!((i.width, i.height), (300.0, 150.0));
    assert!(a.editor.selected_image().is_some());
}

#[test]
fn corner_keeps_proportions_and_shift_frees() {
    let mut a = app();
    let p = a.handle_point(1, 1).expect("poignée");
    drag(&mut a, p, (p.0 - 100.0, p.1 - 10.0), Modifiers::default());
    let i = picture(&a);
    assert!(i.width < 300.0, "{}", i.width);
    assert!((i.width / i.height - 2.0).abs() < 0.02, "{i:?}");
    run(&mut a, "edit.undo", Value::Null);
    assert_eq!(picture(&a).width, 300.0, "un seul pas d’annulation");
    let p = a.handle_point(1, 1).expect("poignée");
    drag(&mut a, p, (p.0 - 100.0, p.1 - 10.0), SHIFT);
    let i = picture(&a);
    assert!((i.width / i.height - 2.0).abs() > 0.2, "{i:?}");
}

#[test]
fn rotation_and_crop_with_the_mouse() {
    let mut a = app();
    let top = a.handle_point(0, -2).expect("rotation");
    let right = a.handle_point(1, 0).unwrap();
    let center = a.image_point(0).unwrap();
    // La poignée menée à droite du centre : un quart de tour.
    drag(
        &mut a,
        top,
        (right.0 + 20.0, center.1),
        Modifiers::default(),
    );
    assert_eq!(picture(&a).extra["rot"], 90.0);
    run(&mut a, "edit.undo", Value::Null);

    click(&mut a, "tab:Format de l’image");
    click(&mut a, "Rogner");
    let p = a.handle_point(1, 0).unwrap();
    drag(&mut a, p, (p.0 - 100.0, p.1), Modifiers::default());
    let i = picture(&a);
    let crop = i.crop.clone().expect("rognée");
    let right = crop[2].as_f64().unwrap();
    assert!(right > 0.2 && right < 0.3, "{crop}");
    assert!((i.width - 300.0 * (1.0 - right)).abs() < 0.3, "{i:?}");
    key(&mut a, "Entrée", Modifiers::default());
    click(&mut a, "Réinitialiser");
    let i = picture(&a);
    assert_eq!((i.width, i.height, i.crop), (300.0, 150.0, None));
}

#[test]
fn square_wrap_puts_text_beside_and_dragging_moves() {
    let mut a = app();
    let id = a.editor.selected_image().unwrap().block;
    run(
        &mut a,
        "image.set",
        json!({"block": id, "props": {"wrap": "square", "width": 150, "height": 120}}),
    );
    let after = a.editor.doc.leaves().last().map(|b| b.id.clone()).unwrap();
    run(&mut a, "cursor.set", json!({"focus": Pos::new(&after, 0)}));
    type_in(
        &mut a,
        "Ce paragraphe est assez long pour passer à côté de l’image puis revenir en pleine \
         largeur une fois dessous. Il continue encore un peu, avec des mots simples, des \
         virgules et des points. Et encore une phrase pour remplir la page comme il faut, \
         jusqu’à dépasser le bas du cadre de l’image posée à gauche du texte.",
    );
    let block = a.editor.selection().focus.block.clone();
    let line_x = |a: &mut App, offset: usize| {
        run(a, "cursor.set", json!({"focus": Pos::new(&block, offset)}));
        run(a, "cursor.line_start", Value::Null);
        let end = a.editor.selection().focus.offset;
        (end, a.image_point(0).unwrap())
    };
    // La première ligne commence à droite de l'image : un clic à gauche du texte la sélectionne.
    let (_, center) = line_x(&mut a, 0);
    drag(&mut a, center, center, Modifiers::default());
    assert!(a.editor.selected_image().is_some());
    let before = picture(&a).float.unwrap();
    let c = a.image_point(0).unwrap();
    drag(&mut a, c, (c.0 + 250.0, c.1 + 8.0), Modifiers::default());
    let after_move = picture(&a).float.unwrap();
    assert!(
        after_move["x"].as_f64().unwrap() > before["x"].as_f64().unwrap() + 100.0,
        "{before} {after_move}"
    );
    assert_eq!(after_move["wrap"], "square");
    run(&mut a, "edit.undo", Value::Null);
    assert_eq!(picture(&a).float.unwrap(), before);
}

#[test]
fn caption_alt_and_wrap_survive_save() {
    let mut a = app();
    click(&mut a, "tab:Format de l’image");
    click(&mut a, "menu:Wrap");
    click(&mut a, "item:Carré");
    click(&mut a, "Légende");
    key(&mut a, "Entrée", Modifiers::default());
    click(&mut a, "Texte de remplacement");
    type_in(&mut a, "Un dégradé");
    key(&mut a, "Entrée", Modifiers::default());
    let path = dir().join("image.dpr");
    run(&mut a, "file.save_as", json!({"path": path}));
    let doc = cahier_core::format::open(&path).unwrap();
    let saved = doc
        .leaves()
        .iter()
        .find_map(|b| match &b.kind {
            BlockKind::Image(i) => Some(i.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!((saved.width, saved.height), (300.0, 150.0));
    assert_eq!(saved.alt.as_deref(), Some("Un dégradé"));
    assert!(saved.caption.is_some());
    assert_eq!(saved.float.unwrap()["wrap"], "square");
}

#[test]
fn clipboard_image_pastes_and_copies() {
    let d = dir();
    let file = png(&d, "capture.png", 100, 80);
    let mut a = App::blank(d.join("etat"));
    send(&mut a, InputEvent::Clipboard { path: file });
    key(
        &mut a,
        "V",
        Modifiers {
            ctrl: true,
            ..Default::default()
        },
    );
    assert_eq!(images(&a), 1);
    // Copier l'image, la recoller : deux images, réglages compris.
    let id = a.editor.selected_image().unwrap().block;
    run(
        &mut a,
        "image.set",
        json!({"block": id, "props": {"rot": 30}}),
    );
    run(&mut a, "edit.copy", Value::Null);
    key(&mut a, "Échap", Modifiers::default());
    run(&mut a, "edit.paste", Value::Null);
    assert_eq!(images(&a), 2);
    assert!(
        a.editor.doc.leaves().iter().all(|b| match &b.kind {
            BlockKind::Image(i) => i.extra.contains_key("rot"),
            _ => true,
        }),
        "la copie garde sa rotation"
    );
}

#[test]
fn delete_and_typing_next_to_a_picture() {
    let mut a = app();
    type_in(&mut a, "après");
    assert_eq!(images(&a), 1, "la frappe ne remplace pas l’image");
    let p = a.image_point(0).unwrap();
    drag(&mut a, p, p, Modifiers::default());
    key(&mut a, "Suppr", Modifiers::default());
    assert_eq!(images(&a), 0);
}

fn menu_names(a: &mut App) -> Vec<String> {
    a.targets()
        .into_iter()
        .filter(|h| h.name.starts_with("item:") && h.enabled)
        .map(|h| h.name)
        .collect()
}

/// Les situations où l'on ouvre le menu, et le point visé.
fn situation(name: &str) -> (App, f32, f32) {
    let d = dir();
    let mut a = App::blank(d.join("etat"));
    a.height = 900.0;
    type_in(&mut a, "Un premier paragraphe avec un lien et des mots.");
    let first = a.editor.selection().focus.block.clone();
    let select = |a: &mut App, block: &str, from: usize, to: usize| {
        a.editor.set_selection(Selection {
            anchor: Pos::new(block, from),
            focus: Pos::new(block, to),
        });
    };
    match name {
        "texte" => select(&mut a, &first, 3, 10),
        "lien" => {
            select(&mut a, &first, 30, 34);
            run(&mut a, "insert.link", json!({"url": "https://exemple.fr"}));
            select(&mut a, &first, 32, 32);
        }
        "liste" => run(&mut a, "para.numbering", Value::Null),
        "tableau" => {
            key(&mut a, "Entrée", Modifiers::default());
            run(&mut a, "insert.table", json!({"rows": 3, "cols": 3}));
            type_in(&mut a, "case");
        }
        "équation" => {
            key(&mut a, "Entrée", Modifiers::default());
            run(&mut a, "equation.toggle", Value::Null);
            run(
                &mut a,
                "equation.structure",
                json!({"kind": "m", "rows": 2, "cols": 2}),
            );
            type_in(&mut a, "ab");
        }
        "image" => {
            key(&mut a, "Entrée", Modifiers::default());
            let file = png(&d, "i.png", 1600, 800);
            send(
                &mut a,
                InputEvent::Drop {
                    path: file,
                    x: -1.0,
                    y: -1.0,
                },
            );
            let id = a.editor.selected_image().unwrap().block;
            run(
                &mut a,
                "image.set",
                json!({"block": id, "props": {"width": 160, "height": 80}}),
            );
        }
        "pied" => run(&mut a, "footer.edit", Value::Null),
        _ => unreachable!(),
    }
    run(&mut a, "edit.copy", Value::Null);
    if name == "texte" || name == "liste" {
        run(&mut a, "cursor.set", json!({"focus": Pos::new(&first, 5)}));
        select(&mut a, &first, 3, 10);
    }
    // Au clavier : le menu s'ouvre au curseur.
    let point = if name == "image" {
        a.image_point(0).unwrap()
    } else {
        (-1.0, -1.0)
    };
    (a, point.0, point.1)
}

fn open(a: &mut App, x: f32, y: f32) {
    if x < 0.0 {
        key(a, "F10", SHIFT);
    } else {
        send(a, InputEvent::ContextMenu { x, y });
    }
}

fn observe(a: &mut App) -> (u64, String, usize, Vec<u8>) {
    send(
        a,
        InputEvent::MouseMove {
            x: -10.0,
            y: -10.0,
            mods: Default::default(),
        },
    );
    (
        a.editor.revision(),
        format!("{:?}", a.editor.selection()),
        a.requests.len(),
        a.render().data_as_u8_slice().to_vec(),
    )
}

#[test]
fn no_entry_of_the_context_menu_is_dead() {
    let mut dead = Vec::new();
    for name in [
        "texte",
        "lien",
        "liste",
        "tableau",
        "équation",
        "image",
        "pied",
    ] {
        let (mut a, x, y) = situation(name);
        open(&mut a, x, y);
        let names = menu_names(&mut a);
        assert!(!names.is_empty(), "{name}");
        // Les entrées, puis celles de chaque sous-menu.
        let mut entries: Vec<(Option<String>, String)> = Vec::new();
        for n in &names {
            let sub = a
                .targets()
                .iter()
                .any(|h| h.name == *n && matches!(h.action, Action::Ui(Ui::Submenu(_))));
            if sub {
                click(&mut a, n);
                for t in a.targets() {
                    if t.name.starts_with("sous:") && t.enabled {
                        entries.push((Some(n.clone()), t.name.clone()));
                    }
                }
            } else {
                entries.push((None, n.clone()));
            }
        }
        for (parent, entry) in entries {
            // Enregistrer et remplacer passent par un choix de fichier, absent ici ; « Coller »
            // l'original ou « Garder la mise en forme » recollent la sélection sur elle-même.
            // « Ouvrir le lien » sort de Cahier. Un choix déjà coché ne change rien, comme Word.
            if [
                "Remplacer",
                "Enregistrer",
                "Coller",
                "Garder",
                "Copier",
                "Ouvrir",
                "Aligné sur",
            ]
            .iter()
            .any(|w| entry.contains(w))
            {
                continue;
            }
            let (mut a, x, y) = situation(name);
            open(&mut a, x, y);
            let shut = {
                key(&mut a, "Échap", Modifiers::default());
                observe(&mut a)
            };
            open(&mut a, x, y);
            if let Some(p) = &parent {
                click(&mut a, p);
            }
            click(&mut a, &entry);
            if shut == observe(&mut a) && a.status().is_none() {
                dead.push(format!("{name} : {entry}"));
            }
        }
    }
    assert!(dead.is_empty(), "sans effet : {dead:#?}");
}

#[test]
fn keyboard_walks_the_menu_and_it_stays_in_the_window() {
    let (mut a, _, _) = situation("tableau");
    // Coin bas droit d'une petite fenêtre.
    send(
        &mut a,
        InputEvent::Resize {
            width: 800.0,
            height: 560.0,
            scale: 1.0,
        },
    );
    send(&mut a, InputEvent::ContextMenu { x: 640.0, y: 520.0 });
    for h in a.targets() {
        if h.name.starts_with("item:") || h.name.starts_with("mini") {
            assert!(
                h.r.x >= 0.0 && h.r.right() <= 800.0 && h.r.y >= 0.0 && h.r.bottom() <= 560.0,
                "{} hors de la fenêtre : {:?}",
                h.name,
                h.r
            );
        }
    }
    key(&mut a, "Échap", Modifiers::default());
    assert!(menu_names(&mut a).is_empty());

    let (mut a, _, _) = situation("tableau");
    let rows = |a: &App| a.editor.doc.leaves().len();
    let before = rows(&a);
    key(&mut a, "Menu", Modifiers::default());
    // Jusqu'à « Insérer », son sous-menu, deuxième entrée : une ligne en dessous.
    let target = menu_names(&mut a)
        .iter()
        .position(|n| n == "item:Insérer")
        .expect("Insérer");
    for _ in 0..=target {
        key(&mut a, "Bas", Modifiers::default());
    }
    key(&mut a, "Droite", Modifiers::default());
    key(&mut a, "Bas", Modifiers::default());
    key(&mut a, "Entrée", Modifiers::default());
    assert_eq!(rows(&a), before + 3, "une ligne de trois cases");
}

#[test]
fn inserting_again_keeps_the_first_picture() {
    let mut a = app();
    let file = png(&dir(), "deux.png", 100, 100);
    send(
        &mut a,
        InputEvent::Drop {
            path: file,
            x: -1.0,
            y: -1.0,
        },
    );
    assert_eq!(images(&a), 2);
    run(&mut a, "insert.table", json!({"rows": 2, "cols": 2}));
    assert_eq!(images(&a), 2);
}

#[test]
fn a_picture_dropped_inside_a_word_does_not_cut_it() {
    let d = dir();
    let file = png(&d, "essai.png", 200, 100);
    let mut a = App::blank(d.join("etat"));
    let text = "La photosynthèse permet aux plantes de fabriquer leur matière.";
    type_in(&mut a, text);
    // Un clic au même endroit vérifie que le point vise bien le milieu du texte.
    let (x, y) = (470.0, 297.0);
    send(
        &mut a,
        InputEvent::MouseDown {
            x,
            y,
            mods: Modifiers::default(),
            clicks: 1,
        },
    );
    send(&mut a, InputEvent::MouseUp { x, y });
    let at = a.editor.selection().focus.offset;
    assert!(
        at > 0 && at < text.chars().count(),
        "point hors du texte : {at}"
    );
    send(&mut a, InputEvent::Drop { path: file, x, y });
    assert_eq!(images(&a), 1);
    let kept = a
        .editor
        .doc
        .leaves()
        .iter()
        .filter_map(|b| b.content())
        .any(|c| cahier_core::inline::plain(c) == text);
    assert!(kept, "le paragraphe doit rester entier");
}
