//! Le branchement du MCP sur l'application, sans fenêtre.

use cahier_app::{App, InputEvent};
use cahier_mcp::live::Session;
use serde_json::json;

#[test]
fn a_batch_lands_while_she_types_and_ctrl_z_removes_it() {
    let dir = std::env::temp_dir().join(cahier_core::id::new('t'));
    let mut app = App::blank(dir.clone());
    app.handle(&InputEvent::Text {
        text: "Bonjour".into(),
    })
    .expect("frappe");
    let block = app.editor.selection().focus.block.clone();
    let doc = app.editor.doc.manifest.id.clone();
    let mut session = Session::default();
    let request = json!({"cmd": "apply", "doc": doc, "batch_id": "a", "ops": [
        {"op": "insert", "at": "end", "blocks": [{"type": "paragraph", "text": "Ajout"}]},
    ]});
    let answer = app.mcp(&mut session, &request, true);
    assert_eq!(answer["applied"], true, "{answer}");
    assert_eq!(app.editor.selection().focus.block, block);
    assert_eq!(app.editor.selection().focus.offset, 7);
    let blocked = json!({"cmd": "apply", "doc": doc, "batch_id": "b", "ops": [
        {"op": "text.insert", "block": block, "text": "!"},
    ]});
    assert_eq!(
        app.mcp(&mut session, &blocked, true)["error"]["code"],
        "busy"
    );
    app.command("edit.undo", &json!({})).expect("annulation");
    assert_eq!(app.editor.doc.leaves().len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}
