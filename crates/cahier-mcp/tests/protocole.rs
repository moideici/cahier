//! Parle le protocole MCP au binaire, par stdio. Dossier et données sont ceux de l'essai.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use cahier_core::{Editor, format, template};
use cahier_mcp::live;
use serde_json::{Value, json};

struct Client {
    child: Child,
    input: ChildStdin,
    lines: Receiver<String>,
    next: u64,
}

impl Drop for Client {
    fn drop(&mut self) {
        // Le seul processus lancé par l'essai.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Client {
    fn start(data: &Path, folder: &Path) -> Client {
        let mut child = Command::new(env!("CARGO_BIN_EXE_cahier-mcp"))
            .arg("--dossier")
            .arg(folder)
            .env("CAHIER_DATA_DIR", data)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("lancement");
        let input = child.stdin.take().expect("stdin");
        let output = child.stdout.take().expect("stdout");
        let (send, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                let Ok(line) = line else { break };
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let mut c = Client {
            child,
            input,
            lines,
            next: 0,
        };
        let init = c.rpc(
            "initialize",
            json!({"protocolVersion": "2025-11-25", "capabilities": {},
                "clientInfo": {"name": "essai", "version": "1"}}),
        );
        assert_eq!(init["result"]["serverInfo"]["name"], "cahier", "{init}");
        c.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        c
    }

    fn send(&mut self, message: Value) {
        writeln!(self.input, "{message}").expect("écriture");
        self.input.flush().expect("envoi");
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let line = self
                .lines
                .recv_timeout(Duration::from_secs(120))
                .expect("réponse");
            let v: Value = serde_json::from_str(&line).expect("JSON");
            if v["id"] == id {
                return v;
            }
        }
    }

    /// `Ok` : le JSON du résultat ; `Err` : l'erreur de l'outil.
    fn tool(&mut self, name: &str, arguments: Value) -> Result<Value, Value> {
        let r = self.rpc("tools/call", json!({"name": name, "arguments": arguments}));
        let result = &r["result"];
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{r}"));
        let value: Value = serde_json::from_str(text).expect("JSON de l’outil");
        if result["isError"] == true {
            Err(value)
        } else {
            Ok(value)
        }
    }

    fn image(&mut self, name: &str, arguments: Value) -> Vec<u8> {
        let r = self.rpc("tools/call", json!({"name": name, "arguments": arguments}));
        assert_eq!(r["result"]["content"][1]["mimeType"], "image/png", "{r}");
        let data = r["result"]["content"][1]["data"].as_str().expect("image");
        cahier_core::base64::decode(data).expect("base64")
    }
}

fn dirs(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("mcp-{name}"));
    let _ = std::fs::remove_dir_all(&root);
    let (data, folder) = (root.join("donnees"), root.join("cours"));
    std::fs::create_dir_all(&folder).expect("dossier");
    std::fs::create_dir_all(&data).expect("dossier");
    (root, data, folder)
}

fn edit(doc: &str, batch: &str, ops: Value) -> Value {
    json!({"doc": doc, "batch_id": batch, "label": "essai", "ops": ops})
}

#[test]
fn a_whole_lesson_on_files() {
    let (root, data, folder) = dirs("fichiers");
    let mut c = Client::start(&data, &folder);
    let tools = c.rpc("tools/list", json!({}));
    assert_eq!(tools["result"]["tools"].as_array().map(Vec::len), Some(8));

    let made = c
        .tool(
            "documents",
            json!({"action": "create", "title": "Vecteurs"}),
        )
        .expect("création");
    let doc = made["doc"].as_str().expect("doc").to_string();
    let file = PathBuf::from(made["path"].as_str().expect("chemin"));
    // Le chemin rendu se redonne tel quel.
    c.tool("read", json!({"doc": file})).expect("par le chemin");

    let ops = json!([
        {"op": "insert", "at": "end", "blocks": [
            {"type": "heading", "level": 1, "text": "Vecteurs"},
            {"type": "paragraph", "text": "La relation de **Chasles** : $(AB)\\vec$ et le prix \\$2."},
            {"type": "callout", "kind": "definition", "text": "Un vecteur a une norme $\\sqrt(x^2+y^2)$."},
            {"type": "math", "math": "\\sum_(k=1)^n▒k=(n(n+1))/2"},
            {"type": "list", "kind": "bullet", "items": ["direction", "sens"]},
            {"type": "table", "rows": [["x", "y"], ["1", "2"]]},
        ]},
        {"op": "page.set", "footer": "Exemple inventé", "margins": "course"},
    ]);
    let r = c
        .tool("edit", edit(&doc, "lot1", ops.clone()))
        .expect("lot");
    assert_eq!(r["applied"], true, "{r}");
    let again = c.tool("edit", edit(&doc, "lot1", ops)).expect("rejeu");
    assert_eq!(again["replayed"], true);

    let read = c
        .tool("read", json!({"doc": doc, "view": "content"}))
        .expect("lecture");
    let blocks = read["blocks"].as_array().expect("blocs").clone();
    assert!(blocks.iter().any(|b| b["type"] == "math"), "{read}");
    let text = blocks
        .iter()
        .find(|b| b["text"].as_str().is_some_and(|t| t.contains("Chasles")))
        .expect("paragraphe");
    let (id, rev) = (text["id"].as_str().expect("id"), text["rev"].clone());

    // Tout ou rien : la seconde opération échoue, la première n'est pas gardée.
    let before = std::fs::read(&file).expect("lecture");
    let error = c
        .tool(
            "edit",
            edit(&doc, "lot2", json!([
                {"op": "text.replace", "block": id, "find": "relation", "text": "règle"},
                {"op": "insert", "at": "end", "blocks": [{"type": "math", "math": "\\inconnu"}]},
            ])),
        )
        .expect_err("refus");
    assert_eq!(error["code"], "math_error", "{error}");
    assert_eq!(error["op_index"], 1);
    assert_eq!(std::fs::read(&file).expect("lecture"), before);

    c.tool(
        "edit",
        edit(&doc, "lot3", json!([
            {"op": "text.format", "block": id, "find": "Chasles", "set": {"italic": true}},
            {"op": "text.replace", "block": id, "find": "relation", "text": "règle", "if_rev": rev},
            {"op": "command", "id": "format.bold", "at": {"block": id, "find": "règle"}},
        ])),
    )
    .expect("retouches");
    let stale = c
        .tool(
            "edit",
            edit(
                &doc,
                "lot4",
                json!([{"op": "replace", "block": id, "if_rev": rev,
                "with": [{"type": "paragraph", "text": "autre"}]}]),
            ),
        )
        .expect_err("révision périmée");
    assert_eq!(stale["code"], "conflict", "{stale}");

    c.tool("history", json!({"doc": doc, "action": "undo"}))
        .expect("annulation");
    assert_eq!(std::fs::read(&file).expect("lecture"), before);

    let png = c.image("render", json!({"doc": doc, "page": 1}));
    assert!(png.starts_with(b"\x89PNG"));
    std::fs::write(root.join("page1.png"), png).expect("capture");
    let pdf = c
        .tool("export", json!({"doc": doc, "format": "pdf"}))
        .expect("PDF");
    assert!(pdf["bytes"].as_u64() > Some(1000));
    c.tool("export", json!({"doc": doc, "format": "pdf"}))
        .expect_err("pas d’écrasement sans overwrite");

    // Hors des dossiers autorisés.
    let outside = root.join("dehors.dpr");
    format::save(&template::blank(), &outside).expect("écriture");
    for path in [
        outside.to_string_lossy().into_owned(),
        format!("{}/../dehors.dpr", folder.display()),
        r"\\serveur\partage\a.dpr".into(),
    ] {
        let e = c
            .tool("read", json!({"doc": path}))
            .expect_err("chemin refusé");
        assert_eq!(e["code"], "forbidden", "{e}");
    }
    let e = c
        .tool(
            "edit",
            edit(
                &doc,
                "lot5",
                json!([{"op": "command", "id": "file.save_as"}]),
            ),
        )
        .expect_err("commande réservée");
    assert_eq!(e["code"], "forbidden", "{e}");

    let check = c
        .tool(
            "math",
            json!({"action": "check", "expressions": ["a/b", "\\nimporte"]}),
        )
        .expect("maths");
    assert_eq!(check["results"][0]["ok"], true);
    assert_eq!(check["results"][1]["ok"], false);
    for kind in [
        "ops",
        "blocks",
        "commands",
        "templates",
        "styles",
        "shortcuts",
    ] {
        c.tool("catalog", json!({"kind": kind})).expect(kind);
    }
    c.tool(
        "documents",
        json!({"action": "save_template", "doc": doc, "title": "Mon modèle"}),
    )
    .expect("modèle");
    c.tool(
        "documents",
        json!({"action": "create", "title": "Copie", "template": "Mon modèle"}),
    )
    .expect("depuis le modèle");
    let list = c
        .tool("documents", json!({"action": "list"}))
        .expect("liste");
    assert_eq!(list["total"], 2, "{list}");
}

/// Une « application » tenue par l'essai : le même canal et la même session que Cahier.
#[test]
fn live_document_keeps_cursor_and_undo() {
    let (_, data, folder) = dirs("direct");
    let path = folder.join("ouvert.dpr");
    format::save(&template::blank(), &path).expect("écriture");

    let (send, jobs) = channel::<live::Job>();
    // SAFETY : avant tout autre fil qui lirait cette variable dans ce test ; l'autre essai ne la
    // lit pas (il la donne à son processus).
    unsafe { std::env::set_var("CAHIER_DATA_DIR", &data) };
    live::serve(move |job| {
        let _ = send.send(job);
    })
    .expect("canal");
    let mut editor = Editor::new(format::open(&path).expect("ouverture"));
    editor.set_math_assist(Box::new(cahier_math::Assist));
    editor.type_text("Ma frappe").expect("frappe");
    let caret = editor.selection().clone();
    // L'assistant parle depuis un autre fil ; l'essai tient l'application.
    let file = path.clone();
    let assistant = std::thread::spawn(move || {
        let path = file;
        let mut c = Client::start(&data, &folder);
        let list = c
            .tool("documents", json!({"action": "list"}))
            .expect("liste");
        assert_eq!(list["documents"][0]["open_in_app"], true, "{list}");
        let doc = list["documents"][0]["doc"]
            .as_str()
            .expect("doc")
            .to_string();
        let read = c
            .tool("read", json!({"doc": doc, "view": "content"}))
            .expect("lecture");
        assert_eq!(
            read["blocks"][0]["text"], "Ma frappe",
            "lu à l’écran, pas sur le disque"
        );
        let block = read["blocks"][0]["id"].as_str().expect("id").to_string();
        let ops = json!([
            {"op": "insert", "at": {"before": block}, "blocks": [{"type": "heading", "level": 1, "text": "Titre"}]},
            {"op": "text.insert", "block": block, "text": "Ici : ", "before": "Ma"},
        ]);
        let busy = c
            .tool("edit", edit(&doc, "a", ops.clone()))
            .expect_err("elle écrit");
        assert_eq!(busy["code"], "busy", "{busy}");
        let r = c.tool("edit", edit(&doc, "a", ops)).expect("lot");
        assert_eq!(r["live"], true, "{r}");
        let disk = format::open(&path).expect("ouverture");
        assert_eq!(disk.leaves().len(), 1, "rien n’est écrit sur le disque");

        let history = c
            .tool("history", json!({"doc": doc, "action": "list"}))
            .expect("historique");
        assert_eq!(history["entries"][0]["undoable"], true, "{history}");
    });
    let mut session = live::Session::default();
    let mut typing = true;
    while !assistant.is_finished() {
        let Ok(job) = jobs.recv_timeout(Duration::from_millis(50)) else {
            continue;
        };
        job.run(|request| {
            let protected = if typing {
                vec![caret.focus.block.clone()]
            } else {
                Vec::new()
            };
            let answer = session.handle(&mut editor, Some(&path), &protected, request);
            // Après le premier refus, elle s'arrête d'écrire.
            if answer["error"]["code"] == "busy" {
                typing = false;
            }
            answer
        });
    }
    assistant.join().expect("assistant");
    // Le curseur suit son texte : « Ici : » est passé devant.
    assert_eq!(editor.selection().focus.block, caret.focus.block);
    assert_eq!(editor.selection().focus.offset, caret.focus.offset + 6);
    // Un seul Ctrl+Z retire tout le lot, et garde sa frappe.
    assert!(editor.undo());
    assert_eq!(editor.doc.leaves().len(), 1);
    let text: String = editor
        .doc
        .leaves()
        .iter()
        .filter_map(|b| b.content())
        .map(|c| cahier_core::inline::plain(c))
        .collect();
    assert_eq!(text, "Ma frappe");
}

#[test]
fn every_other_operation() {
    let (_, data, folder) = dirs("operations");
    // Un PNG d'un pixel.
    let png = cahier_core::base64::decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")
        .expect("image");
    std::fs::write(folder.join("point.png"), png).expect("image");
    let mut c = Client::start(&data, &folder);
    let made = c
        .tool(
            "documents",
            json!({"action": "create", "title": "Essai", "template": "lesson"}),
        )
        .expect("création");
    let doc = made["doc"].as_str().expect("doc").to_string();
    c.tool(
        "edit",
        edit(
            &doc,
            "a",
            json!([{"op": "insert", "at": "end", "blocks": [
                {"type": "section", "number": "01", "text": "Partie"},
                {"type": "paragraph", "text": "un deux un, $x^2$"},
                {"type": "table", "rows": [["a", "b"]]},
                {"type": "image", "path": folder.join("point.png"), "width": 40},
                {"type": "code", "text": "print(1)"},
                {"type": "page_break"},
                {"type": "toc"},
                {"type": "lesson_header", "subject": "Matière", "date": "01 / 01"},
            ]}]),
        ),
    )
    .expect("insertion");
    let read = c
        .tool(
            "read",
            json!({"doc": doc, "view": "content", "max_tokens": 20000}),
        )
        .expect("lecture");
    let blocks = read["blocks"].as_array().expect("blocs");
    let find = |key: &str, value: &str| {
        blocks
            .iter()
            .find(|b| b[key].as_str().is_some_and(|t| t.starts_with(value)))
            .unwrap_or_else(|| panic!("{value} : {read}"))
            .clone()
    };
    let text = find("text", "un deux");
    let id = text["id"].clone();
    let table = find("type", "table")["id"].clone();
    let ambiguous = c
        .tool(
            "edit",
            edit(
                &doc,
                "b",
                json!([{"op": "text.replace", "block": id, "find": "un", "text": "1"}]),
            ),
        )
        .expect_err("deux fois");
    assert_eq!(ambiguous["code"], "anchor_ambiguous");
    c.tool("edit", edit(&doc, "c", json!([
        {"op": "math.set", "block": id, "if_rev": text["rev"], "math": "y^3"},
        {"op": "text.format", "block": id, "find": "deux", "set": {"color": "#C13D68", "bold": true}},
        {"op": "text.find_replace", "find": "deux", "replace": "trois"},
        {"op": "block.set", "blocks": [id], "list": "number", "align": "center"},
        {"op": "table", "block": table, "do": "insert_row", "row": 0},
        {"op": "table", "block": table, "do": "set_cells", "cells": [{"row": 1, "col": 1, "text": "d"}]},
        {"op": "table", "block": table, "do": "insert_col"},
        {"op": "comment", "do": "add", "block": id, "find": "trois", "text": "à revoir"},
        {"op": "move", "blocks": [table], "at": {"before": id}},
        {"op": "delete", "blocks": [find("type", "code")["id"]]},
        {"op": "meta.set", "title": "Renommé"},
        {"op": "page.set", "header": "Haut", "page_numbers": true, "orientation": "portrait", "columns": 1},
    ])))
    .expect("retouches");
    let after = c
        .tool("read", json!({"doc": doc, "blocks": [id]}))
        .expect("lecture");
    assert_eq!(after["blocks"][0]["text"], "un trois un, $y^3$", "{after}");
    let comments = c
        .tool("read", json!({"doc": doc, "view": "comments"}))
        .expect("commentaires");
    assert_eq!(comments["comments"][0]["quote"], "trois", "{comments}");
    for view in ["outline", "styles", "selection"] {
        c.tool("read", json!({"doc": doc, "view": view}))
            .expect(view);
    }
    c.tool(
        "read",
        json!({"doc": doc, "view": "search", "query": "trois"}),
    )
    .expect("recherche");
    let history = |c: &mut Client, action: &str| {
        c.tool(
            "history",
            json!({"doc": doc, "action": action, "checkpoint": "p"}),
        )
    };
    history(&mut c, "checkpoint").expect("point");
    history(&mut c, "undo").expect("annuler");
    history(&mut c, "redo").expect("rétablir");
    history(&mut c, "undo").expect("annuler");
    history(&mut c, "restore").expect("reprise");
    history(&mut c, "list").expect("liste");
    c.tool(
        "documents",
        json!({"action": "rename", "doc": doc, "title": "Autre"}),
    )
    .expect("titre");
    let copy = c
        .tool("documents", json!({"action": "duplicate", "doc": doc}))
        .expect("copie");
    assert_ne!(copy["doc"], doc.as_str());
    c.image(
        "math",
        json!({"action": "render", "expressions": ["\\int_0^1▒x dx"]}),
    );
    c.image("render", json!({"doc": doc, "block": table}));
    let symbols = c
        .tool(
            "math",
            json!({"action": "search_symbols", "query": "alpha"}),
        )
        .expect("symboles");
    assert_eq!(symbols["symbols"][0]["char"], "α", "{symbols}");
}
