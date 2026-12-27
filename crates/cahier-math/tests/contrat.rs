use cahier_core::{BlockKind, template};
use cahier_math::{Item, MathFont, layout};

#[test]
fn sample_formula_is_laid_out() {
    let doc = template::sample();
    let m = doc
        .leaves()
        .iter()
        .find_map(|b| match &b.kind {
            BlockKind::Math { m, .. } => Some(m.clone()),
            _ => None,
        })
        .unwrap();
    for font in [MathFont::system(), MathFont::stix()] {
        let bx = layout(&font, &m, 11.0, true);
        assert!(bx.width > 40.0 && bx.ascent > 8.0 && bx.descent > 5.0);
        assert!(bx.items.iter().any(|i| matches!(i, Item::Rule(_))));
        assert_eq!(bx.hit(-10.0, 0.0).offset, 0);
        assert_eq!(bx.hit(1000.0, 0.0).offset, m.len());
    }
}

#[test]
fn an_over_wide_equation_breaks_into_lines() {
    let m = cahier_core::Seq(vec![cahier_core::MathItem::Run {
        text: "a+b+c+d=e+f+g+h".into(),
        marks: Default::default(),
    }]);
    let font = MathFont::stix();
    let wide = layout(&font, &m, 11.0, true);
    let narrow = cahier_math::layout_within(&font, &m, 11.0, true, wide.width / 2.0);
    assert!(narrow.width <= wide.width / 2.0 + 1.0);
    assert!(narrow.descent > wide.descent + 11.0);
}
