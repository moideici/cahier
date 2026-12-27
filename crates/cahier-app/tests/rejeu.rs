use cahier_app::{App, InputEvent};

#[test]
fn events_reach_the_document() {
    let events: Vec<InputEvent> = serde_json::from_str(
        r#"[{"type":"text","text":"Bonjour"},{"type":"command","id":"format.bold"},
            {"type":"resize","width":800,"height":600,"scale":1.5}]"#,
    )
    .unwrap();
    let dir = std::env::temp_dir().join(cahier_core::id::new('t'));
    let mut app = App::blank(dir.clone());
    for e in &events {
        app.handle(e).unwrap();
    }
    assert_eq!(
        app.editor.doc.leaves()[0].content().map(|c| c.len()),
        Some(1)
    );
    // La fenêtre entière, à 150 %.
    assert_eq!(app.render().width(), 1200);
    let _ = std::fs::remove_dir_all(dir);
}
