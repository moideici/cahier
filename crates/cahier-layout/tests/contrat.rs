use cahier_core::{charter, template};
use cahier_layout::{LayoutEngine, Options, render};

#[test]
fn charter_fonts_are_available() {
    let mut cx = cahier_layout::fonts::context();
    for name in [charter::SANS, charter::HEADING, charter::MONO] {
        assert!(cx.collection.family_id(name).is_some(), "{name}");
    }
}

#[test]
fn pages_have_the_template_size() {
    let layout = LayoutEngine::default().layout(&template::sample(), &Options::default());
    let pix = render::page(&layout.pages[0], 96.0 / 72.0);
    assert_eq!((pix.width(), pix.height()), (794, 1123));
}
