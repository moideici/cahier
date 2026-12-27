//! Un lot de modifications : tout ou rien, un seul pas d'annulation, curseur préservé.

use std::sync::Arc;

use cahier_core::command::{Effect, Registry};
use cahier_core::format::{self, block_revision};
use cahier_core::inline::{self, Inline};
use cahier_core::model::{Block, BlockKind, Cell, Document, ListRef, Marks, Row};
use cahier_core::position::{BlockPath, block_len};
use cahier_core::{CommandError, Editor, Pos, Selection, template};
use serde_json::{Value, json};

use crate::{Error, Result, linear, view};

pub const MAX_OPS: usize = 200;

/// Les opérations et leur forme, pour `catalog`.
pub const OPS: &[(&str, &str)] = &[
    (
        "insert",
        r#"{"op":"insert","at":"end"|"start"|{"after":id}|{"before":id},"blocks":[bloc]}"#,
    ),
    (
        "replace",
        r#"{"op":"replace","block":id,"if_rev":rev,"with":[bloc]}"#,
    ),
    ("delete", r#"{"op":"delete","blocks":[id]}"#),
    ("move", r#"{"op":"move","blocks":[id],"at":{"after":id}}"#),
    (
        "text.replace",
        r#"{"op":"text.replace","block":id,"find":"…","occurrence":1,"text":"…"}"#,
    ),
    (
        "text.insert",
        r#"{"op":"text.insert","block":id,"text":"…","after":"…"|"before":"…"}"#,
    ),
    (
        "text.format",
        r##"{"op":"text.format","block":id,"find":"…","set":{"bold":true,"italic":false,"underline":true,"strike":true,"color":"@ink"|"#RRGGBB","highlight":"#FFFF00","font":"…","size":12}}"##,
    ),
    (
        "text.find_replace",
        r#"{"op":"text.find_replace","find":"…","replace":"…","match_case":false,"whole_word":false}"#,
    ),
    (
        "block.set",
        r#"{"op":"block.set","blocks":[id],"style":"heading2","align":"center","list":"bullet"|"number"|"letter"|"none"}"#,
    ),
    (
        "math.set",
        r#"{"op":"math.set","block":id,"if_rev":rev,"math":"x=(−b±\\sqrt(b^2-4ac))/2a","index":0}"#,
    ),
    (
        "table",
        r#"{"op":"table","block":id,"do":"insert_row"|"delete_row"|"insert_col"|"delete_col"|"merge_right"|"header_row"|"set_cells","row":0,"col":0,"cells":[{"row":0,"col":0,"text":"…"}]}"#,
    ),
    (
        "page.set",
        r#"{"op":"page.set","size":"A4","orientation":"portrait","margins":"course"|"normal"|"narrow","columns":2,"header":"texte","footer":"texte","page_numbers":true}"#,
    ),
    ("meta.set", r#"{"op":"meta.set","title":"…"}"#),
    (
        "comment",
        r#"{"op":"comment","do":"add"|"delete","block":id,"find":"…","text":"…","id":c}"#,
    ),
    (
        "command",
        r#"{"op":"command","id":"format.bold","params":{},"at":{"block":id,"find":"…"}}"#,
    ),
];

/// Les blocs qu'on peut insérer, pour `catalog`.
pub const BLOCKS: &[(&str, &str)] = &[
    (
        "paragraph",
        r#"{"type":"paragraph","text":"Texte, **gras**, équation $a^2+b^2$","style":"bodyText"}"#,
    ),
    ("heading", r#"{"type":"heading","level":1,"text":"Titre"}"#),
    (
        "section",
        r#"{"type":"section","number":"01","text":"Titre de partie numérotée"}"#,
    ),
    (
        "math",
        r#"{"type":"math","math":"\\sum_(k=1)^n▒k=(n(n+1))/2"}"#,
    ),
    (
        "callout",
        r#"{"type":"callout","kind":"definition"|"formula"|"warning"|"exercise"|"solution"|"quote","title":"Définition","text":"…"}"#,
    ),
    (
        "list",
        r#"{"type":"list","kind":"bullet"|"number"|"letter","items":["…","…"]}"#,
    ),
    (
        "table",
        r#"{"type":"table","header":true,"rows":[["a","b"],["c","d"]]}"#,
    ),
    (
        "lesson_header",
        r#"{"type":"lesson_header","subject":"Mathématiques — Vecteurs","date":"14 / 09"}"#,
    ),
    (
        "image",
        r#"{"type":"image","path":"chemin absolu dans un dossier autorisé","alt":"…","width":300}"#,
    ),
    ("code", r#"{"type":"code","language":"python","text":"…"}"#),
    ("page_break", r#"{"type":"page_break"}"#),
    ("toc", r#"{"type":"toc","levels":3}"#),
];

fn str_of<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .ok_or_else(|| Error::new("invalid_op", format!("« {key} » manque (texte)")))
}

fn list_of<'a>(v: &'a Value, key: &str) -> Result<&'a Vec<Value>> {
    v[key]
        .as_array()
        .ok_or_else(|| Error::new("invalid_op", format!("« {key} » manque (liste)")))
}

/// `**gras**`, `$équation$`, `\$` pour le signe dollar.
fn rich(text: &str, base: &Marks, latex: bool) -> Result<Vec<Inline>> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut run = String::new();
    let mut bold = false;
    let mut i = 0;
    let flush = |run: &mut String, bold: bool, out: &mut Vec<Inline>| {
        if !run.is_empty() {
            let mut marks = base.clone();
            if bold {
                marks.b = Some(true);
            }
            out.push(Inline::styled(std::mem::take(run), marks));
        }
    };
    while i < chars.len() {
        match chars[i] {
            '\\' if chars.get(i + 1) == Some(&'$') => {
                run.push('$');
                i += 2;
            }
            '*' if chars.get(i + 1) == Some(&'*') => {
                flush(&mut run, bold, &mut out);
                bold = !bold;
                i += 2;
            }
            '$' => {
                let end = (i + 1..chars.len())
                    .find(|&j| chars[j] == '$' && chars[j - 1] != '\\')
                    .ok_or_else(|| Error::new("math_error", "« $ » non refermé"))?;
                flush(&mut run, bold, &mut out);
                let source: String = chars[i + 1..end].iter().collect();
                out.push(Inline::Math {
                    m: linear::parse(&source, latex)?,
                });
                i = end + 1;
            }
            '\n' => {
                flush(&mut run, bold, &mut out);
                out.push(Inline::Break);
                i += 1;
            }
            c => {
                run.push(c);
                i += 1;
            }
        }
    }
    flush(&mut run, bold, &mut out);
    Ok(out)
}

fn paragraph(style: &str, text: &str, latex: bool) -> Result<Block> {
    Ok(Block::paragraph(
        style,
        rich(text, &Marks::default(), latex)?,
    ))
}

/// Un bloc décrit par l'assistant → blocs du document.
fn build(doc: &mut Document, spec: &Value, latex: bool) -> Result<Vec<Block>> {
    let text = || str_of(spec, "text");
    Ok(match str_of(spec, "type")? {
        "paragraph" => {
            let style = spec["style"].as_str().unwrap_or("bodyText");
            let id = doc
                .styles
                .find(style)
                .ok_or_else(|| Error::new("invalid_op", format!("style inconnu : {style}")))?
                .to_string();
            let mut b = paragraph(&id, text()?, latex)?;
            b.list = doc.styles.styles[&id].list.clone().map(|id| ListRef {
                id,
                level: 0,
                restart: None,
            });
            vec![b]
        }
        "heading" => {
            let level = spec["level"].as_u64().unwrap_or(2).clamp(1, 4);
            vec![paragraph(&format!("heading{level}"), text()?, latex)?]
        }
        "section" => vec![template::section_heading(
            spec["number"].as_str().unwrap_or("01"),
            text()?,
        )],
        "math" => vec![Block::new(BlockKind::Math {
            m: linear::parse(str_of(spec, "math")?, latex)?,
            jc: None,
            number: None,
            lin: None,
        })],
        "callout" => {
            let (style, default) = match str_of(spec, "kind")? {
                "definition" => ("definition", "Définition"),
                "formula" => ("formula", "Formule à retenir"),
                "warning" => ("warning", "Attention"),
                "exercise" => ("exercise", "Exercice"),
                "solution" => ("solution", "Correction"),
                "quote" => ("quote", ""),
                k => return Err(format!("encadré inconnu : {k}").into()),
            };
            let title = spec["title"].as_str().unwrap_or(default);
            let body = rich(text()?, &Marks::default(), latex)?;
            if title.is_empty() {
                vec![Block::paragraph(style, body)]
            } else {
                let mut b = template::callout(style, title, "");
                if let Some(c) = b.content_mut() {
                    c.extend(body);
                }
                vec![b]
            }
        }
        "list" => {
            let kind = spec["kind"].as_str().unwrap_or("bullet");
            let style = match kind {
                "bullet" => "listBullet",
                "number" => "listNumber",
                "letter" => "listLetter",
                k => return Err(format!("liste inconnue : {k}").into()),
            };
            list_of(spec, "items")?
                .iter()
                .map(|item| {
                    let item = item.as_str().ok_or("un élément de liste est un texte")?;
                    let mut b = paragraph(style, item, latex)?;
                    b.list = Some(ListRef {
                        id: kind.into(),
                        level: 0,
                        restart: None,
                    });
                    Ok(b)
                })
                .collect::<Result<_>>()?
        }
        "table" => {
            let rows = list_of(spec, "rows")?;
            let cols = rows
                .iter()
                .filter_map(|r| r.as_array().map(Vec::len))
                .max()
                .unwrap_or(0);
            if !(1..=63).contains(&cols) || rows.len() > 200 {
                return Err("tableau de 1 à 200 lignes et 1 à 63 colonnes".into());
            }
            let width = doc.sections[0].page.text_width();
            let header = spec["header"].as_bool().unwrap_or(true);
            let mut out = Vec::new();
            for (r, row) in rows.iter().enumerate() {
                let row = row.as_array().ok_or("une ligne est une liste de textes")?;
                let mut cells = Vec::new();
                for c in 0..cols {
                    let text = row.get(c).and_then(Value::as_str).unwrap_or("");
                    cells.push(Cell {
                        colspan: 1,
                        rowspan: 1,
                        fill: None,
                        borders: None,
                        blocks: vec![paragraph("bodyText", text, latex)?.into()],
                        extra: Default::default(),
                    });
                }
                out.push(Row {
                    header: header && r == 0,
                    cells,
                    extra: Default::default(),
                });
            }
            vec![Block::new(BlockKind::Table {
                cols: vec![(width / cols as f64 * 10.0).floor() / 10.0; cols],
                rows: out,
            })]
        }
        "lesson_header" => vec![template::lesson_header(
            str_of(spec, "subject")?,
            str_of(spec, "date")?,
        )],
        "code" => vec![Block::new(BlockKind::Code {
            language: spec["language"].as_str().unwrap_or("").into(),
            text: text()?.into(),
        })],
        "page_break" => vec![Block::new(BlockKind::Break {
            kind: "page".into(),
        })],
        "toc" => vec![Block::new(BlockKind::Toc {
            levels: spec["levels"].as_u64().unwrap_or(3).clamp(1, 9) as u8,
        })],
        // Le serveur a déjà lu le fichier : ici arrivent `data`, `ext` et les dimensions.
        "image" => {
            let data =
                cahier_core::base64::decode(str_of(spec, "data")?).ok_or("image illisible")?;
            let (w, h) = (
                spec["width"].as_f64().unwrap_or(0.0),
                spec["height"].as_f64().unwrap_or(0.0),
            );
            if !(w > 0.0 && h > 0.0 && w <= 5000.0 && h <= 5000.0) {
                return Err("dimensions d’image invalides".into());
            }
            let k = (doc.sections[0].page.text_width() / w).min(1.0);
            let src = doc.add_media(data, str_of(spec, "ext")?);
            vec![Block::new(BlockKind::Image(cahier_core::model::Image {
                src,
                width: (w * k * 10.0).round() / 10.0,
                height: (h * k * 10.0).round() / 10.0,
                alt: spec["alt"].as_str().map(Into::into),
                ..Default::default()
            }))]
        }
        t => return Err(format!("type de bloc inconnu : {t}").into()),
    })
}

fn build_all(doc: &mut Document, op: &Value, key: &str, latex: bool) -> Result<Vec<Block>> {
    let mut out = Vec::new();
    for spec in list_of(op, key)? {
        out.extend(build(doc, spec, latex)?);
    }
    if out.is_empty() {
        return Err("aucun bloc".into());
    }
    Ok(out)
}

fn path_of(doc: &Document, id: &str) -> Result<BlockPath> {
    doc.path(id).ok_or_else(|| {
        Error::new("not_found", format!("bloc introuvable : {id}")).with("block", id)
    })
}

/// `replace` et `math.set` exigent `if_rev`.
fn need_rev(op: &Value) -> Result<()> {
    match op["if_rev"].as_str() {
        Some(_) => Ok(()),
        None => Err(Error::new("invalid_op", "« if_rev » obligatoire ici")),
    }
}

/// `if_rev` dit « inchangé depuis la lecture » : il se compare à l'état d'avant le lot.
fn check_revs(doc: &Document, ops: &[Value]) -> Result<()> {
    for (i, op) in ops.iter().enumerate() {
        let Some(rev) = op["if_rev"].as_str() else {
            continue;
        };
        let ids = op["block"].as_str().into_iter().chain(
            op["blocks"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        );
        for id in ids {
            path_of(doc, id).map_err(|e| e.with("op_index", i))?;
            let Some(b) = doc.block(id) else { continue };
            if block_revision(b) != rev {
                return Err(Error::new("conflict", "le bloc a changé depuis la lecture")
                    .with("block", id)
                    .with("current", view::block(b))
                    .with("op_index", i));
            }
        }
    }
    Ok(())
}

/// Une liste de blocs ne reste jamais vide.
fn keep_one(list: &mut Vec<Arc<Block>>) {
    if list.is_empty() {
        list.push(Block::paragraph("bodyText", Vec::new()).into());
    }
}

fn insert(doc: &mut Document, at: &Value, blocks: Vec<Block>) -> Result<Vec<String>> {
    let ids = blocks.iter().map(|b| b.id.clone()).collect();
    let blocks = blocks.into_iter().map(Arc::new);
    let is_empty = |b: &Arc<Block>| b.content().is_some_and(Vec::is_empty) && b.list.is_none();
    match at.as_str() {
        Some("start") => {
            doc.sections[0].blocks.splice(0..0, blocks);
        }
        Some("end") => {
            let list = &mut doc
                .sections
                .last_mut()
                .ok_or("document sans section")?
                .blocks;
            // Le paragraphe vide d'un document neuf laisse la place.
            if list.len() == 1 && is_empty(&list[0]) {
                list.clear();
            }
            list.extend(blocks);
        }
        _ => {
            let (id, after) = match (at["after"].as_str(), at["before"].as_str()) {
                (Some(id), None) => (id, true),
                (None, Some(id)) => (id, false),
                _ => return Err("« at » : start, end, {after} ou {before}".into()),
            };
            let path = path_of(doc, id)?;
            let list = doc.list_mut(&path).ok_or("bloc introuvable")?;
            let i = path.index + usize::from(after);
            list.splice(i..i, blocks);
        }
    }
    Ok(ids)
}

fn take(doc: &mut Document, id: &str) -> Result<Arc<Block>> {
    let path = path_of(doc, id)?;
    let list = doc.list_mut(&path).ok_or("bloc introuvable")?;
    Ok(list.remove(path.index))
}

fn fill_empty(doc: &mut Document) {
    for s in &mut doc.sections {
        keep_one(&mut s.blocks);
        for b in &mut s.blocks {
            if let BlockKind::Table { rows, .. } = &mut Arc::make_mut(b).kind {
                for cell in rows.iter_mut().flat_map(|r| &mut r.cells) {
                    keep_one(&mut cell.blocks);
                }
            }
        }
    }
}

/// Positions `from..to` de la `occurrence`-ième apparition de `find`.
fn find(doc: &Document, id: &str, find: &str, occurrence: Option<u64>) -> Result<(usize, usize)> {
    path_of(doc, id)?;
    let content = doc
        .block(id)
        .and_then(Block::content)
        .ok_or_else(|| Error::new("invalid_op", "ce bloc n’a pas de texte").with("block", id))?;
    let hay: Vec<char> = inline::plain(content).chars().collect();
    let needle: Vec<char> = find.chars().collect();
    if needle.is_empty() {
        return Err("« find » vide".into());
    }
    let hits: Vec<usize> = (0..hay.len())
        .filter(|&i| hay[i..].starts_with(&needle))
        .collect();
    let i = match (occurrence, hits.len()) {
        (_, 0) => {
            return Err(Error::new("anchor_not_found", format!("« {find} » absent"))
                .with("block", id)
                .with(
                    "hint",
                    "le texte d’une équation ne se cherche pas : math.set",
                ));
        }
        (None, 1) => hits[0],
        (None, n) => {
            return Err(
                Error::new("anchor_ambiguous", format!("{n} fois « {find} »"))
                    .with("block", id)
                    .with("hint", "préciser occurrence"),
            );
        }
        (Some(o), _) => *hits
            .get((o as usize).saturating_sub(1))
            .ok_or_else(|| Error::new("anchor_not_found", "occurrence absente"))?,
    };
    Ok((i, i + needle.len()))
}

fn anchor<'a>(op: &'a Value, key: &str) -> Option<&'a str> {
    op[key].as_str().or_else(|| op["range"][key].as_str())
}

fn occurrence(op: &Value) -> Option<u64> {
    op["occurrence"]
        .as_u64()
        .or_else(|| op["range"]["occurrence"].as_u64())
}

fn content_mut<'a>(doc: &'a mut Document, id: &str) -> Result<&'a mut Vec<Inline>> {
    doc.block_mut(id)
        .and_then(Block::content_mut)
        .ok_or_else(|| Error::new("invalid_op", "ce bloc n’a pas de texte").with("block", id))
}

fn splice_text(
    doc: &mut Document,
    id: &str,
    from: usize,
    to: usize,
    text: &str,
    latex: bool,
) -> Result<()> {
    let content = content_mut(doc, id)?;
    // Le texte neuf prend la mise en forme de ce qu'il remplace, ou de ce qui précède.
    let marks = inline::marks_at(content, if to > from { from + 1 } else { from });
    let new = rich(text, &marks, latex)?;
    inline::remove(content, from, to);
    inline::insert(content, from, new);
    inline::normalize(content);
    Ok(())
}

fn marks_from(set: &Value) -> Result<Marks> {
    let mut m = Marks::default();
    for (key, v) in set.as_object().ok_or("« set » manque")? {
        let flag = || v.as_bool().ok_or("un booléen est attendu");
        let text = || v.as_str().ok_or("un texte est attendu");
        let color = || -> Result<String> {
            let c = text()?;
            if !format::valid_color(c) {
                return Err(format!("couleur invalide : {c}").into());
            }
            Ok(c.into())
        };
        match key.as_str() {
            "bold" => m.b = Some(flag()?),
            "italic" => m.i = Some(flag()?),
            "underline" => m.u = Some(flag()?.into()),
            "strike" => m.s = Some(flag()?),
            "color" => m.color = Some(color()?),
            "highlight" => m.hl = Some(color()?),
            "font" => {
                let f = text()?;
                if !format::valid_font(f) {
                    return Err("nom de police invalide".into());
                }
                m.font = Some(f.into());
            }
            "size" | "size_pt" => {
                m.size = Some(
                    v.as_f64()
                        .filter(|s| (1.0..=1638.0).contains(s))
                        .ok_or("taille de 1 à 1638")?,
                );
            }
            k => return Err(format!("mise en forme inconnue : {k}").into()),
        }
    }
    Ok(m)
}

fn run(editor: &mut Editor, id: &str, params: Value) -> Result<Value> {
    if matches!(id, "edit.undo" | "edit.redo") {
        return Err("annuler passe par l’outil history".into());
    }
    match Registry.run_remote(editor, id, &params) {
        Ok(Effect::Done(v)) => Ok(v),
        Ok(Effect::App) => Err(Error::new("forbidden", "commande réservée à l’application")),
        Err(e @ CommandError::Forbidden(_)) => Err(Error::new("forbidden", e.to_string())),
        Err(e) => Err(Error::new("invalid_op", e.to_string())),
    }
}

fn caret(editor: &mut Editor, block: &str, offset: usize) {
    editor.set_selection(Selection::caret(Pos::new(block, offset)));
}

/// Case (ligne, colonne) d'un tableau désigné par lui-même ou par un de ses paragraphes.
fn cell_of(doc: &Document, table: &str, row: u64, col: u64) -> Result<String> {
    let path = path_of(doc, table)?;
    let block = match path.cells.last() {
        Some(&(index, ..)) => {
            let mut parent = path.clone();
            parent.cells.pop();
            doc.list(&parent)
                .and_then(|l| l.get(index))
                .map(AsRef::as_ref)
        }
        None => doc.block(table),
    };
    let Some(BlockKind::Table { rows, .. }) = block.map(|b| &b.kind) else {
        return Err("ce n’est pas un tableau".into());
    };
    rows.get(row as usize)
        .and_then(|r| r.cells.get(col as usize))
        .and_then(|c| c.blocks.first())
        .map(|b| b.id.clone())
        .ok_or_else(|| "case hors du tableau".into())
}

fn one(editor: &mut Editor, op: &Value, latex: bool) -> Result<Value> {
    let name = str_of(op, "op")?;
    let doc = &mut editor.doc;
    match name {
        "insert" => {
            let blocks = build_all(doc, op, "blocks", latex)?;
            let created: Vec<String> = insert(doc, &op["at"], blocks)?;
            Ok(json!({"created": created}))
        }
        "replace" => {
            let id = str_of(op, "block")?;
            need_rev(op)?;
            let blocks = build_all(doc, op, "with", latex)?;
            let created = insert(doc, &json!({"after": id}), blocks)?;
            take(doc, id)?;
            Ok(json!({"created": created}))
        }
        "delete" => {
            for id in list_of(op, "blocks")? {
                let id = id.as_str().ok_or("identifiant de bloc attendu")?;
                take(doc, id)?;
            }
            fill_empty(doc);
            Ok(json!({}))
        }
        "move" => {
            let mut moved = Vec::new();
            for id in list_of(op, "blocks")? {
                let id = id.as_str().ok_or("identifiant de bloc attendu")?;
                moved.push(Arc::unwrap_or_clone(take(doc, id)?));
            }
            insert(doc, &op["at"], moved)?;
            fill_empty(doc);
            Ok(json!({}))
        }
        "text.replace" | "text.insert" => {
            let id = str_of(op, "block")?;
            let (from, to) = if name == "text.replace" {
                let what = anchor(op, "find").ok_or("« find » manque")?;
                find(doc, id, what, occurrence(op))?
            } else if let Some(after) = op["after"].as_str() {
                let at = find(doc, id, after, occurrence(op))?.1;
                (at, at)
            } else if let Some(before) = op["before"].as_str() {
                let at = find(doc, id, before, occurrence(op))?.0;
                (at, at)
            } else {
                let at = doc.block(id).map_or(0, block_len);
                (at, at)
            };
            splice_text(doc, id, from, to, str_of(op, "text")?, latex)?;
            Ok(json!({}))
        }
        "text.format" => {
            let id = str_of(op, "block")?;
            let (from, to) = match anchor(op, "find") {
                Some(what) => find(doc, id, what, occurrence(op))?,
                None => (0, doc.block(id).map_or(0, block_len)),
            };
            let marks = marks_from(&op["set"])?;
            let content = content_mut(doc, id)?;
            // La coupe du début d'abord : celle de la fin ne décale plus son index.
            let start = inline::split_at(content, from);
            let end = inline::split_at(content, to);
            for x in &mut content[start..end] {
                if let Inline::Text { marks: m, .. } = x {
                    m.overlay(&marks);
                }
            }
            inline::normalize(content);
            Ok(json!({}))
        }
        "text.find_replace" => {
            let count = run(
                editor,
                "edit.replace_all",
                json!({
                    "query": str_of(op, "find")?, "replace": str_of(op, "replace")?,
                    "match_case": op["match_case"].as_bool().unwrap_or(false),
                    "whole_word": op["whole_word"].as_bool().unwrap_or(false),
                }),
            )?;
            Ok(json!({"count": count}))
        }
        "block.set" => {
            for id in list_of(op, "blocks")? {
                let id = id.as_str().ok_or("identifiant de bloc attendu")?;
                caret(editor, id, 0);
                if let Some(style) = op["style"].as_str() {
                    run(editor, "style.apply", json!({"style": style}))?;
                }
                if let Some(align) = op["align"].as_str() {
                    run(editor, "para.align", json!({"align": align}))?;
                }
                if let Some(kind) = op["list"].as_str() {
                    let now = editor.doc.block(id).and_then(|b| b.list.clone());
                    let toggle = match kind {
                        "none" => now.map(|l| l.id),
                        k if now.as_ref().is_some_and(|l| l.id == k) => None,
                        k => Some(k.to_string()),
                    };
                    if let Some(k) = toggle {
                        editor.toggle_list(&k)?;
                    }
                }
            }
            Ok(json!({}))
        }
        "math.set" => {
            let id = str_of(op, "block")?;
            need_rev(op)?;
            let new = linear::parse(str_of(op, "math")?, latex)?;
            let index = op["index"].as_u64().unwrap_or(0) as usize;
            let block = doc.block_mut(id).ok_or("bloc introuvable")?;
            match &mut block.kind {
                BlockKind::Math { m, lin, .. } => {
                    *m = new;
                    *lin = None;
                }
                BlockKind::Paragraph { content } => {
                    let m = content
                        .iter_mut()
                        .filter_map(|x| match x {
                            Inline::Math { m } => Some(m),
                            _ => None,
                        })
                        .nth(index)
                        .ok_or("pas d’équation à cet index")?;
                    *m = new;
                }
                _ => return Err("pas d’équation dans ce bloc".into()),
            }
            Ok(json!({}))
        }
        "table" => {
            let table = str_of(op, "block")?.to_string();
            // Un identifiant de tableau, ou d'un paragraphe de ses cases.
            let table = match editor.doc.block(&table).map(|b| &b.kind) {
                Some(BlockKind::Table { rows, .. }) => rows
                    .first()
                    .and_then(|r| r.cells.first())
                    .and_then(|c| c.blocks.first())
                    .map(|b| b.id.clone())
                    .ok_or("tableau vide")?,
                _ => table,
            };
            let action = str_of(op, "do")?;
            if action == "set_cells" {
                for cell in list_of(op, "cells")? {
                    let (r, c) = (cell["row"].as_u64(), cell["col"].as_u64());
                    let (Some(r), Some(c)) = (r, c) else {
                        return Err("« row » et « col » manquent".into());
                    };
                    let id = cell_of(&editor.doc, &table, r, c)?;
                    let len = editor.doc.block(&id).map_or(0, block_len);
                    splice_text(&mut editor.doc, &id, 0, len, str_of(cell, "text")?, latex)?;
                }
                return Ok(json!({}));
            }
            let id = cell_of(
                &editor.doc,
                &table,
                op["row"].as_u64().unwrap_or(0),
                op["col"].as_u64().unwrap_or(0),
            )?;
            caret(editor, &id, 0);
            let command = match action {
                "insert_row" => "table.row_below",
                "delete_row" => "table.delete_row",
                "insert_col" => "table.column_right",
                "delete_col" => "table.delete_column",
                "merge_right" => "table.merge_right",
                "header_row" => "table.header_row",
                a => return Err(format!("action de tableau inconnue : {a}").into()),
            };
            run(editor, command, Value::Null)?;
            Ok(json!({}))
        }
        "page.set" => {
            if let Some(size) = op["size"].as_str() {
                run(editor, "page.size", json!({"size": size, "all": true}))?;
            }
            if let Some(o) = op["orientation"].as_str() {
                run(
                    editor,
                    "page.orientation",
                    json!({"orientation": o, "all": true}),
                )?;
            }
            if let Some(preset) = op["margins"].as_str() {
                run(
                    editor,
                    "page.margins",
                    json!({"preset": preset, "all": true}),
                )?;
            }
            if let Some(count) = op["columns"].as_u64() {
                run(editor, "page.columns", json!({"count": count, "all": true}))?;
            }
            for (key, command) in [("header", "insert.header"), ("footer", "insert.footer")] {
                if let Some(text) = op[key].as_str() {
                    run(editor, command, json!({"text": text}))?;
                }
            }
            if op["page_numbers"].as_bool() == Some(true) {
                run(editor, "insert.page_number", json!({"total": true}))?;
            }
            Ok(json!({}))
        }
        "meta.set" => {
            run(editor, "doc.title", json!({"title": str_of(op, "title")?}))?;
            Ok(json!({}))
        }
        "comment" => match str_of(op, "do")? {
            "add" => {
                let id = str_of(op, "block")?;
                let (from, to) = match anchor(op, "find") {
                    Some(what) => find(&editor.doc, id, what, occurrence(op))?,
                    None => (0, editor.doc.block(id).map_or(0, block_len)),
                };
                path_of(&editor.doc, id)?;
                editor.set_selection(Selection {
                    anchor: Pos::new(id, from),
                    focus: Pos::new(id, to),
                });
                let params = json!({"text": str_of(op, "text")?, "author": "IA"});
                Ok(json!({"comment": run(editor, "insert.comment", params)?}))
            }
            "delete" => {
                run(
                    editor,
                    "review.delete_comment",
                    json!({"id": str_of(op, "id")?}),
                )?;
                Ok(json!({}))
            }
            d => Err(format!("action de commentaire inconnue : {d}").into()),
        },
        "command" => {
            let id = str_of(op, "id")?;
            if let Some(block) = op["at"]["block"].as_str() {
                path_of(&editor.doc, block)?;
                match op["at"]["find"].as_str() {
                    Some(what) => {
                        let (from, to) =
                            find(&editor.doc, block, what, op["at"]["occurrence"].as_u64())?;
                        editor.set_selection(Selection {
                            anchor: Pos::new(block, from),
                            focus: Pos::new(block, to),
                        });
                    }
                    None => {
                        let end = editor.doc.block(block).map_or(0, block_len);
                        caret(editor, block, end);
                    }
                }
            }
            let value = run(editor, id, op["params"].clone())?;
            Ok(json!({"value": value}))
        }
        o => Err(format!("opération inconnue : {o}").into()),
    }
}

/// Le curseur de la personne, retrouvé après le lot : même endroit du même bloc, ou le bloc qui
/// reste le plus proche.
fn follow(doc: &Document, pos: &Pos, before: &[(String, usize)]) -> Pos {
    if let Some(b) = doc.block(&pos.block) {
        let mut out = pos.clone();
        if let Some(&(_, len)) = before.iter().find(|(id, _)| *id == pos.block)
            && pos.math.is_none()
            && block_len(b) != len
            && len >= pos.offset
        {
            // Texte changé avant le curseur : il garde sa distance à la fin.
            out.offset = block_len(b).saturating_sub(len - pos.offset);
        }
        return doc.clamp(&out);
    }
    let at = before
        .iter()
        .position(|(id, _)| *id == pos.block)
        .unwrap_or(0);
    before[..at]
        .iter()
        .rev()
        .find(|(id, _)| doc.block(id).is_some())
        .map_or_else(|| doc.start(), |(id, len)| doc.clamp(&Pos::new(id, *len)))
}

/// Applique le lot. `protected` : blocs où la personne est en train d'écrire.
pub fn apply(
    editor: &mut Editor,
    ops: &[Value],
    latex: bool,
    protected: &[String],
) -> Result<Vec<Value>> {
    if ops.is_empty() || ops.len() > MAX_OPS {
        return Err(Error::new("too_large", "de 1 à 200 opérations par lot"));
    }
    check_revs(&editor.doc, ops)?;
    let selection = editor.selection().clone();
    let before: Vec<(String, usize)> = editor
        .doc
        .leaves()
        .iter()
        .map(|b| (b.id.clone(), block_len(b)))
        .collect();
    let guarded: Vec<(String, Value)> = protected
        .iter()
        .filter_map(|id| Some((id.clone(), editor.doc.block(id)?.to_json())))
        .collect();
    let media = editor.doc.media.clone();
    let result = editor.batch(|editor| {
        let mut results = Vec::new();
        for (i, op) in ops.iter().enumerate() {
            let mut r = one(editor, op, latex).map_err(|e| e.with("op_index", i))?;
            r["op_index"] = i.into();
            results.push(r);
        }
        for (id, json) in &guarded {
            if editor.doc.block(id).map(Block::to_json).as_ref() != Some(json) {
                return Err(
                    Error::new("busy", "la personne écrit dans ce bloc").with("block", id.as_str())
                );
            }
        }
        // Le document doit rester lisible à la réouverture.
        format::write(&editor.doc)
            .and_then(|bytes| format::read(&bytes))
            .map_err(|e| Error::new("invalid_op", e.to_string()))?;
        let restored = Selection {
            anchor: follow(&editor.doc, &selection.anchor, &before),
            focus: follow(&editor.doc, &selection.focus, &before),
        };
        editor.set_selection(restored);
        Ok(results)
    });
    if result.is_err() {
        editor.doc.media = media;
    }
    result.map(|mut results| {
        // Les nouvelles révisions, pour enchaîner sans relire.
        for r in &mut results {
            let created: Vec<Value> = r["created"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| {
                    let id = id.as_str()?;
                    let b = editor.doc.block(id)?;
                    Some(json!({"id": id, "rev": block_revision(b)}))
                })
                .collect();
            if !created.is_empty() {
                r["created"] = created.into();
            }
        }
        results
    })
}
