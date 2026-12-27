//! Import d'un `.docx` fabriqué ici, au contenu inventé.

use std::io::{Cursor, Write};

use cahier_core::{BlockKind, Inline, NodeKind};
use cahier_core::{MathItem, format};

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

fn package(parts: &[(&str, String)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in parts {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .expect("entrée");
        zip.write_all(data.as_bytes()).expect("écriture");
    }
    zip.finish().expect("archive").into_inner()
}

fn sample(body: &str) -> Vec<u8> {
    let styles = format!(
        r#"<w:styles {NS}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="IBM Plex Sans"/><w:sz w:val="22"/></w:rPr></w:rPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="T"><w:name w:val="Titre 2 - Chapitre"/><w:basedOn w:val="Normal"/><w:rPr><w:sz w:val="38"/></w:rPr></w:style></w:styles>"#
    );
    let numbering = format!(
        r#"<w:numbering {NS}><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#
    );
    package(&[
        (
            "word/document.xml",
            format!(r#"<w:document {NS}><w:body>{body}</w:body></w:document>"#),
        ),
        ("word/styles.xml", styles),
        ("word/numbering.xml", numbering),
    ])
}

#[test]
fn styles_lists_math_tables_and_changes() {
    let body = r#"
<w:p><w:pPr><w:pStyle w:val="T"/></w:pPr><w:r><w:t>Les volcans</w:t></w:r></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr>
  <w:r><w:rPr><w:b/></w:rPr><w:t>lave</w:t></w:r><w:del><w:r><w:delText>cendre</w:delText></w:r></w:del>
  <w:ins><w:r><w:t xml:space="preserve"> chaude</w:t></w:r></w:ins><w:r><w:sym w:font="Wingdings" w:char="F0E0"/></w:r></w:p>
<w:p><m:oMathPara><m:oMath><m:f><m:num><m:r><m:t>a</m:t></m:r></m:num><m:den><m:r><m:t>2</m:t></m:r></m:den></m:f></m:oMath></m:oMathPara></w:p>
<w:tbl><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid>
  <w:tr><w:tc><w:tcPr><w:vMerge w:val="restart"/><w:shd w:fill="EAF0F6"/></w:tcPr><w:p/></w:tc><w:tc><w:p/></w:tc></w:tr>
  <w:tr><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc><w:tc><w:p/></w:tc></w:tr></w:tbl>
<w:p><w:r><w:t>avant</w:t><w:br w:type="page"/><w:t>après</w:t></w:r></w:p>
<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>7</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>
<w:p><w:r><w:mystere/></w:r></w:p>"#;
    let (doc, report) = cahier_docx::read(&sample(body), "Volcans").expect("import");
    assert_eq!(report.count(), 1, "{report}");
    let blocks = &doc.sections[0].blocks;
    assert_eq!(blocks[0].style.as_deref(), Some("heading2"));
    assert_eq!(doc.styles.styles["heading2"].text.size, Some(19.0));

    assert!(blocks[1].list.is_some());
    let content = blocks[1].content().expect("texte");
    assert_eq!(cahier_core::inline::plain(content), "lave chaude→");
    assert!(matches!(&content[0], Inline::Text { marks, .. } if marks.b == Some(true)));

    let BlockKind::Math { m, .. } = &blocks[2].kind else {
        panic!("équation hors texte");
    };
    assert!(matches!(&m.0[0], MathItem::Node(n) if n.kind == NodeKind::Fraction));

    let BlockKind::Table { rows, cols } = &blocks[3].kind else {
        panic!("tableau");
    };
    assert_eq!(cols, &[100.0, 100.0]);
    assert_eq!(rows[0].cells[0].rowspan, 2);
    assert_eq!(rows[0].cells[0].fill.as_deref(), Some("#EAF0F6"));
    assert_eq!(rows[1].cells.len(), 1);

    assert!(matches!(&blocks[5].kind, BlockKind::Break { kind } if kind == "page"));
    assert_eq!(
        blocks[7].content().expect("champ").as_slice(),
        [Inline::Field("page".into())]
    );
    // L'original est gardé et le document se relit.
    assert!(doc.other.contains_key("source/original.docx"));
    let bytes = format::write(&doc).expect("écriture");
    let again = format::read(&bytes).expect("relecture");
    assert_eq!(format::write(&again).expect("réécriture"), bytes);
}

#[test]
fn hostile_input_is_refused_or_bounded() {
    assert!(cahier_docx::read(b"pas un zip", "x").is_err());
    let deep = "<w:tbl><w:tr><w:tc>".repeat(40) + "<w:p/>" + &"</w:tc></w:tr></w:tbl>".repeat(40);
    let (_, report) = cahier_docx::read(&sample(&deep), "x").expect("borné");
    assert!(!report.is_empty());
}

#[test]
fn display_math_among_text_keeps_its_own_line_and_emoji_stay_text() {
    let body = r#"
<w:p><w:r><w:t>Calcul :</w:t><w:br/></w:r><m:oMathPara><m:oMath><m:r><m:t>a+b</m:t></m:r><m:r><w:br/></m:r></m:oMath></m:oMathPara><w:r><w:t>fini</w:t></w:r></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><m:oMath><m:r><m:t>16 👍</m:t></m:r></m:oMath></w:p>"#;
    let (doc, report) = cahier_docx::read(&sample(body), "Essai").expect("import");
    assert!(report.is_empty(), "{report}");
    let blocks = &doc.sections[0].blocks;
    assert_eq!(blocks.len(), 4);
    assert_eq!(
        cahier_core::inline::plain(blocks[0].content().expect("avant")),
        "Calcul :"
    );
    assert!(matches!(&blocks[1].kind, BlockKind::Math { .. }));
    assert_eq!(
        cahier_core::inline::plain(blocks[2].content().expect("après")),
        "fini"
    );
    let item = blocks[3].content().expect("liste");
    assert!(matches!(&item[0], Inline::Math { .. }));
    assert!(matches!(&item[1], Inline::Text { text, .. } if text == "👍"));
}

#[test]
fn even_headers_switched_off_stay_off() {
    let bytes = package(&[
        (
            "word/document.xml",
            format!(
                r#"<w:document {NS}><w:body><w:p/><w:sectPr><w:footerReference w:type="default" r:id="f"/></w:sectPr></w:body></w:document>"#
            ),
        ),
        (
            "word/settings.xml",
            format!(r#"<w:settings {NS}><w:evenAndOddHeaders w:val="false"/></w:settings>"#),
        ),
        (
            "word/_rels/document.xml.rels",
            r#"<Relationships><Relationship Id="f" Target="footer1.xml"/></Relationships>"#.into(),
        ),
        (
            "word/footer1.xml",
            format!(r#"<w:ftr {NS}><w:p><w:r><w:t>pied</w:t></w:r></w:p></w:ftr>"#),
        ),
    ]);
    let (doc, _) = cahier_docx::read(&bytes, "Pied").expect("import");
    let footer = doc.sections[0].footer.as_ref().expect("pied");
    assert!(!footer.blocks.is_empty());
    assert!(!footer.extra.contains_key("even"));
}

#[test]
fn legal_numbering_is_kept() {
    let numbering = format!(
        r#"<w:numbering {NS}><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="upperRoman"/><w:lvlText w:val="%1."/></w:lvl><w:lvl w:ilvl="1"><w:numFmt w:val="decimal"/><w:isLgl/><w:lvlText w:val="%1.%2"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#
    );
    let item = |level: u8, text: &str| {
        format!(
            r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#
        )
    };
    let body = item(0, "Les marées") + &item(1, "La Lune");
    let data = package(&[
        (
            "word/document.xml",
            format!(r#"<w:document {NS}><w:body>{body}</w:body></w:document>"#),
        ),
        ("word/numbering.xml", numbering),
    ]);
    let (doc, _) = cahier_docx::read(&data, "Marées").expect("import");
    let list = doc.sections[0].blocks[1].list.as_ref().expect("liste");
    let levels = &doc.styles.lists[&list.id].levels;
    assert!(!levels[0].legal && levels[1].legal);
    let labels = cahier_layout::numbering::number(&doc);
    assert_eq!(labels.lists[&doc.sections[0].blocks[1].id], "1.1");
}

#[test]
fn normal_beats_the_table_style_and_automatic_spacing_stops_at_cell_edges() {
    let styles = format!(
        r#"<w:styles {NS}><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:pPr><w:spacing w:after="100" w:afterAutospacing="1"/></w:pPr></w:style>
<w:style w:type="table" w:styleId="G"><w:name w:val="Table Grid"/><w:pPr><w:spacing w:after="0"/></w:pPr></w:style></w:styles>"#
    );
    let cell =
        "<w:p><w:r><w:t>marée haute</w:t></w:r></w:p><w:p><w:r><w:t>marée basse</w:t></w:r></w:p>";
    let body = format!(
        r#"<w:tbl><w:tblPr><w:tblStyle w:val="G"/></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc>{cell}</w:tc></w:tr></w:tbl>"#
    );
    let data = package(&[
        (
            "word/document.xml",
            format!(r#"<w:document {NS}><w:body>{body}</w:body></w:document>"#),
        ),
        ("word/styles.xml", styles),
    ]);
    let (doc, _) = cahier_docx::read(&data, "Marées").expect("import");
    let BlockKind::Table { rows, .. } = &doc.sections[0].blocks[0].kind else {
        panic!("tableau");
    };
    let after: Vec<_> = rows[0].cells[0]
        .blocks
        .iter()
        .map(|b| doc.styles.resolve_par(b).0.space_after)
        .collect();
    assert_eq!(after, [Some(14.0), Some(0.0)]);
}
