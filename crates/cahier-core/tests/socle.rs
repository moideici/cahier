//! Critères du socle : format, révision, lecture défensive, registre, édition et annulation.

use cahier_core::command::Kind;
use cahier_core::format::{self, FormatError};
use cahier_core::position::block_len;
use cahier_core::*;
use serde_json::{Value, json};

fn run(e: &mut Editor, id: &str, p: Value) -> Effect {
    Registry
        .run(e, id, &p)
        .unwrap_or_else(|x| panic!("{id} {p} : {x}"))
}

fn blank() -> Editor {
    Editor::new(template::blank())
}

fn text(e: &Editor) -> Vec<String> {
    e.doc
        .leaves()
        .iter()
        .map(|b| {
            b.content()
                .map(|c| inline::plain(c))
                .unwrap_or_else(|| "¤".into())
        })
        .collect()
}

fn current(e: &Editor) -> &Block {
    e.doc
        .block(&e.selection().focus.block)
        .expect("bloc du curseur")
}

#[test]
fn revision_vector() {
    let v: Value =
        serde_json::from_str(include_str!("../../../tests/corpus/revision.json")).unwrap();
    assert_eq!(
        format::revision_of(&v["block"]),
        v["revision"].as_str().unwrap()
    );
    let block = Block::from_json(v["block"].clone()).unwrap();
    assert_eq!(
        format::block_revision(&block),
        v["revision"].as_str().unwrap()
    );
}

#[test]
fn round_trip_keeps_entries_and_signature() {
    let doc = template::sample();
    let bytes = format::write(&doc).unwrap();
    assert!(format::is_dpr(&bytes));
    let back = format::read(&bytes).unwrap();
    assert_eq!(format::to_entries(&doc), format::to_entries(&back));
    assert_eq!(format::write(&back).unwrap(), bytes);
    let document = String::from_utf8(format::to_entries(&doc)["document.json"].to_vec()).unwrap();
    assert!(document.ends_with('\n') && document.contains("\"blocks\":[\n{"));
}

#[test]
fn unknown_fields_and_blocks_survive() {
    let mut doc = template::blank();
    let raw = json!({"id":"b_zzzzzzzz","t":"component","type":"core.curve","version":1,"params":{"x":1.5},"futur":[1,"a"]});
    doc.sections[0]
        .blocks
        .push(Block::from_json(raw.clone()).unwrap().into());
    let p = json!({"id":"b_yyyyyyyy","t":"p","c":[["a",{"b":true,"nouveau":3}], {"ref":{"to":"b_zzzzzzzz","kind":"number"}}],"plus":true});
    doc.sections[0]
        .blocks
        .push(Block::from_json(p.clone()).unwrap().into());
    let back = format::read(&format::write(&doc).unwrap()).unwrap();
    assert_eq!(back.block("b_zzzzzzzz").unwrap().to_json(), raw);
    assert_eq!(back.block("b_yyyyyyyy").unwrap().to_json(), p);
}

#[test]
fn math_json_round_trip() {
    let src = json!(["x=", {"o":"f","num":["−b±",{"o":"rad","degHide":true,"e":[{"o":"sSup","e":["b"],"sup":["2"]},"−4ac"]}],"den":["2a"]},
        {"o":"m","mr":[[["1"],["0"]],[["0"],["1"]]]}, {"o":"d","begChr":"[","e":[["a"],["b"]]},
        {"o":"nary","chr":"∑","sub":["i"],"sup":["n"],"e":["i"]}, ["ℝ",{"sty":"p"}]]);
    assert_eq!(Seq::from_json(&src).unwrap().to_json(), src);
}

#[test]
fn hostile_files_are_refused() {
    let base = format::to_entries(&template::blank());
    let with = |name: &str, data: &str| {
        let mut e = base.clone();
        e.insert(name.into(), data.as_bytes().into());
        format::read(&format::pack(&e).unwrap())
    };
    let doc = |block: &str| {
        with(
            "document.json",
            &format!(r#"{{"sections":[{{"id":"s_aaaaaaaa","blocks":[{block}]}}]}}"#),
        )
    };
    let refused = |r: Result<Document, FormatError>| {
        assert!(matches!(r, Err(FormatError::Refused(_))), "{r:?}")
    };
    refused(with("../evasion", "x"));
    refused(with("media/..\\x", "x"));
    refused(doc(r#"{"id":"b_aaaaaaaa","t":"p","__proto__":{}}"#));
    refused(doc(
        r#"{"id":"b_aaaaaaaa","t":"p","c":[["x",{"color":"red;background:url(x)"}]]}"#,
    ));
    refused(doc(
        r#"{"id":"b_aaaaaaaa","t":"p","c":[["x",{"font":"a\"b"}]]}"#,
    ));
    refused(doc(
        r#"{"id":"b_aaaaaaaa","t":"p","par":{"spaceAfter":1e300}}"#,
    ));
    let deep = "[".repeat(80) + &"]".repeat(80);
    refused(doc(&format!(r#"{{"id":"b_aaaaaaaa","t":"p","x":{deep}}}"#)));
    assert!(matches!(
        format::read(b"program Projet1; begin end."),
        Err(FormatError::NotDpr)
    ));
    for link in ["javascript:alert(1)", "file:///c:/x", "\\\\serveur\\x"] {
        assert!(!format::link_is_safe(link), "{link}");
    }
}

#[test]
fn atomic_save() {
    let dir = std::env::temp_dir().join(format!("cahier-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("essai.dpr");
    let doc = template::sample();
    format::save(&doc, &path).unwrap();
    format::save(&doc, &path).unwrap();
    assert_eq!(
        format::open(&path).unwrap(),
        format::read(&format::write(&doc).unwrap()).unwrap()
    );
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn charter_styles_match_the_template() {
    let s = template::blank().styles;
    let resolve = |id: &str| s.resolve_par(&Block::paragraph(id, Vec::new()));
    let (par, t) = resolve("heading1");
    assert_eq!(
        (t.font.as_deref(), t.size, t.b),
        (Some("Cambria"), Some(28.0), Some(true))
    );
    assert_eq!(
        s.color(t.color.as_deref().unwrap()),
        Some([0x19, 0x32, 0x5B])
    );
    assert_eq!(
        (par.space_before, par.space_after),
        (Some(24.0), Some(12.0))
    );
    assert_eq!(par.border.unwrap().bottom.unwrap().width, 2.25);
    let (par, t) = resolve("definition");
    assert_eq!(
        (t.font.as_deref(), t.size),
        (Some("IBM Plex Sans"), Some(11.0))
    );
    assert_eq!(par.border.unwrap().left.unwrap().width, 1.75);
    let (_, t) = resolve("formula");
    assert_eq!(
        (t.font.as_deref(), t.size),
        (Some("IBM Plex Mono"), Some(12.0))
    );
    let page = template::blank().sections[0].page.clone();
    assert_eq!(page.margins, [61.2; 4]);
    assert!((page.text_width() - 472.9).abs() < 0.01);
    for style in s.styles.values() {
        assert!(
            style
                .based
                .as_ref()
                .is_none_or(|b| s.styles.contains_key(b))
        );
        assert!(style.next.as_ref().is_none_or(|b| s.styles.contains_key(b)));
    }
}

#[test]
fn typing_undo_redo() {
    let mut e = blank();
    for c in "Bonjour à tous".chars() {
        run(&mut e, "text.insert", json!({"text": c.to_string()}));
    }
    assert_eq!(text(&e), ["Bonjour à tous"]);
    run(&mut e, "edit.undo", Value::Null);
    assert_eq!(text(&e), ["Bonjour à"], "un pas par mot");
    run(&mut e, "edit.undo", Value::Null);
    run(&mut e, "edit.undo", Value::Null);
    assert_eq!(text(&e), [""]);
    assert!(!e.can_undo());
    run(&mut e, "edit.redo", Value::Null);
    assert_eq!(text(&e), ["Bonjour"]);
}

#[test]
fn paragraphs_split_join_and_lists() {
    let mut e = blank();
    run(
        &mut e,
        "style.apply",
        json!({"style": "Titre 2 - Chapitre"}),
    );
    run(&mut e, "text.insert", json!({"text": "Titre"}));
    run(&mut e, "text.split_paragraph", json!({}));
    assert_eq!(current(&e).style.as_deref(), Some("bodyText"));
    run(&mut e, "para.bullets", json!({}));
    run(&mut e, "text.insert", json!({"text": "un"}));
    run(&mut e, "text.split_paragraph", json!({}));
    assert!(current(&e).list.is_some());
    run(&mut e, "text.split_paragraph", json!({}));
    assert!(
        current(&e).list.is_none(),
        "Entrée sur une puce vide sort de la liste"
    );
    run(&mut e, "text.delete_backward", json!({}));
    assert_eq!(text(&e), ["Titre", "un"]);
    run(&mut e, "text.delete_backward", json!({"word": true}));
    assert_eq!(text(&e), ["Titre", ""]);
}

#[test]
fn formatting_and_selection_across_paragraphs() {
    let mut e = blank();
    run(
        &mut e,
        "text.insert",
        json!({"text": "premier\nsecond\ntroisième"}),
    );
    let ids: Vec<String> = e.doc.leaves().iter().map(|b| b.id.clone()).collect();
    run(
        &mut e,
        "cursor.set",
        json!({"anchor": {"block": ids[0], "offset": 3}, "focus": {"block": ids[2], "offset": 5}}),
    );
    run(&mut e, "format.bold", json!({}));
    let bold = |e: &Editor| e.selection_marks().iter().all(|m| m.b == Some(true));
    assert!(bold(&e));
    run(&mut e, "format.bold", json!({}));
    assert!(!bold(&e));
    let copied = e.copy();
    assert_eq!(copied.plain(), "mier\nsecond\ntrois");
    run(&mut e, "edit.cut", json!({}));
    assert_eq!(text(&e), ["preième"]);
    run(
        &mut e,
        "edit.paste",
        json!({"fragment": serde_json::to_value(&copied).unwrap()}),
    );
    assert_eq!(text(&e), ["premier", "second", "troisième"]);
    let unique: std::collections::HashSet<_> =
        e.doc.leaves().iter().map(|b| b.id.clone()).collect();
    assert_eq!(unique.len(), 3);
    run(&mut e, "edit.select_all", json!({}));
    run(&mut e, "text.delete_backward", json!({}));
    assert_eq!(text(&e), [""]);
}

#[test]
fn replace_and_case() {
    let mut e = blank();
    run(
        &mut e,
        "text.insert",
        json!({"text": "chat, Chat et chaton"}),
    );
    let r = run(
        &mut e,
        "edit.replace_all",
        json!({"query": "chat", "replace": "chien", "whole_word": true}),
    );
    assert_eq!(r, Effect::Done(json!(2)));
    assert_eq!(text(&e), ["chien, chien et chaton"]);
    run(&mut e, "edit.select_all", json!({}));
    run(&mut e, "format.case", json!({"mode": "title"}));
    assert_eq!(text(&e), ["Chien, Chien Et Chaton"]);
}

#[test]
fn equations() {
    let mut e = blank();
    run(&mut e, "text.insert", json!({"text": "Soit "}));
    run(&mut e, "equation.toggle", json!({}));
    assert!(e.in_equation());
    run(&mut e, "equation.structure", json!({"kind": "f"}));
    run(&mut e, "text.insert", json!({"text": "1"}));
    run(&mut e, "cursor.right", json!({}));
    run(&mut e, "text.insert", json!({"text": "2"}));
    run(&mut e, "cursor.right", json!({}));
    assert!(e.in_equation());
    run(&mut e, "cursor.right", json!({}));
    assert!(!e.in_equation());
    let content = current(&e).content().unwrap();
    assert_eq!(
        inline::to_json(content),
        json!(["Soit ", {"m":[{"o":"f","num":["1"],"den":["2"]}]}])
    );
    // Retour arrière : l'équation se sélectionne d'abord.
    run(&mut e, "text.delete_backward", json!({}));
    assert!(!e.selection().is_caret());
    run(&mut e, "text.delete_backward", json!({}));
    assert_eq!(text(&e), ["Soit "]);
}

#[test]
fn display_equation_and_matrix() {
    let mut e = blank();
    run(&mut e, "equation.toggle", json!({}));
    assert!(matches!(current(&e).kind, BlockKind::Math { .. }));
    run(
        &mut e,
        "equation.structure",
        json!({"kind": "m", "rows": 2, "cols": 2}),
    );
    run(&mut e, "text.insert", json!({"text": "a"}));
    run(&mut e, "equation.column_add", json!({}));
    run(&mut e, "equation.row_add", json!({}));
    let BlockKind::Math { m, .. } = &current(&e).kind else {
        panic!()
    };
    let node = m.node_at(0).unwrap();
    assert_eq!((node.cols, node.args.len()), (3, 9));
    run(&mut e, "equation.display", json!({}));
    assert!(current(&e).content().is_some());
    run(&mut e, "equation.display", json!({}));
    assert!(matches!(current(&e).kind, BlockKind::Math { .. }));
}

#[test]
fn walking_the_whole_sample() {
    let doc = template::sample();
    let (mut p, mut steps) = (doc.start(), 0);
    let mut seen = vec![p.clone()];
    while let Some(next) = doc.next_pos(&p) {
        assert_eq!(
            doc.ordered(&Selection {
                anchor: next.clone(),
                focus: p.clone()
            })
            .0,
            p,
            "ordre {p:?} {next:?}"
        );
        p = next;
        seen.push(p.clone());
        steps += 1;
        assert!(steps < 10_000);
    }
    assert_eq!(p, doc.end());
    for i in (0..seen.len() - 1).rev() {
        p = doc.prev_pos(&p).unwrap();
        assert_eq!(p, seen[i]);
    }
}

#[test]
fn tables() {
    let mut e = blank();
    run(&mut e, "insert.table", json!({"rows": 2, "cols": 2}));
    assert!(e.is_in_table());
    for t in ["a", "b", "c", "d"] {
        run(&mut e, "text.insert", json!({"text": t}));
        run(&mut e, "text.tab", json!({}));
    }
    assert_eq!(text(&e), ["a", "b", "c", "d", "", "", ""]);
    run(&mut e, "table.column_right", json!({}));
    run(&mut e, "table.delete_row", json!({}));
    run(&mut e, "table.merge_right", json!({}));
    run(&mut e, "table.delete", json!({}));
    assert!(!e.is_in_table());
}

#[test]
fn page_and_section() {
    let mut e = blank();
    run(&mut e, "text.insert", json!({"text": "avantaprès"}));
    let id = e.selection().focus.block.clone();
    run(
        &mut e,
        "cursor.set",
        json!({"focus": {"block": id, "offset": 5}}),
    );
    run(&mut e, "page.section_break", json!({}));
    run(
        &mut e,
        "page.orientation",
        json!({"orientation": "landscape"}),
    );
    assert_eq!(e.doc.sections.len(), 2);
    assert_eq!(e.doc.sections[1].page.size_pt(), (841.9, 595.3));
    assert_eq!(e.doc.sections[0].page.size_pt(), (595.3, 841.9));
    assert!(
        Registry
            .run(
                &mut e,
                "page.margins",
                &json!({"margins": [0, 500, 0, 500]})
            )
            .is_err()
    );
    assert_eq!(
        e.doc.sections[1].page.margins, [61.2; 4],
        "une erreur ne change rien"
    );
}

/// Toute commande `document` ou `preference` s'exécute sans interface ; les autres classes sont
/// refusées à distance ; aucune ne panique sur un appel plausible.
#[test]
fn registry_contract() {
    let mut ids = std::collections::HashSet::new();
    for c in Registry.all() {
        assert!(ids.insert(c.id), "identifiant en double : {}", c.id);
        assert!(!c.label.is_empty() && c.schema()["type"] == "object");
        let mut e = Editor::new(template::sample());
        match c.class {
            Class::Document | Class::Preference => {
                assert!(c.is_core(), "{} doit marcher sans interface", c.id);
            }
            _ => {
                let r = Registry.run_remote(&mut e, c.id, &json!({}));
                assert_eq!(r, Err(CommandError::Forbidden(c.id)));
                continue;
            }
        }
        let sample = |k: Kind| match k {
            Kind::Str => json!("A4"),
            Kind::Num | Kind::Int => json!(2),
            Kind::Bool => json!(true),
            Kind::Obj => json!({}),
            Kind::List => json!([40, 40, 40, 40]),
        };
        let params: serde_json::Map<String, Value> = c
            .params
            .iter()
            .map(|p| (p.name.to_string(), sample(p.kind)))
            .collect();
        for leaf in e
            .doc
            .leaves()
            .iter()
            .map(|b| (b.id.clone(), block_len(b)))
            .collect::<Vec<_>>()
        {
            let mut e = Editor::new(e.doc.clone());
            e.set_selection(Selection::caret(Pos::new(&leaf.0, leaf.1 / 2)));
            let before = e.doc.clone();
            if Registry
                .run(&mut e, c.id, &Value::Object(params.clone()))
                .is_err()
            {
                assert!(
                    e.doc.sections == before.sections,
                    "{} : une erreur a modifié le document",
                    c.id
                );
            } else {
                while e.undo() {}
                assert!(
                    e.doc.sections == before.sections,
                    "{} ne s’annule pas",
                    c.id
                );
                assert_eq!(e.doc.styles, before.styles);
            }
        }
    }
}

#[test]
fn shortcuts_come_from_word() {
    let s = |id: &str| Registry.get(id).unwrap().shortcuts();
    assert_eq!(s("format.bold"), ["Ctrl+G", "Ctrl+Maj+B"]);
    assert_eq!(s("style.heading2"), ["Ctrl+Alt+2"]);
    assert_eq!(s("para.line_single"), ["Ctrl+1"]);
    for c in Registry.all() {
        for name in c.word {
            assert!(
                !c.shortcuts().is_empty()
                    || ["Barré", "Subscript", "ViewZoomOut"]
                        .iter()
                        .any(|x| x == name),
                "{} : aucun raccourci pour {name}",
                c.id
            );
        }
    }
}

#[test]
fn a_command_cannot_make_the_file_unreadable() {
    let mut e = blank();
    for (id, p) in [
        ("format.set", json!({"marks": {"color": "rouge"}})),
        ("para.set", json!({"par": {"spaceAfter": 1e300}})),
        ("para.set", json!({"par": {"shading": "url(x)"}})),
    ] {
        assert!(Registry.run(&mut e, id, &p).is_err(), "{id} {p}");
    }
}

#[test]
fn images_and_links() {
    let mut e = blank();
    let data = base64::encode(&[1, 2, 3, 4, 5]);
    assert_eq!(base64::decode(&data).unwrap(), [1, 2, 3, 4, 5]);
    run(
        &mut e,
        "insert.image",
        json!({"data": data, "ext": "png", "width": 900, "height": 450}),
    );
    let image = e
        .doc
        .leaves()
        .iter()
        .find_map(|b| match &b.kind {
            BlockKind::Image(i) => Some(i.clone()),
            _ => None,
        })
        .unwrap();
    assert!((image.width - 472.9).abs() < 0.1 && e.doc.media.contains_key(&image.src));
    assert!(
        Registry
            .run(&mut e, "insert.link", &json!({"url": "javascript:x"}))
            .is_err()
    );
}
