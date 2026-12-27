//! Le ruban : onglets, groupes et boutons de Word en français. Un bouton sans commande est
//! grisé.

use cahier_core::{Marks, ParProps, Registry, Seq};
use serde_json::{Value, json};

use super::dialogs::DialogKind;
use super::maths;
use super::menus::{ColorTarget, MenuId};
use super::{Action, Scene, Tab, Ui, cmd};
use crate::App;
use crate::canvas::{Font, R};
use crate::picture::PictureAction;
use crate::theme::{self, Rgba};

#[derive(Clone)]
pub struct Btn {
    pub icon: &'static str,
    /// Aperçu d'équation à la place de l'icône.
    pub preview: Option<Seq>,
    /// Une ou deux lignes, séparées par `\n`.
    pub label: &'static str,
    pub action: Action,
    pub on: bool,
    pub tip: String,
    /// Trait de couleur sous l'icône (couleur de police, surbrillance).
    pub swatch: Option<Rgba>,
}

#[derive(Clone)]
pub enum Part {
    Btn(Btn),
    Combo {
        width: f32,
        value: String,
        menu: MenuId,
        tip: &'static str,
    },
    Gap,
}

#[derive(Clone)]
pub enum Cell {
    Big(Btn),
    Stack(Vec<Btn>),
    Rows(Vec<Vec<Part>>),
    Styles,
    Symbols,
}

#[derive(Clone)]
pub struct Group {
    pub title: &'static str,
    pub icon: &'static str,
    pub cells: Vec<Cell>,
}

/// Styles de la charte dans l'ordre de la galerie.
pub const GALLERY: [&str; 17] = [
    "bodyText",
    "heading1",
    "heading2",
    "heading3",
    "heading4",
    "definition",
    "formula",
    "warning",
    "exercise",
    "solution",
    "quote",
    "label",
    "caption",
    "title",
    "subtitle",
    "listBullet",
    "listNumber",
];

const CARD_W: f32 = 88.0;
/// Corps des titres de groupe.
const GROUP_TITLE: f32 = 9.5;
const BODY_H: f32 = 90.0;

fn tip_for(action: &Action, label: &str, app: &App) -> String {
    let fallback = label.replace('\n', " ");
    match action {
        Action::Cmd(id, _) => {
            let name = if fallback.is_empty() {
                Registry.get(id).map_or("", |c| c.label).to_string()
            } else {
                fallback
            };
            match app.shortcuts().of(id) {
                Some(s) => format!("{name} ({s})"),
                None => name,
            }
        }
        _ => fallback,
    }
}

/// Fabrique des boutons d'un onglet.
struct B<'a> {
    app: &'a App,
}

impl B<'_> {
    fn btn(&self, icon: &'static str, label: &'static str, action: Action) -> Btn {
        let tip = tip_for(&action, label, self.app);
        Btn {
            icon,
            preview: None,
            label,
            action,
            on: false,
            tip,
            swatch: None,
        }
    }
    fn big(&self, icon: &'static str, label: &'static str, action: Action) -> Cell {
        Cell::Big(self.btn(icon, label, action))
    }
    fn off(&self, icon: &'static str, label: &'static str) -> Cell {
        self.big(icon, label, Action::None)
    }
    fn small(&self, icon: &'static str, tip: &'static str, action: Action, on: bool) -> Part {
        let mut b = self.btn(icon, "", action);
        if !tip.is_empty() {
            b.tip = tip_for(&b.action, tip, self.app);
        }
        b.on = on;
        Part::Btn(b)
    }
    fn stack(&self, items: &[(&'static str, &'static str, Action)]) -> Cell {
        Cell::Stack(
            items
                .iter()
                .map(|(i, l, a)| self.btn(i, l, a.clone()))
                .collect(),
        )
    }
}

fn group(title: &'static str, icon: &'static str, cells: Vec<Cell>) -> Group {
    Group { title, icon, cells }
}

fn menu(m: MenuId) -> Action {
    Action::Menu(m)
}

fn dialog(d: DialogKind) -> Action {
    Action::Ui(Ui::Dialog(d))
}

impl App {
    /// Mise en forme effective au curseur.
    pub(crate) fn current_format(&self) -> (ParProps, Marks, String) {
        let focus = &self.editor.selection().focus;
        let block = self.editor.doc.block(&focus.block);
        let sheet = &self.editor.doc.styles;
        let style = block
            .and_then(|b| b.style.clone())
            .unwrap_or_else(|| "bodyText".into());
        let (par, text) = block.map(|b| sheet.resolve_par(b)).unwrap_or_default();
        let marks = sheet.resolve_marks(&text, &self.editor.caret_marks());
        (par, marks, style)
    }

    pub(crate) fn groups(&self, tab: Tab) -> Vec<Group> {
        let b = B { app: self };
        let (par, m, _) = self.current_format();
        let ed = &self.editor;
        let yes = |v: Option<bool>| v == Some(true);
        let list = ed
            .doc
            .block(&ed.selection().focus.block)
            .and_then(|x| x.list.as_ref())
            .map(|l| l.id.clone());
        let align = par.align.clone().unwrap_or_else(|| "left".into());
        let page = &ed.doc.sections[ed.section_index()].page;
        let picture = ed.selected_image().is_some();
        let on_picture = |a: Action| if picture { a } else { Action::None };
        let act = |a: PictureAction| Action::Ui(Ui::Picture(a));
        match tab {
            Tab::File => Vec::new(),
            Tab::Picture => vec![
                group(
                    "Ajuster",
                    "image",
                    vec![
                        b.big("image", "Remplacer\nl’image", act(PictureAction::Replace)),
                        b.stack(&[
                            ("layers", "Compresser", act(PictureAction::Compress)),
                            ("eraser", "Réinitialiser", act(PictureAction::Reset)),
                            ("file-output", "Enregistrer", act(PictureAction::SaveAs)),
                        ]),
                    ],
                ),
                group(
                    "Organiser",
                    "layers",
                    vec![
                        b.big("text-wrap", "Habillage", menu(MenuId::Wrap)),
                        b.stack(&[
                            ("text-align-start", "Aligner", menu(MenuId::ImageAlign)),
                            ("rotate-cw", "Rotation", menu(MenuId::Turn)),
                            ("x", "Supprimer", act(PictureAction::Delete)),
                        ]),
                    ],
                ),
                group(
                    "Texte",
                    "captions",
                    vec![
                        b.big("captions", "Légende", dialog(DialogKind::Caption)),
                        b.big(
                            "message-square",
                            "Texte de\nremplacement",
                            dialog(DialogKind::AltText),
                        ),
                    ],
                ),
                group(
                    "Taille",
                    "crop",
                    vec![
                        {
                            let mut crop = b.btn("crop", "Rogner", act(PictureAction::Crop));
                            crop.on = self.cropping;
                            Cell::Big(crop)
                        },
                        b.big("square-dashed", "Taille…", dialog(DialogKind::PictureSize)),
                    ],
                ),
            ],
            Tab::Home => {
                let mut brush = b.btn("paintbrush", "Mise en forme", cmd("format.copy"));
                brush.tip = "Reproduire la mise en forme".into();
                brush.on = self.painter.is_some();
                let hex = |c: &Option<String>, d: Rgba| {
                    c.as_deref()
                        .and_then(|c| ed.doc.styles.color(c))
                        .map_or(d, |[r, g, b]| [r, g, b, 255])
                };
                let mut color = b.btn("baseline", "", menu(MenuId::Color(ColorTarget::Text)));
                color.tip = "Couleur de police".into();
                color.swatch = Some(hex(&m.color, theme::INK));
                let mut mark = b.btn(
                    "highlighter",
                    "",
                    menu(MenuId::Color(ColorTarget::Highlight)),
                );
                mark.tip = "Couleur de surbrillance du texte".into();
                mark.swatch = Some(hex(&m.hl, [0xFF, 0xF2, 0x6B, 255]));
                let va = m.va.as_deref();
                vec![
                    group(
                        "Presse-papiers",
                        "clipboard-paste",
                        vec![
                            b.big("clipboard-paste", "Coller", cmd("edit.paste")),
                            Cell::Stack(vec![
                                b.btn("scissors", "Couper", cmd("edit.cut")),
                                b.btn("copy", "Copier", cmd("edit.copy")),
                                brush,
                            ]),
                        ],
                    ),
                    group(
                        "Police",
                        "type",
                        vec![Cell::Rows(vec![
                            vec![
                                Part::Combo {
                                    width: 140.0,
                                    value: m.font.clone().unwrap_or_default(),
                                    menu: MenuId::Font,
                                    tip: "Police",
                                },
                                Part::Combo {
                                    width: 54.0,
                                    value: number(m.size.unwrap_or(11.0)),
                                    menu: MenuId::Size,
                                    tip: "Taille de police",
                                },
                                b.small("a-arrow-up", "", cmd("format.grow"), false),
                                b.small("a-arrow-down", "", cmd("format.shrink"), false),
                                b.small(
                                    "case-sensitive",
                                    "Modifier la casse",
                                    menu(MenuId::Case),
                                    false,
                                ),
                                b.small("remove-formatting", "", cmd("format.clear"), false),
                            ],
                            vec![
                                b.small("bold", "", cmd("format.bold"), yes(m.b)),
                                b.small("italic", "", cmd("format.italic"), yes(m.i)),
                                b.small(
                                    "underline",
                                    "",
                                    cmd("format.underline"),
                                    m.is_underlined(),
                                ),
                                b.small(
                                    "chevron-down",
                                    "Style de soulignement",
                                    menu(MenuId::Underline),
                                    false,
                                ),
                                b.small("strikethrough", "", cmd("format.strikethrough"), yes(m.s)),
                                b.small(
                                    "subscript",
                                    "",
                                    cmd("format.subscript"),
                                    va == Some("sub"),
                                ),
                                b.small(
                                    "superscript",
                                    "",
                                    cmd("format.superscript"),
                                    va == Some("sup"),
                                ),
                                Part::Gap,
                                Part::Btn(mark),
                                Part::Btn(color),
                                b.small(
                                    "dialog-launcher",
                                    "Police…",
                                    dialog(DialogKind::Font),
                                    false,
                                ),
                            ],
                        ])],
                    ),
                    group(
                        "Paragraphe",
                        "pilcrow",
                        vec![Cell::Rows(vec![
                            vec![
                                b.small(
                                    "list",
                                    "Puces",
                                    cmd("para.bullets"),
                                    list.as_deref() == Some("bullet"),
                                ),
                                b.small(
                                    "list-ordered",
                                    "Numérotation",
                                    cmd("para.numbering"),
                                    list.as_deref() == Some("number"),
                                ),
                                b.small(
                                    "list-tree",
                                    "Liste a-b-c",
                                    cmd("para.lettering"),
                                    list.as_deref() == Some("letter"),
                                ),
                                Part::Gap,
                                b.small("list-indent-decrease", "", cmd("para.outdent"), false),
                                b.small("list-indent-increase", "", cmd("para.indent"), false),
                                b.small("arrow-down-a-z", "", cmd("para.sort"), false),
                                b.small(
                                    "pilcrow",
                                    "Afficher tout",
                                    cmd("view.marks"),
                                    self.show_marks,
                                ),
                            ],
                            vec![
                                b.small(
                                    "text-align-start",
                                    "",
                                    cmd("para.align_left"),
                                    align == "left",
                                ),
                                b.small(
                                    "text-align-center",
                                    "",
                                    cmd("para.align_center"),
                                    align == "center",
                                ),
                                b.small(
                                    "text-align-end",
                                    "",
                                    cmd("para.align_right"),
                                    align == "right",
                                ),
                                b.small(
                                    "text-align-justify",
                                    "",
                                    cmd("para.align_justify"),
                                    align == "justify",
                                ),
                                Part::Gap,
                                b.small(
                                    "list-chevrons-up-down",
                                    "Interligne",
                                    menu(MenuId::LineSpacing),
                                    false,
                                ),
                                b.small(
                                    "paint-bucket",
                                    "Trame de fond",
                                    menu(MenuId::Color(ColorTarget::Shading)),
                                    false,
                                ),
                                b.small("grid-2x2", "Bordures", menu(MenuId::Borders), false),
                                b.small(
                                    "dialog-launcher",
                                    "Paragraphe…",
                                    dialog(DialogKind::Paragraph),
                                    false,
                                ),
                            ],
                        ])],
                    ),
                    group("Styles", "book-open", vec![Cell::Styles]),
                    group(
                        "Édition",
                        "search",
                        vec![b.stack(&[
                            ("search", "Rechercher", cmd("view.find")),
                            ("replace", "Remplacer", dialog(DialogKind::Replace)),
                            ("mouse-pointer-2", "Sélectionner", menu(MenuId::Select)),
                        ])],
                    ),
                ]
            }
            Tab::Insert => vec![
                group(
                    "Pages",
                    "file",
                    vec![b.stack(&[
                        ("file-text", "Page de garde", Action::None),
                        ("file-plus", "Page vierge", cmd("insert.blank_page")),
                        (
                            "separator-horizontal",
                            "Saut de page",
                            cmd("insert.page_break"),
                        ),
                    ])],
                ),
                group(
                    "Tableaux",
                    "table",
                    vec![b.big("table", "Tableau", menu(MenuId::Table))],
                ),
                group(
                    "Illustrations",
                    "image",
                    vec![
                        b.big("image", "Images", menu(MenuId::Picture)),
                        b.stack(&[
                            ("shapes", "Formes", Action::None),
                            ("lightbulb", "Icônes", Action::None),
                            ("chart-column", "Graphique", Action::None),
                        ]),
                    ],
                ),
                group(
                    "Cours",
                    "book-bookmark",
                    vec![
                        b.big("book-bookmark", "Définition", callout("definition")),
                        b.big("sigma", "Formule\nà retenir", callout("formula")),
                        b.stack(&[
                            ("circle-alert", "Attention", callout("warning")),
                            ("pencil-line", "Exercice", callout("exercise")),
                            ("check-check", "Correction", callout("solution")),
                        ]),
                        b.stack(&[
                            ("quote", "Citation", callout("quote")),
                            ("hash", "Section", dialog(DialogKind::SectionTitle)),
                            (
                                "panel-top",
                                "En-tête de leçon",
                                dialog(DialogKind::LessonHeader),
                            ),
                        ]),
                    ],
                ),
                group(
                    "Liens",
                    "link",
                    vec![b.stack(&[
                        ("link", "Lien", dialog(DialogKind::Link)),
                        ("book-open", "Signet", Action::None),
                        ("file-output", "Renvoi", Action::None),
                    ])],
                ),
                group(
                    "Commentaires",
                    "message-square-plus",
                    vec![b.big(
                        "message-square-plus",
                        "Commentaire",
                        dialog(DialogKind::Comment),
                    )],
                ),
                group(
                    "En-tête et pied de page",
                    "panel-top",
                    vec![b.stack(&[
                        ("panel-top", "En-tête", menu(MenuId::Header)),
                        ("panel-bottom", "Pied de page", menu(MenuId::Footer)),
                        ("hash", "Numéro de page", menu(MenuId::PageNumber)),
                    ])],
                ),
                group(
                    "Texte",
                    "type",
                    vec![
                        b.stack(&[
                            ("square", "Zone de texte", Action::None),
                            ("file-text", "QuickPart", menu(MenuId::QuickPart)),
                            ("type", "WordArt", Action::None),
                        ]),
                        b.stack(&[
                            ("a-arrow-up", "Lettrine", Action::None),
                            ("calendar", "Date et heure", cmd("insert.date")),
                            ("code", "Code", cmd("insert.code")),
                        ]),
                    ],
                ),
                group(
                    "Symboles",
                    "omega",
                    vec![
                        b.big("square-sigma", "Équation", cmd("equation.toggle")),
                        b.big("omega", "Symbole", menu(MenuId::Symbol)),
                        b.big("smile", "Emoji", menu(MenuId::Emoji)),
                    ],
                ),
            ],
            Tab::Draw => vec![
                group(
                    "Outils de dessin",
                    "pen",
                    vec![
                        b.off("mouse-pointer-2", "Sélectionner"),
                        b.off("eraser", "Gomme"),
                        b.off("pen", "Stylo"),
                        b.off("highlighter", "Surligneur"),
                    ],
                ),
                group(
                    "Convertir",
                    "square-sigma",
                    vec![b.off("square-sigma", "Encre en\néquation")],
                ),
                group("Insérer", "frame", vec![b.off("frame", "Zone de\ndessin")]),
            ],
            Tab::Design => vec![
                group(
                    "Mise en forme du document",
                    "palette",
                    vec![
                        b.off("palette", "Thèmes"),
                        b.off("book-open", "Jeux de\nstyles"),
                        b.stack(&[
                            ("droplet", "Couleurs", Action::None),
                            ("type", "Polices", Action::None),
                            ("list-chevrons-up-down", "Espacement", Action::None),
                        ]),
                    ],
                ),
                group(
                    "Arrière-plan de page",
                    "paint-bucket",
                    vec![
                        b.off("stamp", "Filigrane"),
                        b.big(
                            "paint-bucket",
                            "Couleur\nde page",
                            menu(MenuId::Color(ColorTarget::Page)),
                        ),
                        b.off("square-dashed", "Bordures\nde page"),
                    ],
                ),
            ],
            Tab::Layout => vec![
                group(
                    "Mise en page",
                    "file-text",
                    vec![
                        b.big("frame", "Marges", menu(MenuId::Margins)),
                        b.big(
                            if page.orientation.is_some() {
                                "rectangle-horizontal"
                            } else {
                                "rectangle-vertical"
                            },
                            "Orientation",
                            menu(MenuId::Orientation),
                        ),
                        b.big("file", "Taille", menu(MenuId::PageSize)),
                        b.big("columns-3", "Colonnes", menu(MenuId::Columns)),
                        b.stack(&[
                            (
                                "separator-horizontal",
                                "Sauts de page",
                                menu(MenuId::Breaks),
                            ),
                            ("list-ordered", "Numéros de ligne", Action::None),
                            ("remove-formatting", "Coupure de mots", Action::None),
                        ]),
                        b.stack(&[(
                            "pencil-line",
                            "Personnaliser…",
                            dialog(DialogKind::PageSetup),
                        )]),
                    ],
                ),
                group(
                    "Paragraphe",
                    "pilcrow",
                    vec![b.stack(&[
                        (
                            "list-indent-increase",
                            "Retraits…",
                            dialog(DialogKind::Paragraph),
                        ),
                        (
                            "list-chevrons-up-down",
                            "Espacement…",
                            dialog(DialogKind::Paragraph),
                        ),
                    ])],
                ),
                group(
                    "Organiser",
                    "layers",
                    vec![
                        b.off("move", "Position"),
                        b.big("text-wrap", "Habillage", on_picture(menu(MenuId::Wrap))),
                        b.stack(&[
                            ("layers", "Avancer", Action::None),
                            ("group", "Grouper", Action::None),
                            ("rotate-cw", "Rotation", on_picture(menu(MenuId::Turn))),
                        ]),
                    ],
                ),
            ],
            Tab::References => vec![
                group(
                    "Table des matières",
                    "table-of-contents",
                    vec![b.big("table-of-contents", "Table des\nmatières", cmd("refs.toc"))],
                ),
                group(
                    "Notes de bas de page",
                    "footprints",
                    vec![
                        b.big(
                            "footprints",
                            "Note de bas\nde page",
                            dialog(DialogKind::Footnote),
                        ),
                        b.stack(&[("list-end", "Note de fin", dialog(DialogKind::Endnote))]),
                    ],
                ),
                group(
                    "Citations et bibliographie",
                    "quote",
                    vec![
                        b.off("quote", "Insérer une\ncitation"),
                        b.off("book-open", "Bibliographie"),
                    ],
                ),
                group(
                    "Légendes",
                    "captions",
                    vec![b.big(
                        "captions",
                        "Insérer une\nlégende",
                        dialog(DialogKind::Caption),
                    )],
                ),
                group(
                    "Index",
                    "tags",
                    vec![b.off("tags", "Entrée"), b.off("list", "Insérer\nl’index")],
                ),
            ],
            Tab::Mailings => vec![
                group(
                    "Créer",
                    "mail",
                    vec![b.off("mail", "Enveloppes"), b.off("tags", "Étiquettes")],
                ),
                group(
                    "Démarrer la fusion et le publipostage",
                    "file-output",
                    vec![
                        b.off("file-output", "Démarrer la\nfusion"),
                        b.off("list", "Destinataires"),
                    ],
                ),
                group(
                    "Champs d’écriture et d’insertion",
                    "brackets",
                    vec![
                        b.off("brackets", "Bloc\nd’adresse"),
                        b.off("hash", "Champ de\nfusion"),
                    ],
                ),
                group(
                    "Terminer",
                    "check",
                    vec![b.off("check", "Terminer et\nfusionner")],
                ),
            ],
            Tab::Review => vec![
                group(
                    "Vérification",
                    "spell-check",
                    vec![
                        b.big("spell-check", "Orthographe", cmd("review.spelling")),
                        b.big("book-open", "Langue", menu(MenuId::Language)),
                        b.big(
                            "replace",
                            "Correction\nautomatique",
                            cmd("review.autocorrect"),
                        ),
                        b.off("book-open", "Dictionnaire\ndes synonymes"),
                    ],
                ),
                group(
                    "Commentaires",
                    "message-square",
                    vec![
                        b.big(
                            "message-square-plus",
                            "Nouveau\ncommentaire",
                            dialog(DialogKind::Comment),
                        ),
                        b.big("message-square-x", "Supprimer", menu(MenuId::Comments)),
                    ],
                ),
                group(
                    "Suivi",
                    "file-diff",
                    vec![b.off("file-diff", "Suivi des\nmodifications")],
                ),
                group(
                    "Modifications",
                    "check",
                    vec![b.off("check", "Accepter"), b.off("x", "Refuser")],
                ),
                group(
                    "Comparer",
                    "git-compare",
                    vec![b.off("git-compare", "Comparer")],
                ),
                group(
                    "Protéger",
                    "lock",
                    vec![b.off("lock", "Restreindre la\nmodification")],
                ),
            ],
            Tab::Equation => {
                let structures = maths::categories()
                    .iter()
                    .enumerate()
                    .map(|(i, category)| {
                        let mut btn = b.btn("", category.short, menu(MenuId::Structure(i as u8)));
                        btn.preview = Some(maths::preview(&category.icon));
                        btn.tip = category.name.into();
                        Cell::Big(btn)
                    })
                    .collect();
                let in_math = ed.in_equation();
                let only = |a: Action| if in_math { a } else { Action::None };
                vec![
                    group(
                        "Outils",
                        "square-sigma",
                        vec![
                            b.big("square-sigma", "Équation", cmd("equation.toggle")),
                            b.stack(&[
                                (
                                    "square",
                                    "En ligne ou hors texte",
                                    only(cmd("equation.display")),
                                ),
                                ("type", "Professionnel", only(cmd("equation.professional"))),
                                ("code", "Linéaire", only(cmd("equation.linear"))),
                            ]),
                            b.stack(&[("case-sensitive", "Texte normal", {
                                let selected = in_math && !ed.selection().is_caret();
                                if selected {
                                    cmd("equation.normal_text")
                                } else {
                                    Action::None
                                }
                            })]),
                        ],
                    ),
                    group("Symboles", "omega", vec![Cell::Symbols]),
                    group("Structures", "brackets", structures),
                    group(
                        "Matrice",
                        "grid-2x2",
                        vec![
                            b.stack(&[
                                ("plus", "Ligne", only(cmd("equation.row_add"))),
                                ("minus", "Ligne", only(cmd("equation.row_delete"))),
                            ]),
                            b.stack(&[
                                ("plus", "Colonne", only(cmd("equation.column_add"))),
                                ("minus", "Colonne", only(cmd("equation.column_delete"))),
                            ]),
                        ],
                    ),
                ]
            }
            Tab::TableDesign => vec![
                group(
                    "Options de style de tableau",
                    "table-properties",
                    vec![b.big(
                        "table-properties",
                        "Ligne\nd’en-tête",
                        cmd("table.header_row"),
                    )],
                ),
                group(
                    "Styles de tableau",
                    "paint-bucket",
                    vec![b.big(
                        "paint-bucket",
                        "Trame de\nfond",
                        menu(MenuId::Color(ColorTarget::Cell)),
                    )],
                ),
                group(
                    "Bordures",
                    "grid-2x2",
                    vec![b.big("grid-2x2", "Bordures", menu(MenuId::CellBorders))],
                ),
            ],
            Tab::TableLayout => vec![
                group(
                    "Lignes et colonnes",
                    "table",
                    vec![
                        b.big("trash", "Supprimer", menu(MenuId::TableDelete)),
                        b.stack(&[
                            ("chevron-up", "Insérer au-dessus", cmd("table.row_above")),
                            ("chevron-down", "Insérer en dessous", cmd("table.row_below")),
                        ]),
                        b.stack(&[
                            (
                                "list-indent-decrease",
                                "Insérer à gauche",
                                cmd("table.column_left"),
                            ),
                            (
                                "list-indent-increase",
                                "Insérer à droite",
                                cmd("table.column_right"),
                            ),
                        ]),
                    ],
                ),
                group(
                    "Fusionner",
                    "table-properties",
                    vec![b.big(
                        "columns-3",
                        "Fusionner les\ncellules",
                        cmd("table.merge_right"),
                    )],
                ),
            ],
        }
    }

    /// Les onglets affichés : les neuf de son Word, plus les onglets contextuels.
    pub(crate) fn tabs(&self) -> Vec<Tab> {
        let mut tabs = Tab::FIXED.to_vec();
        if self.editor.in_equation() || self.tab == Tab::Equation {
            tabs.push(Tab::Equation);
        }
        if self.editor.is_in_table() {
            tabs.extend([Tab::TableDesign, Tab::TableLayout]);
        }
        if self.editor.selected_image().is_some() {
            tabs.push(Tab::Picture);
        }
        tabs
    }

    pub(crate) fn ribbon_area(&mut self, s: &mut Scene) {
        let top = theme::TITLE_H;
        let w = self.width;
        s.c.rect(R::new(0.0, top, w, theme::TABS_H), theme::PAPER);
        let mut x = 8.0;
        let tabs = self.tabs();
        // Fenêtre étroite : les marges des onglets se resserrent pour que tous restent atteignables,
        // l'onglet contextuel compris.
        let mut bold = Font::new(theme::UI, 12.5);
        bold.bold = true;
        let names: f32 = tabs.iter().map(|t| s.c.text.width(t.name(), bold)).sum();
        let count = tabs.len() as f32;
        let pad = ((w - 50.0 - names) / count - 2.0).clamp(6.0, 24.0);
        for tab in tabs {
            let active = tab == self.tab;
            let contextual = matches!(
                tab,
                Tab::Equation | Tab::TableDesign | Tab::TableLayout | Tab::Picture
            );
            let mut font = Font::new(theme::UI, 12.5);
            font.bold = active;
            // La largeur est celle du gras : rien ne bouge quand on change d'onglet.
            let tw = s.c.text.width(tab.name(), font.bold()) + pad;
            let r = R::new(x, top + 3.0, tw, theme::TABS_H - 6.0);
            s.backdrop(r, true, false);
            let color = if contextual {
                theme::ROSE
            } else if active {
                theme::NAVY
            } else {
                theme::SLATE
            };
            s.c.text_center(
                tab.name(),
                x + tw / 2.0,
                top + theme::TABS_H / 2.0,
                font,
                color,
            );
            if active {
                let color = if contextual { theme::ROSE } else { theme::NAVY };
                s.c.rect(
                    R::new(x + pad / 2.0, top + theme::TABS_H - 3.0, tw - pad, 3.0),
                    color,
                );
            }
            let action = Action::Ui(Ui::Tab(tab));
            s.hit(r, action, format!("tab:{}", tab.name()), "");
            x += tw + 2.0;
        }
        let chevron = R::new(w - 34.0, top + 5.0, 26.0, 24.0);
        s.backdrop(chevron, true, false);
        let icon = if self.ribbon {
            "chevron-up"
        } else {
            "chevron-down"
        };
        s.c.icon(icon, chevron.x + 6.0, chevron.y + 5.0, 14.0, theme::SLATE);
        s.hit(
            chevron,
            cmd("view.ribbon"),
            "view.ribbon",
            "Afficher ou masquer le ruban (Ctrl+F1)",
        );
        let mut bottom = top + theme::TABS_H;
        s.c.rect(
            R::new(0.0, bottom - s.c.hairline(), w, s.c.hairline()),
            theme::LINE,
        );
        if !self.ribbon {
            return;
        }
        s.c.rect(R::new(0.0, bottom, w, theme::RIBBON_H), theme::PAPER);
        s.hit(
            R::new(0.0, bottom, w, theme::RIBBON_H),
            Action::Ui(Ui::Nothing),
            "ruban",
            "",
        );
        let groups = self.groups(self.tab);
        let (collapsed, cards) = self.fit(s, &groups, w - 12.0);
        let mut x = 6.0;
        for (i, g) in groups.iter().enumerate() {
            let gw = if collapsed[i] {
                let gw = collapsed_width(s, g.title);
                let r = R::new(x + 2.0, bottom + 4.0, gw - 4.0, BODY_H);
                let m = MenuId::Group(i as u8);
                s.backdrop(r, true, self.menu == Some(m));
                s.c.icon(
                    g.icon,
                    r.x + r.w / 2.0 - 12.0,
                    r.y + 14.0,
                    24.0,
                    theme::NAVY,
                );
                s.c.text_center(
                    short_title(g.title),
                    r.x + r.w / 2.0,
                    r.y + 54.0,
                    Font::new(theme::UI, 11.5),
                    theme::INK,
                );
                s.chevron(r.x + r.w / 2.0 - 5.0, r.y + 70.0, theme::SLATE);
                s.hit(r, menu(m), m.name(), g.title);
                gw
            } else {
                let gw = self.group_width(s, g, cards);
                self.draw_group(s, g, x, bottom + 4.0, cards);
                let font = Font::new(theme::MONO, GROUP_TITLE);
                let mut title = g.title.to_uppercase();
                // Un titre trop long pour un groupe étroit prend sa forme courte.
                if s.c.text.width(&title, font) > gw - 4.0 {
                    title = short_title(g.title).to_uppercase();
                }
                {
                    s.c.text_center(
                        &title,
                        x + gw / 2.0,
                        bottom + theme::RIBBON_H - 10.0,
                        font,
                        theme::SLATE,
                    );
                }
                gw
            };
            x += gw;
            // Un filet entre deux groupes, pas après le dernier.
            if i + 1 < groups.len() {
                s.c.rect(
                    R::new(x, bottom + 10.0, s.c.hairline(), theme::RIBBON_H - 20.0),
                    theme::LINE,
                );
            }
            x += s.c.hairline() + 4.0;
        }
        bottom += theme::RIBBON_H;
        s.c.rect(
            R::new(0.0, bottom - s.c.hairline(), w, s.c.hairline()),
            theme::RULE,
        );
    }

    /// Quels groupes replier et combien de styles montrer pour tenir dans `avail`.
    fn fit(&self, s: &mut Scene, groups: &[Group], avail: f32) -> (Vec<bool>, usize) {
        let mut collapsed = vec![false; groups.len()];
        let mut cards = GALLERY.len().min(9);
        let has_styles = groups
            .iter()
            .any(|g| g.cells.iter().any(|c| matches!(c, Cell::Styles)));
        loop {
            let total: f32 = groups
                .iter()
                .zip(&collapsed)
                .map(|(g, c)| {
                    5.0 + if *c {
                        collapsed_width(s, g.title)
                    } else {
                        self.group_width(s, g, cards)
                    }
                })
                .sum();
            if total <= avail {
                break;
            }
            if has_styles && cards > 3 {
                cards -= 1;
                continue;
            }
            match collapsed.iter().rposition(|c| !c) {
                Some(i) => collapsed[i] = true,
                None => break,
            }
        }
        (collapsed, cards)
    }

    pub(crate) fn group_width(&self, s: &mut Scene, g: &Group, cards: usize) -> f32 {
        let w: f32 = g.cells.iter().map(|c| cell_width(s, c, cards)).sum::<f32>() + 8.0;
        // Un titre court sous un groupe étroit ne doit pas être coupé.
        let title =
            s.c.text
                .width(&g.title.to_uppercase(), Font::new(theme::MONO, GROUP_TITLE));
        w.max(title.min(120.0) + 10.0)
    }

    pub(crate) fn draw_group(&mut self, s: &mut Scene, g: &Group, x: f32, y: f32, cards: usize) {
        let gw = self.group_width(s, g, cards);
        let cells: f32 = g.cells.iter().map(|c| cell_width(s, c, cards)).sum();
        let mut x = x + (gw - cells) / 2.0;
        for cell in &g.cells {
            let cw = cell_width(s, cell, cards);
            match cell {
                Cell::Big(b) => big(s, b, R::new(x, y, cw, BODY_H), self.menu),
                Cell::Stack(items) => {
                    let h = BODY_H / 3.0;
                    for (i, b) in items.iter().enumerate() {
                        row(s, b, R::new(x, y + i as f32 * h, cw, h - 2.0), self.menu);
                    }
                }
                Cell::Rows(rows) => {
                    for (i, parts) in rows.iter().enumerate() {
                        let mut px = x;
                        let py = y + 12.0 + i as f32 * 38.0;
                        for part in parts {
                            let pw = part_width(part);
                            self.part(s, part, R::new(px, py, pw, 28.0));
                            px += pw;
                        }
                    }
                }
                Cell::Styles => self.style_gallery(s, R::new(x, y + 8.0, cw, 74.0), cards),
                Cell::Symbols => self.symbol_gallery(s, x, y),
            }
            x += cw;
        }
    }

    fn part(&mut self, s: &mut Scene, part: &Part, r: R) {
        match part {
            Part::Gap => {}
            Part::Btn(b) => {
                let enabled = b.action != Action::None;
                let r = if b.icon == "chevron-down" {
                    r
                } else {
                    r.inset(1.0)
                };
                let open = matches!(b.action, Action::Menu(m) if self.menu == Some(m));
                s.backdrop(r, enabled, b.on || open);
                let color = if enabled { theme::INK } else { theme::DISABLED };
                if b.icon == "chevron-down" {
                    s.chevron(r.x + r.w / 2.0 - 5.0, r.y + r.h / 2.0, color);
                } else {
                    let lift = if b.swatch.is_some() { 3.0 } else { 0.0 };
                    s.c.icon(
                        b.icon,
                        r.x + r.w / 2.0 - 8.0,
                        r.y + r.h / 2.0 - 8.0 - lift,
                        16.0,
                        color,
                    );
                    if let Some(c) = b.swatch {
                        s.c.rect(R::new(r.x + 5.0, r.bottom() - 6.0, r.w - 10.0, 3.0), c);
                    }
                }
                let name = match &b.action {
                    Action::Cmd(id, _) => (*id).to_string(),
                    Action::Menu(m) => m.name(),
                    _ => b.tip.clone(),
                };
                s.hit(r, b.action.clone(), name, b.tip.clone());
            }
            Part::Combo {
                width: _,
                value,
                menu: m,
                tip,
            } => {
                let r = R::new(r.x + 1.0, r.y + 1.0, r.w - 4.0, r.h - 2.0);
                s.c.round(
                    r,
                    4.0,
                    if s.hovered(r) {
                        theme::HOVER
                    } else {
                        theme::PAPER
                    },
                );
                s.c.frame(r, 4.0, theme::RULE);
                s.c.text_clipped(
                    value,
                    r.x + 8.0,
                    r.y + r.h / 2.0,
                    r.w - 26.0,
                    Font::new(theme::UI, 12.0),
                    theme::INK,
                );
                s.chevron(r.right() - 15.0, r.y + r.h / 2.0, theme::SLATE);
                s.hit(r, Action::Menu(*m), m.name(), *tip);
            }
        }
    }

    fn style_gallery(&mut self, s: &mut Scene, r: R, cards: usize) {
        let (_, _, current) = self.current_format();
        // La galerie suit le style courant.
        let at = GALLERY.iter().position(|g| *g == current).unwrap_or(0);
        let from = at.saturating_sub(cards - 1).min(GALLERY.len() - cards);
        for (i, id) in GALLERY[from..from + cards].iter().enumerate() {
            let card = R::new(r.x + i as f32 * CARD_W, r.y, CARD_W - 4.0, r.h);
            self.style_card(s, id, card, *id == current);
        }
        let more = R::new(r.x + cards as f32 * CARD_W, r.y, 18.0, r.h);
        let m = MenuId::Styles;
        s.backdrop(more, true, self.menu == Some(m));
        s.c.frame(more, 4.0, theme::LINE);
        s.chevron(more.x + 4.0, more.y + more.h / 2.0, theme::SLATE);
        s.hit(more, menu(m), m.name(), "Tous les styles");
    }

    /// Une vignette de style : un aperçu dans les couleurs et la police du style, et son nom.
    pub(crate) fn style_card(&mut self, s: &mut Scene, id: &str, r: R, current: bool) {
        let sheet = &self.editor.doc.styles;
        let Some(style) = sheet.styles.get(id) else {
            return;
        };
        let name = style.name.clone();
        let mut block = cahier_core::Block::paragraph(id, Vec::new());
        // La puce se verrait mal dans la vignette : seulement la police.
        block.list = None;
        let (par, text) = sheet.resolve_par(&block);
        let color = |c: &Option<String>| {
            c.as_deref()
                .and_then(|c| sheet.color(c))
                .map(|[r, g, b]| [r, g, b, 255])
        };
        let ink = color(&text.color).unwrap_or(theme::INK);
        let fill = color(&par.shading);
        let border = par.border.clone();
        let family = text.font.clone().unwrap_or_else(|| theme::UI.into());
        if current {
            s.c.round(r, 4.0, theme::PRESSED);
        } else if s.hovered(r) {
            s.c.round(r, 4.0, theme::HOVER);
        }
        s.c.frame(r, 4.0, if current { theme::NAVY } else { theme::LINE });
        let sample = R::new(r.x + 8.0, r.y + 10.0, r.w - 16.0, 34.0);
        if let Some(fill) = fill {
            s.c.rect(sample, fill);
        }
        if let Some(b) = &border {
            let edge = |s: &mut Scene, side: &Option<cahier_core::model::Border>, q: R| {
                if let Some(side) = side
                    && let Some([cr, cg, cb]) = sheet.color(&side.color)
                {
                    let c = [cr, cg, cb, 255];
                    if side.style == "dashed" {
                        let (cx, cy) = (q.x + q.w / 2.0, q.y + q.h / 2.0);
                        if q.w > q.h {
                            s.c.dashed((q.x, cy), (q.right(), cy), c);
                        } else {
                            s.c.dashed((cx, q.y), (cx, q.bottom()), c);
                        }
                    } else {
                        s.c.rect(q, c);
                    }
                }
            };
            let t = |w: f64| (w as f32).clamp(1.0, 3.0);
            let w = |b: &Option<cahier_core::model::Border>| b.as_ref().map_or(1.0, |b| t(b.width));
            edge(s, &b.top, R::new(sample.x, sample.y, sample.w, w(&b.top)));
            edge(
                s,
                &b.bottom,
                R::new(
                    sample.x,
                    sample.bottom() - w(&b.bottom),
                    sample.w,
                    w(&b.bottom),
                ),
            );
            edge(s, &b.left, R::new(sample.x, sample.y, w(&b.left), sample.h));
            edge(
                s,
                &b.right,
                R::new(
                    sample.right() - w(&b.right),
                    sample.y,
                    w(&b.right),
                    sample.h,
                ),
            );
        }
        let size = (text.size.unwrap_or(11.0) as f32).clamp(9.0, 17.0);
        let font = Font {
            family: &family,
            size,
            bold: text.b == Some(true),
            italic: text.i == Some(true),
        };
        let preview = if text.caps == Some(true) {
            "AABBCC"
        } else {
            "AaBbCc"
        };
        s.c.push_clip(sample);
        s.c.text_center(
            preview,
            sample.x + sample.w / 2.0,
            sample.y + sample.h / 2.0,
            font,
            ink,
        );
        s.c.pop_clip();
        let label = name.split(" - ").next().unwrap_or(&name).to_string();
        let font = Font::new(theme::UI, 11.0);
        let lw = s.c.text.width(&label, font).min(r.w - 8.0);
        s.c.text_clipped(
            &label,
            r.x + (r.w - lw) / 2.0,
            r.bottom() - 13.0,
            r.w - 8.0,
            font,
            theme::INK,
        );
        let action = Action::Cmd("style.apply", json!({"style": id}));
        s.hit(r, action, format!("style:{id}"), name);
    }

    fn symbol_gallery(&mut self, s: &mut Scene, x: f32, y: f32) {
        let cols = 8;
        for (i, ch) in maths::RIBBON_SYMBOLS.iter().enumerate() {
            let r = R::new(
                x + (i % cols) as f32 * 28.0,
                y + 2.0 + (i / cols) as f32 * 28.0,
                28.0,
                28.0,
            );
            s.backdrop(r, true, false);
            s.c.text_center(
                ch,
                r.x + 14.0,
                r.y + 13.0,
                Font::new(theme::MATH_UI, 17.0),
                theme::INK,
            );
            let action = Action::Cmd("equation.symbol", json!({"char": ch}));
            s.hit(r, action, format!("symbole:{ch}"), "");
        }
        let more = R::new(x + cols as f32 * 28.0 + 2.0, y + 2.0, 18.0, 84.0);
        let m = MenuId::MathSymbols;
        s.backdrop(more, true, self.menu == Some(m));
        s.c.frame(more, 4.0, theme::LINE);
        s.chevron(more.x + 4.0, more.y + more.h / 2.0, theme::SLATE);
        s.hit(more, menu(m), m.name(), "Tous les symboles");
    }
}

fn callout(kind: &str) -> Action {
    Action::Cmd("insert.callout", json!({"kind": kind}) as Value)
}

pub fn number(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{v:.0}")
    } else {
        format!("{v}").replace('.', ",")
    }
}

fn short_title(title: &str) -> &str {
    match title {
        "En-tête et pied de page" => "En-tête",
        "Mise en forme du document" => "Thèmes",
        "Arrière-plan de page" => "Arrière-plan",
        "Table des matières" => "Table",
        "Notes de bas de page" => "Notes",
        "Citations et bibliographie" => "Citations",
        "Démarrer la fusion et le publipostage" => "Fusion",
        "Champs d’écriture et d’insertion" => "Champs",
        "Options de style de tableau" => "Options",
        t => t,
    }
}

fn collapsed_width(s: &mut Scene, title: &str) -> f32 {
    s.c.text
        .width(short_title(title), Font::new(theme::UI, 11.5))
        .max(40.0)
        + 18.0
}

fn part_width(p: &Part) -> f32 {
    match p {
        Part::Btn(b) if b.icon == "chevron-down" => 14.0,
        Part::Btn(_) => 28.0,
        Part::Combo { width, .. } => *width,
        Part::Gap => 10.0,
    }
}

fn cell_width(s: &mut Scene, cell: &Cell, cards: usize) -> f32 {
    let font = Font::new(theme::UI, 11.5);
    match cell {
        Cell::Big(b) => {
            b.label
                .split('\n')
                .map(|l| s.c.text.width(l, font))
                .fold(34.0, f32::max)
                + 12.0
        }
        Cell::Stack(items) => items
            .iter()
            .map(|b| {
                let chevron = if matches!(b.action, Action::Menu(_)) {
                    14.0
                } else {
                    0.0
                };
                s.c.text.width(b.label, font) + 36.0 + chevron
            })
            .fold(0.0, f32::max),
        Cell::Rows(rows) => rows
            .iter()
            .map(|r| r.iter().map(part_width).sum())
            .fold(0.0, f32::max),
        Cell::Styles => cards as f32 * CARD_W + 18.0,
        Cell::Symbols => 8.0 * 28.0 + 22.0,
    }
}

fn button_name(b: &Btn) -> String {
    match &b.action {
        Action::Cmd("insert.callout", p) => format!("encadré:{}", p["kind"].as_str().unwrap_or("")),
        Action::Cmd(id, _) => (*id).to_string(),
        Action::Menu(m) => m.name(),
        _ => b.label.replace('\n', " "),
    }
}

/// Grand bouton : icône au-dessus, une ou deux lignes dessous.
fn big(s: &mut Scene, b: &Btn, r: R, open: Option<MenuId>) {
    let enabled = b.action != Action::None;
    let is_menu = matches!(b.action, Action::Menu(_));
    let r = R::new(r.x + 1.0, r.y, r.w - 2.0, r.h);
    let pressed = b.on || matches!(b.action, Action::Menu(m) if open == Some(m));
    s.backdrop(r, enabled, pressed);
    let color = if enabled {
        theme::NAVY
    } else {
        theme::DISABLED
    };
    let cx = r.x + r.w / 2.0;
    if let Some(seq) = &b.preview {
        maths::draw(
            s,
            seq,
            R::new(r.x + 3.0, r.y + 6.0, r.w - 6.0, 40.0),
            15.0,
            theme::NAVY,
        );
    } else {
        s.c.icon(b.icon, cx - 13.0, r.y + 10.0, 26.0, color);
    }
    let text = if enabled { theme::INK } else { theme::DISABLED };
    let font = Font::new(theme::UI, 11.5);
    let lines: Vec<&str> = b.label.split('\n').collect();
    for (i, line) in lines.iter().enumerate() {
        s.c.text_center(line, cx, r.y + 54.0 + i as f32 * 14.0, font, text);
    }
    if is_menu {
        s.chevron(
            cx - 5.0,
            r.y + 54.0 + lines.len() as f32 * 14.0 + 1.0,
            theme::SLATE,
        );
    }
    s.hit(r, b.action.clone(), button_name(b), b.tip.clone());
}

/// Petit bouton avec son libellé à droite.
fn row(s: &mut Scene, b: &Btn, r: R, open: Option<MenuId>) {
    let enabled = b.action != Action::None;
    let r = R::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 1.0);
    let pressed = b.on || matches!(b.action, Action::Menu(m) if open == Some(m));
    s.backdrop(r, enabled, pressed);
    let (icon, text) = if enabled {
        (theme::NAVY, theme::INK)
    } else {
        (theme::DISABLED, theme::DISABLED)
    };
    let cy = r.y + r.h / 2.0;
    s.c.icon(b.icon, r.x + 6.0, cy - 8.0, 16.0, icon);
    let w =
        s.c.text(b.label, r.x + 28.0, cy, Font::new(theme::UI, 11.5), text);
    if matches!(b.action, Action::Menu(_)) {
        s.chevron(r.x + 31.0 + w, cy, theme::SLATE);
    }
    s.hit(r, b.action.clone(), button_name(b), b.tip.clone());
}
