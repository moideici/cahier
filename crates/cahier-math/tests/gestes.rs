//! Retour arrière, Entrée, Tab, curseur, annulation, conversions, ruban et géométrie.

mod commun;

use cahier_core::{Effect, MathPos, Registry, Seq};
use cahier_math::keys::{Key, insert, press, toggle_normal_text};
use cahier_math::{Item, MathFont, gallery, layout, parse_linear};
use commun::{more, root, tree, type_keys};

fn typed(keys: &str) -> String {
    tree(&root(&type_keys(keys)))
}

#[test]
fn space_opens_the_argument_and_a_second_space_leaves_it() {
    assert_eq!(typed("sin "), r#"func(fName(r[sty=p]"sin") e())"#);
    assert_eq!(typed("sin x y"), r#"func(fName(r[sty=p]"sin") e("x")) "y""#);
    assert_eq!(
        typed("\\sum _(k=1)^n k k"),
        r#"nary{chr=∑}(sub("k=1") sup("n") e("k")) "k""#
    );
    assert_eq!(typed("\\sqrt  x"), r#"rad{degHide=1}(deg() e("x"))"#);
    assert_eq!(typed("a/ 2"), r#"f(num("a") den("2"))"#);
    assert_eq!(typed("x^ 2"), r#"sSup(e("x") sup("2"))"#);
}

#[test]
fn undo_gives_back_the_typed_text() {
    let mut e = type_keys("a/b ");
    assert!(e.undo());
    assert_eq!(tree(&root(&e)), r#""a/b ""#);
    let mut e = type_keys("\\alpha ");
    assert_eq!(tree(&root(&e)), r#""α""#);
    assert!(e.undo());
    assert_eq!(tree(&root(&e)), r#""\alpha ""#);
    assert!(e.redo());
    assert_eq!(tree(&root(&e)), r#""α""#);
}

#[test]
fn quoted_text_is_left_alone() {
    assert_eq!(typed("\"a/b \\alpha "), "\"\"a/b \\alpha \"");
    assert_eq!(typed("\"si \" x"), r#"r[nor]"si " "x""#);
}

#[test]
fn backspace_selects_a_structure_then_deletes_it() {
    let mut e = type_keys("1+a/b ");
    more(&mut e, "⌫");
    assert!(!e.selection().is_caret());
    more(&mut e, "⌫");
    assert_eq!(tree(&root(&e)), r#""1+""#);
}

#[test]
fn backspace_takes_structures_apart() {
    // Dénominateur vidé, puis Retour arrière : reste le numérateur.
    assert_eq!(typed("a/b «⌫⌫"), r#""a""#);
    assert_eq!(typed("x^2 «⌫⌫"), r#""x""#);
    assert_eq!(typed("x_i^2 «⌫⌫"), r#"sSub(e("x") sub("i"))"#);
    assert_eq!(
        typed("\\sqrt (3&x) «««⌫⌫"),
        r#"rad{degHide=1}(deg() e("x"))"#
    );
    // Tout est vide : la structure part.
    assert_eq!(typed("\\sqrt  ⌫"), "");
    // Au début d'un dénominateur rempli, le curseur remonte au numérateur.
    let mut e = type_keys("a/bc ««");
    more(&mut e, "«⌫");
    assert!(e.selection().focus.math.is_some());
}

#[test]
fn enter_and_tab_in_matrices_and_systems() {
    let mut e = type_keys("");
    let two = gallery::structures()
        .into_iter()
        .find(|s| s.category == "Matrice" && s.label == "2 × 2")
        .unwrap();
    insert(&mut e, &two.seq).unwrap();
    more(&mut e, "a⇥b⇥c⇥d");
    assert_eq!(tree(&root(&e)), r#"m(mr(e("a") e("b")) mr(e("c") e("d")))"#);
    more(&mut e, "⇥e⇤");
    assert_eq!(
        tree(&root(&e)),
        r#"m(mr(e("a") e("b")) mr(e("c") e("d")) mr(e("e") e()))"#
    );
    more(&mut e, "⏎f");
    assert_eq!(e.selection().focus.math.clone().unwrap().path[0].arg, 5);

    let mut e = type_keys("\\cases (x+y=1) ");
    more(&mut e, "««");
    assert_eq!(
        tree(&root(&e)),
        r#"d{begChr={,endChr=}(e(eqArr(e("x+y=1"))))"#
    );
    more(&mut e, "⏎x-y=2");
    assert_eq!(
        tree(&root(&e)),
        r#"d{begChr={,endChr=}(e(eqArr(e("x+y=1") e("x-y=2"))))"#
    );
}

#[test]
fn enter_splits_a_system_line_and_backspace_joins_it() {
    let mut e = type_keys("\\eqarray (ab) ««");
    more(&mut e, "⏎");
    assert_eq!(tree(&root(&e)), r#"eqArr(e("a") e("b"))"#);
    more(&mut e, "⌫");
    assert_eq!(tree(&root(&e)), r#"eqArr(e("ab"))"#);
}

#[test]
fn ampersand_and_at_grow_a_built_matrix() {
    let mut e = type_keys("\\matrix (a) ««");
    more(&mut e, "&b@c&d");
    assert_eq!(tree(&root(&e)), r#"m(mr(e("a") e("b")) mr(e("c") e("d")))"#);
}

#[test]
fn enter_outside_a_table_is_left_to_the_application() {
    let mut e = type_keys("x+1");
    assert!(!press(&mut e, Key::Enter));
    assert!(!press(&mut e, Key::Backspace));
    assert!(press(&mut e, Key::Home));
    assert_eq!(e.selection().focus.math, Some(MathPos::root(0)));
}

#[test]
fn enter_and_tab_sent_as_text_also_work() {
    let mut e = type_keys("\\matrix (a&b) «««");
    e.type_text("\t").unwrap();
    e.type_text("\n").unwrap();
    e.type_text("z").unwrap();
    assert!(
        tree(&root(&e)).contains(r#"mr(e() e("z"))"#),
        "{}",
        tree(&root(&e))
    );
}

#[test]
fn professional_and_linear_through_the_registry() {
    let registry = Registry;
    let mut e = type_keys("x=(-b)/2a ");
    let built = tree(&root(&e));
    let run = |e: &mut cahier_core::Editor, id: &str| {
        let r = registry.run(e, id, &serde_json::json!({})).unwrap();
        assert!(matches!(r, Effect::Done(_)));
    };
    run(&mut e, "equation.linear");
    assert_eq!(tree(&root(&e)), r#""x=(-b)/2a""#);
    run(&mut e, "equation.professional");
    assert_eq!(tree(&root(&e)), built);
}

#[test]
fn normal_text_toggles_on_a_selection() {
    let mut e = type_keys("abc");
    assert!(!toggle_normal_text(&mut e));
    let p = e.selection().focus.clone();
    let mut from = p.clone();
    from.math = Some(MathPos::root(0));
    e.set_selection(cahier_core::Selection {
        anchor: from,
        focus: p,
    });
    assert!(toggle_normal_text(&mut e));
    assert_eq!(tree(&root(&e)), r#"r[nor]"abc""#);
    assert!(toggle_normal_text(&mut e));
    assert_eq!(tree(&root(&e)), r#""abc""#);
}

#[test]
fn every_ribbon_structure_can_be_inserted_filled_and_drawn() {
    let font = MathFont::system();
    for s in gallery::structures() {
        let mut e = type_keys("");
        insert(&mut e, &s.seq).unwrap();
        let inside = e.selection().focus.math.clone().unwrap();
        assert!(!inside.path.is_empty(), "{} {}", s.category, s.label);
        let empty = layout(&font, &root(&e), 11.0, true);
        assert!(!empty.placeholders.is_empty(), "{}", s.label);
        e.type_text("x").unwrap();
        assert!(tree(&root(&e)).contains('x'));
    }
}

#[test]
fn a_structure_wraps_the_selection() {
    let mut e = type_keys("x+1");
    let p = e.selection().focus.clone();
    let mut from = p.clone();
    from.math = Some(MathPos::root(0));
    e.set_selection(cahier_core::Selection {
        anchor: from,
        focus: p,
    });
    let frac = &gallery::structures()[0];
    insert(&mut e, &frac.seq).unwrap();
    assert_eq!(tree(&root(&e)), r#"f(num("x+1") den())"#);
}

fn equations() -> Vec<Seq> {
    include_str!("saisie.txt")
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(keys, _)| root(&type_keys(keys)))
        .collect()
}

#[test]
fn every_cursor_position_has_a_place() {
    let font = MathFont::system();
    for m in equations() {
        let bx = layout(&font, &m, 11.0, true);
        let mut p = Some(MathPos::root(0));
        let mut i = 0;
        while let Some(pos) = p {
            let stop = &bx.stops[i];
            assert_eq!(stop.pos, pos);
            assert!(stop.x.is_finite() && stop.bottom > stop.top);
            assert!(
                stop.x >= -1.0 && stop.x <= bx.width + 3.0,
                "{} {pos:?} x={} largeur={}",
                tree(&m),
                stop.x,
                bx.width
            );
            p = pos.next(&m);
            i += 1;
        }
        assert_eq!(bx.stops.len(), i);
        assert!(bx.items.iter().all(|x| match x {
            Item::Glyph { x, y, .. } | Item::Emoji { x, y, .. } => x.is_finite() && y.is_finite(),
            Item::Rule(r) => r.w >= 0.0 && r.h >= 0.0,
            Item::Paint(_) => true,
        }));
    }
}

#[test]
fn arrows_go_up_and_down_and_clicks_land_in_the_right_part() {
    let font = MathFont::system();
    let m = parse_linear("1+(a+b)/(c+d)");
    let bx = layout(&font, &m, 11.0, true);
    let num = bx
        .stops
        .iter()
        .find(|s| s.pos.path.len() == 1 && s.pos.path[0].arg == 0)
        .unwrap();
    let den = bx.vertical(&num.pos, true).unwrap();
    assert_eq!(den.path[0].arg, 1);
    assert_eq!(bx.vertical(&den, false).unwrap().path[0].arg, 0);
    assert!(bx.vertical(&den, true).is_none());
    assert!(bx.vertical(&MathPos::root(0), true).is_none());
    // Un clic sur chaque trait revient à la même place à l'écran.
    for s in &bx.stops {
        let hit = bx.hit(s.x, (s.top + s.bottom) / 2.0);
        let got = bx.caret(&hit).unwrap();
        assert!((got.x - s.x).abs() < 1.5, "{:?} -> {hit:?}", s.pos);
    }
    let upper = bx.hit(num.x, num.top + 1.0);
    assert_eq!(upper.path[0].arg, 0);

    let m = parse_linear("■(a&b@c&d)");
    let bx = layout(&font, &m, 11.0, true);
    let first = bx.stops.iter().find(|s| s.pos.path.len() == 1).unwrap();
    assert_eq!(bx.vertical(&first.pos, true).unwrap().path[0].arg, 2);
}

#[test]
fn selection_covers_what_is_selected() {
    let font = MathFont::system();
    let m = parse_linear("ab+c/d");
    let bx = layout(&font, &m, 11.0, true);
    let r = bx.selection(&MathPos::root(0), &MathPos::root(2));
    assert_eq!(r.len(), 1);
    assert!(r[0].w > 5.0 && r[0].h > 5.0);
    // D'un argument à la suite : la fraction entière.
    let inside = bx.stops.iter().find(|s| !s.pos.path.is_empty()).unwrap();
    let whole = bx.selection(&MathPos::root(0), &inside.pos);
    assert!(whole[0].w > bx.width - 1.0);
}

#[test]
fn autocorrect_covers_word_and_extensions_change_nothing() {
    assert_eq!(cahier_math::autocorrect().len(), 780);
    assert_eq!(cahier_math::functions().len(), 55);
    for name in ["\\bmatrix", "\\vmatrix", "\\Bmatrix", "\\choose", "\\over"] {
        assert!(!cahier_math::autocorrect().contains_key(name));
        assert!(cahier_math::replacement(name).is_some());
    }
    // Chaque nom de Word frappé suivi d'une espace donne sa valeur.
    let failures: Vec<&String> = cahier_math::autocorrect()
        .iter()
        .filter(|(name, value)| {
            let single = value.chars().count() == 1;
            let plain = value.chars().all(|c| c.is_alphabetic());
            if !(single && plain && name.starts_with('\\') && name.len() > 2) {
                return false;
            }
            let got = root(&type_keys(&format!("{name} ")));
            got.plain().trim_end() != **value && !tree(&got).contains("double-struck")
        })
        .map(|(n, _)| n)
        .collect();
    assert!(failures.is_empty(), "{failures:?}");
}
