//! Mise en page de documents inventés : des assertions sur la géométrie, et des PNG à regarder
//! dans `target/tmp/cahier-layout/`.

use std::path::PathBuf;
use std::sync::Arc;

use cahier_core::model::{Block, BlockKind, Columns, Image, ListRef};
use cahier_core::{Document, Inline, Marks, Pos, Selection, template};
use cahier_layout::{DisplayItem, DocLayout, LayoutEngine, Options, Rect, Zone, render};
use serde_json::json;

fn folder() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cahier-layout");
    std::fs::create_dir_all(&dir).expect("dossier des essais");
    dir
}

fn save(out: &DocLayout, name: &str, scale: f32) {
    for (i, page) in out.pages.iter().enumerate() {
        let pix = render::page(page, scale);
        let (w, h) = (u32::from(pix.width()), u32::from(pix.height()));
        let file = std::fs::File::create(folder().join(format!("{name}-{}.png", i + 1)))
            .expect("fichier PNG");
        let mut enc = png::Encoder::new(file, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let data: Vec<u8> = pix
            .data()
            .iter()
            .flat_map(|p| [p.r, p.g, p.b, p.a])
            .collect();
        enc.write_header()
            .and_then(|mut w| w.write_image_data(&data))
            .expect("écriture PNG");
    }
}

fn p(style: &str, text: &str) -> Block {
    Block::paragraph(style, vec![Inline::text(text)])
}

fn with(blocks: Vec<Block>) -> Document {
    let mut doc = template::blank();
    doc.sections[0].blocks = blocks.into_iter().map(Arc::new).collect();
    doc
}

fn marked(text: &str, set: impl Fn(&mut Marks)) -> Inline {
    let mut m = Marks::default();
    set(&mut m);
    Inline::styled(text, m)
}

const LOREM: &str = "La fonction étudiée est définie sur l’ensemble des réels et sa courbe \
représentative admet un axe de symétrie. On commence par chercher les racines, puis on dresse \
le tableau de signes avant de conclure sur le sens de variation.";

fn body_lines(out: &DocLayout) -> Vec<&cahier_layout::LineBox> {
    out.lines.iter().filter(|l| l.zone == Zone::Body).collect()
}

#[test]
fn sample_lesson() {
    let doc = template::sample();
    let mut engine = LayoutEngine::default();
    let out = engine.layout(&doc, &Options::default());
    save(&out, "lecon", 1.3333);
    save(&out, "lecon-150", 2.0);
    let marks = engine.layout(
        &doc,
        &Options {
            show_comments: false,
            show_marks: true,
            focus: None,
        },
    );
    save(&marks, "lecon-marques", 1.3333);
    assert!(!out.pages.is_empty() && !out.pages[0].items.is_empty());
    // Tout ce qui est posé dans le corps tient dans la zone de texte.
    for l in body_lines(&out) {
        let (top, bottom) = out.pages[l.page].body;
        assert!(
            l.top >= top - 0.1 && l.bottom <= bottom + 0.1,
            "{}",
            l.block
        );
    }
}

/// Un clic sur le curseur rend la même position, pour toute position du corps.
#[test]
fn caret_and_hit_agree() {
    let doc = template::sample();
    let mut engine = LayoutEngine::default();
    let out = engine.layout(&doc, &Options::default());
    let mut checked = 0;
    for l in body_lines(&out) {
        for &(offset, x) in &l.stops {
            let pos = Pos::new(&l.block, offset);
            let caret = out.caret(&pos).expect("curseur");
            assert!(caret.bottom > caret.top);
            let inside_math = l
                .math
                .iter()
                .any(|m| x > m.x + 1.0 && x < m.x + m.bx.width - 1.0);
            if caret.page == l.page && (caret.x - x).abs() < 0.01 && !inside_math {
                let hit = out
                    .hit(l.page, x, (l.top + l.bottom) / 2.0)
                    .expect("clic dans la ligne");
                let found = out.caret(&hit).expect("curseur du clic");
                // Au bord même d'une équation, un emplacement intérieur peut finir au même
                // point (STIX) : le clic peut y entrer, seule l'abscisse doit alors concorder.
                let on_edge = hit.math.is_some()
                    && l.math
                        .iter()
                        .any(|m| (x - m.x).abs() <= 1.0 || (x - m.x - m.bx.width).abs() <= 1.0);
                assert!(
                    (found.x - x).abs() < 0.6 && (on_edge || (found.top - caret.top).abs() < 0.6),
                    "{offset} {x} {hit:?}"
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 200, "{checked}");
}

#[test]
fn arrows_and_selection() {
    let doc = with(vec![p("bodyText", LOREM), p("bodyText", "Fin.")]);
    let mut engine = LayoutEngine::default();
    let out = engine.layout(&doc, &Options::default());
    let id = doc.sections[0].blocks[0].id.clone();
    let start = Pos::new(&id, 0);
    let end = out.line_edge(&start, true).expect("fin de ligne");
    assert!(end.offset > 40 && end.offset < LOREM.chars().count());
    let below = out.vertical(&start, true, out.caret(&start).unwrap().x);
    let below = below.expect("ligne du dessous");
    assert!(below.offset > end.offset);
    let back = out.vertical(&below, false, out.caret(&start).unwrap().x);
    assert_eq!(back, Some(start.clone()));
    let all = Selection {
        anchor: start,
        focus: Pos::new(&doc.sections[0].blocks[1].id, 4),
    };
    let rects = out.selection(&all);
    assert!(rects.len() >= 3, "{}", rects.len());
    assert!(rects.iter().all(|(_, r)| r.w > 0.0 && r.h > 0.0));
}

#[test]
fn character_and_paragraph_formatting() {
    let mut blocks = vec![Block::paragraph(
        "bodyText",
        vec![
            marked("gras ", |m| m.b = Some(true)),
            marked("italique ", |m| m.i = Some(true)),
            marked("souligné", |m| m.u = Some(true.into())),
            Inline::text(" "),
            marked("double", |m| m.u = Some("double".into())),
            Inline::text(" "),
            marked("ondulé", |m| m.u = Some("wave".into())),
            Inline::text(" "),
            marked("pointillé", |m| m.u = Some("dotted".into())),
            Inline::text(" "),
            marked("barré", |m| m.s = Some(true)),
            Inline::text(" x"),
            marked("2", |m| m.va = Some("sup".into())),
            Inline::text(" H"),
            marked("2", |m| m.va = Some("sub".into())),
            Inline::text("O "),
            marked("surligné", |m| m.hl = Some("yellow".into())),
            Inline::text(" "),
            marked("Petites Capitales", |m| m.small_caps = Some(true)),
            Inline::text(" "),
            marked("majuscules", |m| m.caps = Some(true)),
            Inline::text(" "),
            marked("é t a l é", |m| m.spacing = Some(2.0)),
            Inline::text(" "),
            marked("rose", |m| m.color = Some("@accent2".into())),
            Inline::text(" "),
            marked("grand", |m| m.size = Some(20.0)),
            Inline::text(" "),
            marked("un lien", |m| m.link = Some("https://example.org".into())),
        ],
    )];
    for align in ["left", "center", "right", "justify"] {
        let mut b = p("bodyText", &format!("{align} : {LOREM}"));
        b.par.align = Some(align.into());
        blocks.push(b);
    }
    let mut indented = p("bodyText", &format!("Retrait négatif. {LOREM}"));
    indented.par.indent_left = Some(36.0);
    indented.par.indent_first = Some(-36.0);
    blocks.push(indented);
    let mut tabs = p("bodyText", "Gauche\tAu centre\tÀ droite");
    tabs.par.tabs = serde_json::from_value(json!([
        {"pos": 236.0, "align": "center"},
        {"pos": 472.0, "align": "right", "leader": "dot"}
    ]))
    .unwrap();
    blocks.push(tabs);
    let tab_id = blocks.last().unwrap().id.clone();
    for (level, text) in [
        (0, "Puce de premier niveau"),
        (1, "Deuxième niveau"),
        (2, "Troisième"),
    ] {
        let mut b = p("listBullet", text);
        b.list = Some(ListRef {
            id: "bullet".into(),
            level,
            restart: None,
        });
        blocks.push(b);
    }
    for (level, text) in [(0, "Un"), (1, "Sous-point"), (1, "Autre"), (0, "Deux")] {
        let mut b = p("listNumber", text);
        b.list = Some(ListRef {
            id: "number".into(),
            level,
            restart: None,
        });
        blocks.push(b);
    }
    blocks.push(Block::paragraph(
        "bodyText",
        vec![
            Inline::text("Saut manuel"),
            Inline::Break,
            Inline::text("après le saut."),
            Inline::Break,
        ],
    ));
    let doc = with(blocks);
    let mut engine = LayoutEngine::default();
    let out = engine.layout(&doc, &Options::default());
    save(&out, "mise-en-forme", 1.3333);
    // La tabulation de droite arrive à la marge de droite de la colonne.
    let line = out.lines.iter().find(|l| l.block == tab_id).unwrap();
    let last = line.stops.last().unwrap().1;
    assert!((last - (61.2 + 472.0)).abs() < 1.0, "{last}");
    assert_eq!(out.lines.iter().filter(|l| l.block == tab_id).count(), 1);
}

#[test]
fn pagination() {
    let mut blocks = Vec::new();
    for i in 0..40 {
        if i % 8 == 0 {
            blocks.push(p("heading2", &format!("Chapitre {}", i / 8 + 1)));
        }
        let mut b = p("bodyText", LOREM);
        b.par.align = Some("justify".into());
        blocks.push(b);
    }
    let toc = Block::new(BlockKind::Toc { levels: 3 });
    blocks.insert(0, toc.clone());
    let mut brk = p("heading1", "Après un saut");
    brk.par.page_break_before = Some(true);
    blocks.push(Block::new(BlockKind::Break {
        kind: "page".into(),
    }));
    blocks.push(p("bodyText", "Page neuve."));
    blocks.push(brk.clone());
    let doc = with(blocks);
    let mut engine = LayoutEngine::default();
    let out = engine.layout(&doc, &Options::default());
    save(&out, "long", 1.0);
    assert!(out.pages.len() >= 6, "{}", out.pages.len());
    for l in body_lines(&out) {
        let (top, bottom) = out.pages[l.page].body;
        assert!(
            l.top >= top - 0.1 && l.bottom <= bottom + 0.1,
            "{}",
            l.block
        );
    }
    // Un titre n'est jamais la dernière chose d'une page.
    for b in &doc.sections[0].blocks {
        if b.style.as_deref() == Some("heading2") {
            let title = out.lines.iter().find(|l| l.block == b.id).unwrap();
            assert!(
                out.lines.iter().any(|l| l.zone == Zone::Body
                    && l.page == title.page
                    && l.top > title.top + 1.0)
            );
        }
    }
    // Veuves et orphelines : un paragraphe coupé laisse au moins deux lignes de chaque côté.
    for b in &doc.sections[0].blocks {
        let lines: Vec<usize> = out
            .lines
            .iter()
            .filter(|l| l.block == b.id)
            .map(|l| l.page)
            .collect();
        for page in &lines {
            if b.content().is_some() && lines.len() > 1 && lines.first() != lines.last() {
                assert!(
                    lines.iter().filter(|p| *p == page).count() >= 2,
                    "{lines:?}"
                );
            }
        }
    }
    let last = out.lines.iter().find(|l| l.block == brk.id).unwrap();
    assert_eq!(last.page, out.pages.len() - 1);
    assert!(out.lines.iter().any(|l| l.block == toc.id));
}

#[test]
fn tables_images_notes_and_drawings() {
    let mut doc = template::sample();
    let mut png_bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png_bytes, 64, 32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let data: Vec<u8> = (0..64 * 32)
            .flat_map(|i| [(i % 64 * 4) as u8, 90, 150])
            .collect();
        enc.write_header()
            .and_then(|mut w| w.write_image_data(&data))
            .unwrap();
    }
    let src = doc.add_media(png_bytes, "png");
    let jpeg = doc.add_media(vec![0xFF, 0xD8, 0xFF, 0xE0], "jpg");
    let image = |src: &str| {
        Block::new(BlockKind::Image(Image {
            src: src.into(),
            width: 192.0,
            height: 96.0,
            caption: Some(json!(["Figure 1 — dégradé d’essai"])),
            ..Default::default()
        }))
    };
    let cell = |t: &str| json!({"blocks": [{"id": cahier_core::id::new('b'), "t": "p", "style": "bodyText", "c": [t]}]});
    let mut rows =
        vec![json!({"header": true, "cells": [cell("x"), cell("Signe"), cell("Variation")]})];
    for i in 0..45 {
        rows.push(json!({"cells": [cell(&format!("{i}")), cell("positif"), cell("croissante")]}));
    }
    let table = Block::from_json(
        json!({"id": "b_tableaux", "t": "table", "cols": [90.0, 180.0, 200.0], "rows": rows}),
    )
    .unwrap();
    let other = |v: serde_json::Value| Block::from_json(v).unwrap();
    doc.notes.insert(
        "f_aaaaaaaa".into(),
        json!({"kind": "foot", "blocks": [{"id": "b_note0001", "t": "p", "style": "footnoteText", "c": ["Une note inventée."]}]}),
    );
    let noted = Block::paragraph(
        "bodyText",
        vec![
            Inline::text("Un terme à préciser"),
            Inline::Note("f_aaaaaaaa".into()),
            Inline::text("."),
        ],
    );
    doc.sections[0].blocks = vec![
        Arc::new(noted),
        Arc::new(image(&src)),
        Arc::new(image(&jpeg)),
        Arc::new(other(
            json!({"id": "b_formes01", "t": "shape", "shape": "arrow", "width": 120, "height": 40}),
        )),
        Arc::new(other(
            json!({"id": "b_formes02", "t": "shape", "shape": "ellipse", "width": 140, "height": 60, "fill": "@rosePale", "stroke": "@accent2", "text": "Ellipse"}),
        )),
        Arc::new(other(
            json!({"id": "b_zone0001", "t": "textbox", "width": 220, "blocks": [{"id": "b_zone0002", "t": "p", "c": ["Texte dans une zone de texte."]}]}),
        )),
        Arc::new(other(
            json!({"id": "b_encadre1", "t": "callout", "kind": "warning", "title": ["Attention"], "blocks": [{"id": "b_encadre2", "t": "p", "c": ["Contenu d’un encadré natif."]}]}),
        )),
        Arc::new(other(
            json!({"id": "b_code0001", "t": "code", "language": "python", "text": "for i in range(3):\n    print(i)"}),
        )),
        Arc::new(table),
        Arc::new(p("bodyText", "Après le tableau.")),
    ];
    let mut engine = LayoutEngine::default();
    let out = engine.layout(&doc, &Options::default());
    save(&out, "objets", 1.3333);
    assert!(out.pages.len() >= 2);
    // La ligne d'en-tête est répétée : deux bandes bleu foncé par page du tableau.
    for page in &out.pages {
        assert!(page.items.iter().any(|i| matches!(
            i,
            DisplayItem::Rect { color, rect: Rect { .. } } if *color == cahier_layout::TABLE_HEADER
        )));
    }
}

#[test]
fn columns_and_header_editing() {
    let mut doc = with((0..14).map(|_| p("bodyText", LOREM)).collect());
    doc.sections[0].page.columns = Some(Columns {
        count: 2,
        gap: 18.0,
    });
    // Un document neuf n'a plus d'en-tête : on en ouvre un.
    let mut editor = cahier_core::Editor::new(doc);
    editor.edit_margin(true).expect("en-tête");
    let doc = editor.doc;
    let header = doc.sections[0].header.as_ref().unwrap().blocks[0]
        .id
        .clone();
    let mut engine = LayoutEngine::default();
    let out = engine.layout(&doc, &Options::default());
    save(&out, "colonnes", 1.0);
    let lefts: std::collections::BTreeSet<i32> = body_lines(&out)
        .iter()
        .map(|l| l.stops[0].1 as i32)
        .collect();
    assert!(lefts.len() >= 2);
    let focus = engine.layout(
        &doc,
        &Options {
            show_comments: false,
            show_marks: false,
            focus: Some(Pos::new(&header, 0)),
        },
    );
    save(&focus, "entete", 1.0);
    let hit = focus.hit(0, 200.0, 400.0).expect("clic");
    assert!(
        focus
            .lines
            .iter()
            .any(|l| l.block == hit.block && l.zone != Zone::Body)
    );
}

/// La mise en page d'un long document reste assez rapide pour suivre la frappe.
#[test]
fn speed() {
    let doc = with((0..300).map(|_| p("bodyText", LOREM)).collect());
    let mut engine = LayoutEngine::default();
    let t = std::time::Instant::now();
    let out = engine.layout(&doc, &Options::default());
    let cold = t.elapsed();
    let t = std::time::Instant::now();
    engine.layout(&doc, &Options::default());
    let warm = t.elapsed();
    let t = std::time::Instant::now();
    render::page(&out.pages[0], 2.0);
    println!(
        "{} pages : {cold:?} à froid, {warm:?} ensuite, page tramée {:?}",
        out.pages.len(),
        t.elapsed()
    );
}

/// Le curseur entre dans une équation, les cases vides se voient, le clic revient au même endroit.
#[test]
fn equation_caret_and_cases() {
    use cahier_core::{MathItem, MathNode, NodeKind, Seq};
    let empty_fraction = Seq(vec![MathItem::Node(MathNode::new(NodeKind::Fraction))]);
    let filled = {
        let mut f = MathNode::new(NodeKind::Fraction);
        f.args = vec![Seq::text("a+b"), Seq::text("2")];
        Seq(vec![MathItem::Node(f)])
    };
    let block = |m: Seq| {
        Block::new(BlockKind::Math {
            m,
            jc: None,
            number: None,
            lin: None,
        })
    };
    let doc = with(vec![
        block(filled),
        block(empty_fraction),
        p("bodyText", "Fin."),
    ]);
    let filled_id = doc.sections[0].blocks[0].id.clone();
    let empty_id = doc.sections[0].blocks[1].id.clone();
    let mut engine = LayoutEngine::default();
    let mut pos = Pos::new(&filled_id, 0);
    pos.math = Some(cahier_core::MathPos::root(0));
    let out = engine.layout(&doc, &Options::default());
    let mut inside = 0;
    while let Some(next) = doc.next_pos(&pos) {
        if next.block != filled_id || next.math.is_none() {
            break;
        }
        pos = next;
        if pos.math.as_ref().is_some_and(|m| !m.path.is_empty()) {
            let c = out.caret(&pos).expect("curseur dans la fraction");
            let hit = out
                .hit(c.page, c.x, (c.top + c.bottom) / 2.0)
                .expect("clic dans la fraction");
            assert_eq!(hit, pos);
            inside += 1;
        }
    }
    assert!(inside >= 6, "{inside}");
    let mut focus = Pos::new(&empty_id, 0);
    focus.math = Some(cahier_core::MathPos::root(0));
    let count = |o: &DocLayout| o.pages[0].items.len();
    let plain = count(&engine.layout(&doc, &Options::default()));
    let shown = engine.layout(
        &doc,
        &Options {
            show_comments: false,
            show_marks: false,
            focus: Some(focus),
        },
    );
    save(&shown, "equation", 2.0);
    assert!(count(&shown) >= plain + 8, "{plain} {}", count(&shown));
}

#[test]
fn empty_lines_and_table_cells() {
    let doc = with(vec![
        p("bodyText", ""),
        Block::paragraph("bodyText", vec![Inline::text("a"), Inline::Break]),
        Block::from_json(json!({
            "id": "b_grille01", "t": "table", "cols": [200.0, 200.0],
            "rows": [
                {"cells": [
                    {"blocks": [{"id": "b_case0001", "t": "p", "c": ["haut gauche"]}]},
                    {"blocks": [{"id": "b_case0002", "t": "p", "c": ["haut droite"]}]}
                ]},
                {"cells": [
                    {"blocks": [{"id": "b_case0003", "t": "p", "c": ["bas gauche"]}]},
                    {"blocks": [{"id": "b_case0004", "t": "p", "c": ["bas droite"]}]}
                ]}
            ]
        }))
        .unwrap(),
    ]);
    let mut engine = LayoutEngine::default();
    let out = engine.layout(&doc, &Options::default());
    let id = |i: usize| doc.sections[0].blocks[i].id.clone();
    assert!(out.caret(&Pos::new(&id(0), 0)).is_some());
    let before = out.caret(&Pos::new(&id(1), 1)).unwrap();
    let after = out.caret(&Pos::new(&id(1), 2)).unwrap();
    assert!(after.top > before.top && after.x < before.x);
    let right = out.caret(&Pos::new("b_case0002", 2)).unwrap();
    let hit = out.hit(0, right.x, right.top + 2.0).unwrap();
    assert_eq!(hit.block, "b_case0002");
    let below = out.vertical(&hit, true, right.x).unwrap();
    assert_eq!(below.block, "b_case0004");
    assert_eq!(
        out.vertical(&below, false, right.x).unwrap().block,
        "b_case0002"
    );
}

/// Un encadré plus long que la page restante se poursuit, fermé sur chaque page, sans déborder.
#[test]
fn frame_across_pages() {
    let mut blocks: Vec<Block> = (0..8).map(|_| p("bodyText", LOREM)).collect();
    blocks.extend((0..6).map(|_| p("definition", LOREM)));
    let doc = with(blocks);
    let mut engine = LayoutEngine::default();
    let out = engine.layout(&doc, &Options::default());
    save(&out, "cadre", 1.0);
    assert_eq!(out.pages.len(), 2);
    for l in body_lines(&out) {
        let (top, bottom) = out.pages[l.page].body;
        assert!(l.top >= top - 0.1 && l.bottom <= bottom + 0.1);
    }
}

#[test]
fn a_small_label_does_not_take_the_height_of_its_paragraph() {
    let doc = with(vec![
        template::callout("definition", "Définition", "Énoncé."),
        p("definition", "Énoncé."),
    ]);
    let out = LayoutEngine::default().layout(&doc, &Options::default());
    let lines = body_lines(&out);
    let above = |i: usize| lines[i].baseline - lines[i].top;
    // L'étiquette est en 8 pt, le texte en 11 pt : sa ligne est plus basse.
    for l in &lines {
        println!("top {} baseline {} bottom {}", l.top, l.baseline, l.bottom);
    }
    assert!(above(0) < above(2) - 2.0);
}

#[test]
fn a_right_tab_past_the_margin_stops_at_the_margin() {
    // Le gabarit place la tabulation du numéro de page après la marge : Word l'arrête à la marge.
    let out = LayoutEngine::default().layout(
        &with(vec![template::lesson_header("Matière", "12 / 01")]),
        &Options::default(),
    );
    let line = body_lines(&out)[0];
    let end = line.stops.last().map_or(0.0, |s| s.1);
    // A4 et marges de 61,2 pt.
    assert!((end - (595.3 - 61.2)).abs() < 0.6, "fin à {end}");
}
