//! Documents neufs (vierge et modèles de la charte) et document d'exemple (contenu inventé).

use std::collections::BTreeMap;

use crate::inline::Inline;
use crate::math::{MathItem, MathNode, NodeKind, Seq};
use crate::model::{
    Block, BlockKind, Border, Borders, Cell, Document, HeaderFooter, LineSpacing, ListRef,
    Manifest, Marks, Row, Section, Tab,
};
use crate::styles::StyleSheet;

fn p(style: &str, text: &str) -> Block {
    let content = if text.is_empty() {
        Vec::new()
    } else {
        vec![Inline::text(text)]
    };
    Block::paragraph(style, content)
}

fn styled(text: &str, style: &str) -> Inline {
    Inline::styled(
        text,
        Marks {
            style: Some(style.into()),
            ..Default::default()
        },
    )
}

/// Document à une page avec les styles de la charte et ces blocs, sans en-tête ni pied.
fn document(title: &str, blocks: Vec<Block>) -> Document {
    let mut doc = Document {
        manifest: Manifest {
            id: crate::id::new('d'),
            title: title.into(),
            lang: "fr-FR".into(),
            created: crate::format::now_iso(),
            modified: crate::format::now_iso(),
            extra: Default::default(),
        },
        sections: Vec::new(),
        notes: Default::default(),
        styles: StyleSheet::charter(),
        annotations: None,
        media: BTreeMap::new(),
        other: BTreeMap::new(),
    };
    doc.sections.push(Section::new(blocks));
    doc
}

/// Pied de la charte : libellé à gauche, « Page n / N » à droite.
pub fn set_footer(doc: &mut Document, label: &str) {
    let tracked = Marks {
        caps: Some(true),
        spacing: Some(0.4),
        ..Default::default()
    };
    let footer = Block::paragraph(
        "footer",
        vec![
            Inline::styled(label, tracked),
            Inline::text("\tPage "),
            Inline::Field("page".into()),
            Inline::text(" / "),
            Inline::Field("pages".into()),
        ],
    );
    for section in &mut doc.sections {
        section.footer = Some(HeaderFooter {
            blocks: vec![footer.clone().into()],
            extra: Default::default(),
        });
    }
}

fn with_footer(mut doc: Document, label: &str) -> Document {
    set_footer(&mut doc, label);
    doc
}

/// Une page avec un seul paragraphe vide : ni en-tête ni pied de page.
pub fn blank() -> Document {
    document("Sans titre", vec![p("bodyText", "")])
}

/// Un modèle proposé par « Fichier > Nouveau » (et par le MCP).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Template {
    /// Identifiant stable, en anglais.
    pub id: &'static str,
    /// Nom montré à la personne.
    pub name: &'static str,
}

/// Les modèles, dans l'ordre où on les montre.
pub const TEMPLATES: [Template; 6] = [
    Template {
        id: "blank",
        name: "Vierge",
    },
    Template {
        id: "lesson",
        name: "Leçon",
    },
    Template {
        id: "test",
        name: "Feuille de contrôle",
    },
    Template {
        id: "answer_sheet",
        name: "Feuille réponse d’exercice",
    },
    Template {
        id: "revision",
        name: "Fiche de révision",
    },
    Template {
        id: "lab",
        name: "TP de physique-chimie",
    },
];

/// Document neuf d'après un modèle de [`TEMPLATES`] ; `None` : identifiant inconnu.
pub fn create(id: &str) -> Option<Document> {
    Some(match id {
        "blank" => blank(),
        "lesson" => {
            let now = crate::format::now_iso();
            let date = format!("{} / {}", &now[8..10], &now[5..7]);
            lesson("Matière — Titre du chapitre", &date)
        }
        "test" => test_sheet(),
        "answer_sheet" => answer_sheet(),
        "revision" => revision_sheet(),
        "lab" => lab_sheet(),
        _ => return None,
    })
}

/// Largeur de texte de la page du gabarit (A4, marges de 2,16 cm).
const TEXT_WIDTH: f64 = 472.9;

/// Titre numéroté d'une partie (« 01  Titre »), comme dans le gabarit.
pub fn section_heading(number: &str, text: &str) -> Block {
    Block::paragraph(
        "heading2",
        vec![
            styled(&format!("{number}  "), "sectionNumber"),
            Inline::text(text),
        ],
    )
}

fn item(style: &str, list: &str, text: &str) -> Block {
    let mut b = p(style, text);
    b.list = Some(ListRef {
        id: list.into(),
        level: 0,
        restart: None,
    });
    b
}

fn bullet(text: &str) -> Block {
    item("listBullet", "bullet", text)
}

/// Premier élément d'une liste numérotée : la numérotation repart à 1.
fn numbered(texts: &[&str]) -> Vec<Block> {
    texts
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let mut b = item("listNumber", "number", t);
            if i == 0
                && let Some(l) = &mut b.list
            {
                l.restart = Some(1);
            }
            b
        })
        .collect()
}

/// Paragraphe de case : serré.
fn cell_paragraph(content: Vec<Inline>, before: f64, after: f64) -> Block {
    let mut b = Block::paragraph("bodyText", content);
    b.par.space_before = Some(before);
    b.par.space_after = Some(after);
    b.par.line = Some(LineSpacing::Multiple(1.2));
    b
}

fn cell(block: Block) -> Cell {
    Cell {
        colspan: 1,
        rowspan: 1,
        fill: None,
        borders: None,
        blocks: vec![block.into()],
        extra: Default::default(),
    }
}

fn table(cols: &[f64], rows: Vec<Row>) -> Block {
    let mut b = Block::new(BlockKind::Table {
        cols: cols.to_vec(),
        rows,
    });
    // Les couleurs sont celles des cases, pas le bandeau par défaut.
    b.style = Some("plain".into());
    b
}

/// Cartouche de l'élève : une case par champ, à remplir à la main ou au clavier.
fn cartouche(fields: &[(&str, f64)]) -> Block {
    let cells = fields
        .iter()
        .map(|(label, _)| cell(cell_paragraph(vec![styled(label, "tag")], 1.0, 16.0)))
        .collect();
    let cols: Vec<f64> = fields.iter().map(|f| f.1).collect();
    table(
        &cols,
        vec![Row {
            header: false,
            cells,
            extra: Default::default(),
        }],
    )
}

/// Lignes réglées pour écrire à la main.
pub fn ruled_lines(count: usize) -> Block {
    let line = Borders {
        bottom: Some(Border {
            style: "single".into(),
            width: 0.5,
            color: "@rule".into(),
            space: None,
        }),
        ..Default::default()
    };
    let rows = (0..count)
        .map(|_| {
            let mut c = cell(cell_paragraph(Vec::new(), 5.0, 0.0));
            c.borders = Some(line.clone());
            Row {
                header: false,
                cells: vec![c],
                extra: Default::default(),
            }
        })
        .collect();
    table(&[TEXT_WIDTH], rows)
}

/// Tableau à en-tête bleu nuit ; les lignes vides restent à remplir.
fn grid(cols: &[f64], head: &[&str], body: &[Vec<&str>]) -> Block {
    let white = Marks {
        b: Some(true),
        color: Some("@paper".into()),
        ..Default::default()
    };
    let mut rows = vec![Row {
        header: true,
        cells: head
            .iter()
            .map(|t| {
                let mut c = cell(cell_paragraph(
                    vec![Inline::styled(*t, white.clone())],
                    1.0,
                    1.0,
                ));
                c.fill = Some("@accent1".into());
                c
            })
            .collect(),
        extra: Default::default(),
    }];
    for line in body {
        rows.push(Row {
            header: false,
            cells: line
                .iter()
                .map(|t| {
                    let content = if t.is_empty() {
                        Vec::new()
                    } else {
                        vec![Inline::text(*t)]
                    };
                    cell(cell_paragraph(content, 2.0, 2.0))
                })
                .collect(),
            extra: Default::default(),
        });
    }
    table(cols, rows)
}

/// Bloc « Exercice » avec son barème à droite.
fn exercise(title: &str, marks: &str, body: &str) -> Block {
    let mut b = Block::paragraph(
        "exercise",
        vec![
            styled(title, "tag"),
            Inline::text(format!("\t{marks}")),
            Inline::Break,
            Inline::text(body),
        ],
    );
    b.par.tabs = Some(vec![Tab {
        pos: TEXT_WIDTH - 16.0,
        align: "right".into(),
        leader: None,
    }]);
    b
}

fn test_sheet() -> Document {
    let mut blocks = vec![
        lesson_header("Matière — Contrôle", "…… / ……"),
        p("heading2", "Titre du contrôle"),
        cartouche(&[("Nom", 250.0), ("Classe", 111.0), ("Note", 111.9)]),
        p(
            "bodyText",
            "Durée : …… min    Barème : …… points    Calculatrice : ……",
        ),
        p("heading3", "Exercice 1 — Titre (…… points)"),
        p("bodyText", "Énoncé…"),
    ];
    blocks.extend(numbered(&["Première question.", "Deuxième question."]));
    blocks.push(p("heading3", "Exercice 2 — Titre (…… points)"));
    blocks.push(p("bodyText", "Énoncé…"));
    blocks.extend(numbered(&["Première question.", "Deuxième question."]));
    with_footer(document("Feuille de contrôle", blocks), "Contrôle")
}

fn answer_sheet() -> Document {
    let mut blocks = vec![
        lesson_header("Matière — Feuille réponse", "…… / ……"),
        p("heading2", "Titre de la série"),
        cartouche(&[("Nom", 250.0), ("Classe", 111.0), ("Date", 111.9)]),
    ];
    for n in 1..=3 {
        blocks.push(exercise(&format!("Exercice {n}"), "/ …… pts", "Énoncé…"));
        blocks.push(ruled_lines(4));
    }
    with_footer(document("Feuille réponse", blocks), "Feuille réponse")
}

fn revision_sheet() -> Document {
    let mut blocks = vec![
        lesson_header("Matière — Fiche de révision", "…… / ……"),
        p("heading2", "Titre du chapitre"),
        section_heading("01", "À savoir"),
        callout("definition", "Définition", "Terme — énoncé exact."),
        callout("formula", "Formule à retenir", "…"),
        section_heading("02", "Méthode"),
    ];
    blocks.extend(numbered(&[
        "Première étape.",
        "Deuxième étape.",
        "Vérification.",
    ]));
    blocks.push(callout("warning", "Attention", "Le piège à éviter…"));
    blocks.push(section_heading("03", "Je me teste"));
    blocks.push(grid(
        &[312.9, 80.0, 80.0],
        &["Je sais…", "Oui", "À revoir"],
        &[vec!["", "", ""], vec!["", "", ""], vec!["", "", ""]],
    ));
    with_footer(document("Fiche de révision", blocks), "Fiche de révision")
}

fn lab_sheet() -> Document {
    let mut blocks = vec![
        lesson_header("Physique-chimie — Travaux pratiques", "…… / ……"),
        p("heading2", "Titre du TP"),
        cartouche(&[("Nom", 190.0), ("Binôme", 171.0), ("Classe", 111.9)]),
        section_heading("01", "Objectif"),
        p("bodyText", "Ce que l’on cherche à montrer ou à mesurer…"),
        section_heading("02", "Matériel"),
        bullet("Verrerie et appareils…"),
        bullet("Produits et solutions…"),
        callout(
            "warning",
            "Sécurité",
            "Blouse et lunettes. Risques des produits…",
        ),
        section_heading("03", "Protocole"),
    ];
    blocks.extend(numbered(&[
        "Première manipulation.",
        "Deuxième manipulation.",
    ]));
    blocks.push(section_heading("04", "Mesures"));
    blocks.push(grid(
        &[118.9, 118.0, 118.0, 118.0],
        &["Essai", "1", "2", "3"],
        &[
            vec!["Grandeur (unité)", "", "", ""],
            vec!["Grandeur (unité)", "", "", ""],
        ],
    ));
    let mut exploitation = section_heading("05", "Exploitation");
    exploitation.par.page_break_before = Some(true);
    blocks.push(exploitation);
    blocks.push(p("bodyText", "Calculs et réponses aux questions."));
    blocks.push(ruled_lines(12));
    blocks.push(section_heading("06", "Conclusion"));
    blocks.push(ruled_lines(6));
    with_footer(
        document("TP de physique-chimie", blocks),
        "Travaux pratiques",
    )
}

/// Ligne « MATIÈRE — TITRE DU CHAPITRE » et date, comme en tête d'une leçon.
pub fn lesson_header(subject: &str, date: &str) -> Block {
    let mut caps = Marks {
        caps: Some(true),
        ..Default::default()
    };
    caps.spacing = Some(0.6);
    Block::paragraph(
        "lessonHeader",
        vec![
            Inline::styled(subject, caps),
            Inline::text(format!("\t{date}")),
        ],
    )
}

/// Leçon à remplir, sur le gabarit : en-tête, deux parties, définition, formule, piège.
pub fn lesson(subject: &str, date: &str) -> Document {
    let blocks = vec![
        lesson_header(subject, date),
        section_heading("01", "Titre de la première partie"),
        p("bodyText", "Texte de cours…"),
        callout("definition", "Définition", "Terme à définir — énoncé."),
        section_heading("02", "Titre de la deuxième partie"),
        callout("formula", "Formule à retenir", "…"),
        bullet("Élément…"),
        bullet("Élément…"),
        callout("warning", "Attention", "Point de vigilance…"),
    ];
    with_footer(
        document("Sans titre", blocks),
        "Fiche de leçon et support de cours",
    )
}

/// Encadré du gabarit : étiquette, saut de ligne, texte.
pub fn callout(style: &str, title: &str, body: &str) -> Block {
    let tag = if style == "warning" {
        "tagWarning"
    } else {
        "tag"
    };
    let mut content = vec![styled(title, tag), Inline::Break];
    if !body.is_empty() {
        content.push(Inline::text(body));
    }
    Block::paragraph(style, content)
}

fn math_text(s: &str) -> MathItem {
    MathItem::Run {
        text: s.into(),
        marks: Default::default(),
    }
}

fn node(kind: NodeKind, args: &[Seq]) -> MathItem {
    let mut n = MathNode::new(kind);
    n.args = args.to_vec();
    MathItem::Node(n)
}

/// Un cours inventé qui passe par tous les styles : sert aux essais des autres crates.
pub fn sample() -> Document {
    let square = node(NodeKind::Sup, &[Seq::text("b"), Seq::text("2")]);
    let mut root = MathNode::new(NodeKind::Radical);
    root.props.insert("degHide".into(), true.into());
    root.args[1] = Seq(vec![square, math_text("−4ac")]);
    let formula = Seq(vec![
        math_text("x="),
        node(
            NodeKind::Fraction,
            &[
                Seq(vec![math_text("−b±"), MathItem::Node(root)]),
                Seq::text("2a"),
            ],
        ),
    ]);

    let mut section_title = p("heading2", "");
    section_title.kind = BlockKind::Paragraph {
        content: vec![
            styled("01  ", "sectionNumber"),
            Inline::text("Le trinôme du second degré"),
        ],
    };
    let mut bullet = p(
        "listBullet",
        "Le signe du discriminant donne le nombre de racines.",
    );
    bullet.list = Some(ListRef {
        id: "bullet".into(),
        level: 0,
        restart: None,
    });
    let mut bullet2 = bullet.clone();
    bullet2.id = crate::id::new('b');
    bullet2.kind = BlockKind::Paragraph {
        content: vec![Inline::text(
            "La parabole est tournée vers le haut si a est positif.",
        )],
    };

    let cell = |t: &str| Cell {
        colspan: 1,
        rowspan: 1,
        fill: None,
        borders: None,
        blocks: vec![p("bodyText", t).into()],
        extra: Default::default(),
    };
    let row = |header, cells: [&str; 2]| Row {
        header,
        cells: cells.iter().map(|c| cell(c)).collect(),
        extra: Default::default(),
    };

    let blocks = vec![
        lesson_header("Mathématiques — Second degré", "14 / 09"),
        p("heading1", "Polynômes"),
        section_title,
        Block::paragraph(
            "bodyText",
            vec![
                Inline::text("Un trinôme s’écrit "),
                Inline::Math {
                    m: Seq(vec![
                        math_text("a"),
                        node(NodeKind::Sup, &[Seq::text("x"), Seq::text("2")]),
                        math_text("+bx+c"),
                    ]),
                },
                Inline::text(" avec "),
                Inline::styled(
                    "a non nul",
                    Marks {
                        b: Some(true),
                        ..Default::default()
                    },
                ),
                Inline::text("."),
            ],
        ),
        callout(
            "definition",
            "Définition",
            "Le discriminant est le nombre Δ = b² − 4ac.",
        ),
        Block::new(BlockKind::Math {
            m: formula,
            jc: None,
            number: None,
            lin: None,
        }),
        callout("formula", "Formule à retenir", "Δ = b² − 4ac"),
        bullet,
        bullet2,
        callout(
            "warning",
            "Attention",
            "La formule ne s’applique que si a est différent de zéro.",
        ),
        p("heading3", "Exemples"),
        p("heading4", "Deux racines"),
        callout("exercise", "Exercice", "Résoudre x² − 4x + 3 = 0."),
        callout(
            "solution",
            "Correction",
            "Δ = 4, donc les racines sont 1 et 3.",
        ),
        Block::new(BlockKind::Table {
            cols: vec![200.0, 272.9],
            rows: vec![
                row(true, ["Discriminant", "Racines"]),
                row(false, ["Positif", "Deux racines réelles"]),
            ],
        }),
        p("caption", "Tableau 1 — nombre de racines"),
        p("quote", "Une phrase d’exemple, pour le style Citation."),
    ];
    with_footer(
        document("Le second degré (exemple)", blocks),
        "Fiche de leçon et support de cours",
    )
}
