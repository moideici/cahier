//! Menus déroulants : listes, couleurs, grille de tableau, symboles, structures, styles.

use serde_json::{Value, json};

use super::dialogs::DialogKind;
use super::maths;
use super::ribbon::GALLERY;
use super::{Action, Scene, Tab, Ui, cmd};
use crate::App;
use crate::canvas::{Font, R};
use crate::picture::PictureAction;
use crate::proofing::{SpellAction, note_lines};
use crate::theme::{self, Rgba};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorTarget {
    Text,
    Highlight,
    Shading,
    Page,
    Cell,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuId {
    Font,
    Size,
    Case,
    Underline,
    Color(ColorTarget),
    LineSpacing,
    Borders,
    CellBorders,
    Styles,
    Select,
    Table,
    TableDelete,
    Header,
    Footer,
    PageNumber,
    QuickPart,
    Symbol,
    Emoji,
    /// Corrections du mot souligné.
    Spelling,
    Language,
    Margins,
    Orientation,
    PageSize,
    Columns,
    Breaks,
    Comments,
    MathSymbols,
    Structure(u8),
    /// Groupe replié quand la fenêtre est étroite.
    Group(u8),
    /// Clic droit.
    Context,
    /// Insérer une image : d’où ?
    Picture,
    Wrap,
    ImageAlign,
    Turn,
    /// Le pourcentage de la barre d'état.
    Zoom,
}

impl MenuId {
    pub fn name(self) -> String {
        format!("menu:{self:?}")
    }
}

struct Entry {
    icon: &'static str,
    label: String,
    action: Action,
    checked: bool,
    /// Le libellé s'écrit dans cette police.
    font: Option<String>,
    hint: &'static str,
    /// Ligne d'explication : petite, sans action.
    note: bool,
}

enum Body {
    List(Vec<Entry>),
    Colors {
        target: ColorTarget,
        none: &'static str,
    },
    TablePicker,
    Symbols(Vec<(&'static str, Vec<String>)>, &'static str),
    Structures(u8),
    Styles,
    Emoji,
    Group(u8),
}

fn entry(label: impl Into<String>, action: Action) -> Entry {
    Entry {
        icon: "",
        label: label.into(),
        action,
        checked: false,
        font: None,
        hint: "",
        note: false,
    }
}

fn with(id: &'static str, params: Value) -> Action {
    Action::Cmd(id, params)
}

/// Couleurs de la charte, puis quelques couleurs usuelles.
const CHARTER_COLORS: [(&str, &str); 9] = [
    ("Bleu nuit", "@accent1"),
    ("Rose", "@accent2"),
    ("Encre", "@ink"),
    ("Gris ardoise", "@muted"),
    ("Rose pâle", "@rosePale"),
    ("Lavande pâle", "@lavender"),
    ("Gris du filet", "@rule"),
    ("Bleu des liens", "@link"),
    ("Blanc", "@paper"),
];
const STANDARD_COLORS: [(&str, &str); 9] = [
    ("Rouge foncé", "#C00000"),
    ("Rouge", "#FF0000"),
    ("Orange", "#FFC000"),
    ("Jaune", "#FFFF00"),
    ("Vert clair", "#92D050"),
    ("Vert", "#00B050"),
    ("Bleu clair", "#00B0F0"),
    ("Bleu", "#0070C0"),
    ("Violet", "#7030A0"),
];
const HIGHLIGHTS: [(&str, &str); 9] = [
    ("Jaune", "#FFFF00"),
    ("Vert vif", "#00FF00"),
    ("Turquoise", "#00FFFF"),
    ("Rose vif", "#FF00FF"),
    ("Jaune pâle", "#FFF2AB"),
    ("Vert pâle", "#D8F0C8"),
    ("Bleu pâle", "#D6E6F8"),
    ("Rose pâle", "#F8D7E2"),
    ("Gris", "#D9D9D9"),
];

const ROW: f32 = 28.0;
const NOTE: f32 = 16.0;

fn color_action(target: ColorTarget, color: Option<&str>) -> Action {
    let params = color.map_or(Value::Null, |c| json!({"color": c}));
    let id = match target {
        ColorTarget::Text => "format.color",
        ColorTarget::Highlight => "format.highlight",
        ColorTarget::Shading => "para.shading",
        ColorTarget::Page => "design.page_color",
        ColorTarget::Cell => "table.cell_fill",
    };
    Action::Cmd(id, params)
}

fn border(color: &str) -> Value {
    json!({"style": "single", "width": 0.75, "color": color, "space": 1.0})
}

impl App {
    fn menu_body(&mut self, menu: MenuId, families: &[String]) -> Body {
        let (par, marks, style) = self.current_format();
        let section = &self.editor.doc.sections[self.editor.section_index()];
        match menu {
            MenuId::Font => {
                let current = marks.font.unwrap_or_default();
                let theme_fonts = ["IBM Plex Sans", "Cambria", "IBM Plex Mono", "Cambria Math"];
                let mut names: Vec<String> = theme_fonts.iter().map(|s| (*s).into()).collect();
                names.extend(
                    families
                        .iter()
                        .filter(|f| !theme_fonts.contains(&f.as_str()))
                        .cloned(),
                );
                Body::List(
                    names
                        .into_iter()
                        .map(|n| Entry {
                            checked: n == current,
                            font: readable(&n).then(|| n.clone()),
                            action: with("format.font", json!({"name": n})),
                            label: n,
                            icon: "",
                            hint: "",
                            note: false,
                        })
                        .collect(),
                )
            }
            MenuId::Size => Body::List(
                [8.0, 9.0, 10.0, 10.5, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 24.0, 28.0, 36.0, 48.0, 72.0]
                    .into_iter()
                    .map(|v| {
                        let mut e = entry(super::ribbon::number(v).replace('.', ","), with("format.size", json!({"size": v})));
                        e.checked = marks.size.unwrap_or(11.0) == v;
                        e
                    })
                    .collect(),
            ),
            MenuId::Case => Body::List(
                [
                    ("Majuscule en début de phrase.", "sentence"),
                    ("minuscules", "lower"),
                    ("MAJUSCULES", "upper"),
                    ("Chaque Mot En Majuscule", "title"),
                    ("iNVERSER LA CASSE", "toggle"),
                ]
                .into_iter()
                .map(|(l, m)| entry(l, with("format.case", json!({"mode": m}))))
                .chain([
                    entry("Petites majuscules (style)", cmd("format.small_caps")),
                    entry("Majuscules (style)", cmd("format.caps")),
                    entry("Texte masqué", cmd("format.hidden")),
                ])
                .collect(),
            ),
            MenuId::Underline => Body::List(
                [("Simple", "single"), ("Double", "double"), ("Épais", "thick"), ("Pointillé", "dotted"), ("Tirets", "dash"), ("Ondulé", "wave")]
                    .into_iter()
                    .map(|(l, s)| entry(l, with("format.underline", json!({"style": s}))))
                    .collect(),
            ),
            MenuId::Color(target) => Body::Colors {
                target,
                none: match target {
                    ColorTarget::Text => "Automatique",
                    ColorTarget::Highlight => "Aucune couleur",
                    ColorTarget::Shading | ColorTarget::Cell => "Aucune trame",
                    ColorTarget::Page => "Blanc",
                },
            },
            MenuId::LineSpacing => {
                let mut list: Vec<Entry> = [1.0, 1.15, 1.25, 1.5, 2.0, 2.5, 3.0]
                    .into_iter()
                    .map(|v| {
                        let mut e = entry(super::ribbon::number(v), with("para.line_spacing", json!({"multiple": v})));
                        e.checked = par.line == Some(cahier_core::model::LineSpacing::Multiple(v));
                        e
                    })
                    .collect();
                list.push(entry("Ajouter un espace avant", with("para.spacing", json!({"before": 12}))));
                list.push(entry("Supprimer l’espace après", with("para.spacing", json!({"after": 0}))));
                list.push(entry("Options d’interligne…", Action::Ui(Ui::Dialog(DialogKind::Paragraph))));
                Body::List(list)
            }
            MenuId::Borders => {
                let one = |side: &str| with("para.borders", json!({"borders": {side: border("@ink")}}));
                let all = with(
                    "para.borders",
                    json!({"borders": {"top": border("@ink"), "bottom": border("@ink"), "left": border("@ink"), "right": border("@ink")}}),
                );
                Body::List(vec![
                    entry("Bordure inférieure", one("bottom")),
                    entry("Bordure supérieure", one("top")),
                    entry("Bordure gauche", one("left")),
                    entry("Bordure droite", one("right")),
                    entry("Encadrement", all),
                    entry("Bordure du style", cmd("para.borders")),
                    entry("Ligne horizontale", cmd("insert.horizontal_line")),
                ])
            }
            MenuId::CellBorders => {
                let all = with(
                    "table.cell_borders",
                    json!({"borders": {"top": border("@ink"), "bottom": border("@ink"), "left": border("@ink"), "right": border("@ink")}}),
                );
                Body::List(vec![
                    entry("Toutes les bordures", all),
                    entry("Bordure inférieure", with("table.cell_borders", json!({"borders": {"bottom": border("@accent1")}}))),
                    entry("Bordures du tableau", cmd("table.cell_borders")),
                ])
            }
            MenuId::Styles => Body::Styles,
            MenuId::Context => Body::List(Vec::new()),
            MenuId::Picture => Body::List(vec![
                entry("Cet appareil…", Action::Ui(Ui::Picture(PictureAction::FromFile))),
                entry(
                    "Presse-papiers",
                    Action::Ui(Ui::Picture(PictureAction::FromClipboard)),
                ),
                entry("Depuis un chemin…", Action::Ui(Ui::Dialog(DialogKind::Image))),
            ]),
            MenuId::Wrap => {
                let current = self.selected_wrap();
                Body::List(
                    [
                        ("Aligné sur le texte", "inline"),
                        ("Carré", "square"),
                        ("Haut et bas", "topBottom"),
                        ("Derrière le texte", "behind"),
                        ("Devant le texte", "front"),
                    ]
                    .into_iter()
                    .map(|(l, w)| {
                        let mut e = entry(l, Action::Ui(Ui::Picture(PictureAction::Wrap(w))));
                        e.checked = current == w;
                        e
                    })
                    .collect(),
                )
            }
            MenuId::ImageAlign => Body::List(
                [("Gauche", "left"), ("Centre", "center"), ("Droite", "right")]
                    .into_iter()
                    .map(|(l, a)| entry(l, Action::Ui(Ui::Picture(PictureAction::Align(a)))))
                    .collect(),
            ),
            MenuId::Turn => Body::List(
                [("90° à droite", 90), ("90° à gauche", -90), ("Redresser", 0)]
                    .into_iter()
                    .map(|(l, t)| entry(l, Action::Ui(Ui::Picture(PictureAction::Turn(t)))))
                    .collect(),
            ),
            MenuId::Zoom => {
                let current = self.zoom;
                let mut list: Vec<Entry> = [200, 150, 125, 100, 75, 50]
                    .into_iter()
                    .map(|v| {
                        let mut e = entry(format!("{v} %"), with("view.zoom", json!({"percent": v})));
                        e.checked = current == v as f32;
                        e
                    })
                    .collect();
                list.push(entry("Largeur de page", with("view.zoom", json!({"fit": "width"}))));
                list.push(entry("Page entière", with("view.zoom", json!({"fit": "page"}))));
                list.push(entry("Personnalisé…", Action::Ui(Ui::Dialog(DialogKind::Zoom))));
                Body::List(list)
            }
            MenuId::Emoji => Body::Emoji,
            MenuId::Spelling => Body::List(self.spelling_entries()),
            MenuId::Language => {
                let current = self.caret_language();
                let choices = [
                    ("Français", "fr-FR"),
                    ("Anglais", "en-US"),
                    ("Italien", "it-IT"),
                    ("Détecter la langue", ""),
                    ("Ne pas vérifier", "zxx"),
                ];
                Body::List(
                    choices
                        .into_iter()
                        .map(|(name, tag)| {
                            let missing =
                                !tag.is_empty() && tag != "zxx" && !self.has_dictionary(tag);
                            let label = if missing {
                                format!("{name} (dictionnaire absent)")
                            } else {
                                name.into()
                            };
                            let mut e = entry(label, Action::Ui(Ui::Language(tag)));
                            e.checked = current == name;
                            e
                        })
                        .collect(),
                )
            }
            MenuId::Select => Body::List(vec![entry("Sélectionner tout", cmd("edit.select_all"))]),
            MenuId::Table => Body::TablePicker,
            MenuId::TableDelete => Body::List(vec![
                entry("Supprimer les colonnes", cmd("table.delete_column")),
                entry("Supprimer les lignes", cmd("table.delete_row")),
                entry("Supprimer le tableau", cmd("table.delete")),
            ]),
            MenuId::Header => Body::List(vec![
                entry("Modifier l’en-tête", cmd("header.edit")),
                entry("Texte d’en-tête…", Action::Ui(Ui::Dialog(DialogKind::Header))),
            ]),
            MenuId::Footer => Body::List(vec![
                entry("Modifier le pied de page", cmd("footer.edit")),
                entry("Texte du pied de page…", Action::Ui(Ui::Dialog(DialogKind::Footer))),
            ]),
            MenuId::PageNumber => Body::List(vec![
                entry("Bas de page : Page 1", with("insert.page_number", json!({}))),
                entry("Bas de page : Page 1 / 3", with("insert.page_number", json!({"total": true}))),
                entry("Haut de page : Page 1", with("insert.page_number", json!({"header": true}))),
                entry("Position actuelle", with("insert.field", json!({"field": "page"}))),
            ]),
            MenuId::QuickPart => Body::List(vec![
                entry("Champ : numéro de page", with("insert.field", json!({"field": "page"}))),
                entry("Champ : nombre de pages", with("insert.field", json!({"field": "pages"}))),
                entry("Champ : date", with("insert.field", json!({"field": "date"}))),
            ]),
            MenuId::Symbol => Body::Symbols(
                vec![(
                    "Symboles",
                    "€ £ © ® ™ ° ± × ÷ µ « » “ ” ’ – — … • § ¶ † ← → ↔ ⇒ ⇔ ≤ ≥ ≠ ≈ ∞ π Δ Ω α β λ É È À Ç Œ œ Æ æ"
                        .split(' ')
                        .map(String::from)
                        .collect(),
                )],
                "insert.symbol",
            ),
            MenuId::MathSymbols => Body::Symbols(
                maths::SYMBOLS
                    .iter()
                    .map(|(t, s)| (*t, s.split(' ').map(String::from).collect()))
                    .collect(),
                "equation.symbol",
            ),
            MenuId::Margins => {
                let m = section.page.margins;
                Body::List(
                    [
                        ("Cours (2,16 cm)", "course", [61.2; 4]),
                        ("Normales (2,5 cm)", "normal", [70.9; 4]),
                        ("Étroites (1,27 cm)", "narrow", [36.0; 4]),
                        ("Moyennes", "moderate", [72.0, 54.0, 72.0, 54.0]),
                        ("Larges", "wide", [72.0, 144.0, 72.0, 144.0]),
                    ]
                    .into_iter()
                    .map(|(l, k, v)| {
                        let mut e = entry(l, with("page.margins", json!({"preset": k})));
                        e.checked = m == v;
                        e
                    })
                    .chain([entry("Marges personnalisées…", Action::Ui(Ui::Dialog(DialogKind::PageSetup)))])
                    .collect(),
                )
            }
            MenuId::Orientation => {
                let landscape = section.page.orientation.is_some();
                Body::List(
                    [("Portrait", "portrait", !landscape), ("Paysage", "landscape", landscape)]
                        .into_iter()
                        .map(|(l, o, on)| {
                            let mut e = entry(l, with("page.orientation", json!({"orientation": o})));
                            e.checked = on;
                            e
                        })
                        .collect(),
                )
            }
            MenuId::PageSize => {
                let size = section.page.size.as_str().unwrap_or("").to_string();
                Body::List(
                    [("A4", "A4"), ("A5", "A5"), ("Lettre", "letter")]
                        .into_iter()
                        .map(|(l, s)| {
                            let mut e = entry(l, with("page.size", json!({"size": s})));
                            e.checked = size == s;
                            e
                        })
                        .collect(),
                )
            }
            MenuId::Columns => {
                let count = section.page.columns.as_ref().map_or(1, |c| c.count);
                Body::List(
                    [("Une", 1), ("Deux", 2), ("Trois", 3)]
                        .into_iter()
                        .map(|(l, n)| {
                            let mut e = entry(l, with("page.columns", json!({"count": n})));
                            e.checked = count == n;
                            e
                        })
                        .collect(),
                )
            }
            MenuId::Breaks => Body::List(vec![
                entry("Page", cmd("insert.page_break")),
                entry("Section (page suivante)", cmd("page.section_break")),
                entry("Retour à la ligne", cmd("text.line_break")),
            ]),
            MenuId::Comments => {
                let ids: Vec<(String, String)> = self
                    .editor
                    .doc
                    .annotations
                    .as_ref()
                    .map(comments)
                    .unwrap_or_default();
                if ids.is_empty() {
                    let mut e = entry("Aucun commentaire", Action::None);
                    e.hint = "vide";
                    Body::List(vec![e])
                } else {
                    Body::List(
                        ids.into_iter()
                            .map(|(id, text)| entry(text, with("review.delete_comment", json!({"id": id}))))
                            .collect(),
                    )
                }
            }
            MenuId::Structure(i) => Body::Structures(i),
            MenuId::Group(i) => Body::Group(i),
        }
        .checked_style(&style)
    }

    /// Le menu ouvert, par-dessus tout le reste.
    pub(crate) fn popup(&mut self, s: &mut Scene) {
        let Some(menu) = self.menu else {
            return;
        };
        // Un clic à côté ferme le menu sans toucher à ce qui est dessous.
        s.hit(
            R::new(0.0, 0.0, self.width, self.height),
            Action::Ui(Ui::CloseMenu),
            "fond",
            "",
        );
        if menu == MenuId::Context {
            self.popup_context(s);
            return;
        }
        // Le bouton qui l'a ouvert reste cliquable pour le refermer.
        s.hit(self.menu_anchor, Action::Menu(menu), menu.name(), "");
        // Les polices du système : lues seulement pour leur menu.
        let families = if menu == MenuId::Font {
            s.c.text.families().to_vec()
        } else {
            Vec::new()
        };
        let body = self.menu_body(menu, &families);
        let anchor = self.menu_anchor;
        match body {
            Body::List(entries) => self.popup_list(s, anchor, entries),
            Body::Colors { target, none } => self.popup_colors(s, anchor, target, none),
            Body::TablePicker => self.popup_table(s, anchor),
            Body::Symbols(groups, command) => self.popup_symbols(s, anchor, &groups, command),
            Body::Structures(i) => self.popup_structures(s, anchor, i),
            Body::Styles => self.popup_styles(s, anchor),
            Body::Emoji => self.popup_emoji(s, anchor),
            Body::Group(i) => self.popup_group(s, anchor, i),
        }
    }

    /// Place un panneau sous son bouton, dans la fenêtre, et dessine son fond.
    pub(super) fn panel(&self, s: &mut Scene, anchor: R, w: f32, h: f32) -> R {
        let x = anchor.x.min(self.width - w - 6.0).max(6.0);
        let y = (anchor.bottom() + 3.0).min((self.height - h - 6.0).max(theme::TITLE_H));
        let r = R::new(x, y, w, h.min(self.height - y - 6.0));
        s.c.shadow(r, 6.0);
        s.c.round(r, 6.0, theme::PAPER);
        s.c.frame(r, 6.0, theme::RULE);
        s.hit(r, Action::Ui(Ui::Nothing), "panneau", "");
        r
    }

    fn popup_list(&mut self, s: &mut Scene, anchor: R, entries: Vec<Entry>) {
        let longest = entries
            .iter()
            .take(40)
            .map(|e| {
                let size = if e.note { 11.0 } else { 12.5 };
                s.c.text.width(&e.label, Font::new(theme::UI, size))
            })
            .fold(0.0, f32::max);
        let w = (longest + 56.0).clamp(anchor.w.max(120.0), 320.0);
        let height = |e: &Entry| if e.note { NOTE } else { ROW };
        let content = entries.iter().map(height).sum::<f32>() + 8.0;
        // Depuis la barre d'état, la liste s'ouvre vers le haut.
        let max = (self.height - anchor.bottom() - 12.0)
            .max(anchor.y - theme::TITLE_H - 12.0)
            .max(200.0);
        let r = self.panel(s, anchor, w, content.min(max));
        let scroll = self.menu_scroll.min((content - r.h).max(0.0));
        self.menu_scroll = scroll;
        s.c.push_clip(r.inset(1.0));
        let mut y = r.y + 4.0 - scroll;
        for e in entries {
            let row = R::new(r.x + 4.0, y, r.w - 8.0, height(&e));
            y += row.h;
            if row.bottom() < r.y || row.y > r.bottom() {
                continue;
            }
            if e.note {
                s.c.text_clipped(
                    &e.label,
                    row.x + 30.0,
                    row.y + NOTE / 2.0,
                    row.w - 36.0,
                    Font::new(theme::UI, 11.0),
                    theme::SLATE,
                );
                continue;
            }
            let enabled = e.action != Action::None;
            s.backdrop(row, enabled, false);
            let color = if enabled { theme::INK } else { theme::SLATE };
            if e.checked {
                s.c.icon("check", row.x + 8.0, row.y + 7.0, 14.0, theme::NAVY);
            } else if !e.icon.is_empty() {
                s.c.icon(e.icon, row.x + 8.0, row.y + 7.0, 14.0, theme::NAVY);
            }
            let family = e.font.clone().unwrap_or_else(|| theme::UI.into());
            s.c.text_clipped(
                &e.label,
                row.x + 30.0,
                row.y + ROW / 2.0,
                row.w - 36.0,
                Font::new(&family, 12.5),
                color,
            );
            // Seule la partie visible se clique.
            let top = row.y.max(r.y);
            let visible = R::new(row.x, top, row.w, row.bottom().min(r.bottom()) - top);
            let name = format!("item:{}", e.label);
            s.hit(visible, e.action, name, e.hint);
        }
        s.c.pop_clip();
        if content > r.h {
            let k = r.h / content;
            let thumb = R::new(r.right() - 6.0, r.y + scroll * k + 2.0, 3.0, r.h * k - 4.0);
            s.c.round(thumb, 1.5, theme::DISABLED);
        }
    }

    fn popup_colors(&mut self, s: &mut Scene, anchor: R, target: ColorTarget, none: &'static str) {
        let sets: Vec<(&str, &[(&str, &str)])> = if target == ColorTarget::Highlight {
            vec![("SURBRILLANCE", &HIGHLIGHTS)]
        } else {
            vec![
                ("CHARTE DES COURS", &CHARTER_COLORS),
                ("STANDARD", &STANDARD_COLORS),
            ]
        };
        let (cell, w) = (24.0, 9.0 * 24.0 + 20.0);
        let h = 44.0 + sets.len() as f32 * 48.0;
        let r = self.panel(s, anchor, w, h);
        let row = R::new(r.x + 6.0, r.y + 6.0, r.w - 12.0, ROW);
        s.backdrop(row, true, false);
        // Pastille de ce que donne le choix : encre, papier, ou barrée pour « aucune ».
        let chip = R::new(row.x + 6.0, row.y + 6.0, 16.0, 16.0);
        match target {
            ColorTarget::Text => s.c.round(chip, 3.0, theme::INK),
            _ => {
                s.c.round(chip, 3.0, theme::PAPER);
                s.c.frame(chip, 3.0, theme::DISABLED);
                if target != ColorTarget::Page {
                    let mut slash = vello_cpu::kurbo::BezPath::new();
                    slash.move_to((f64::from(chip.x + 3.0), f64::from(chip.bottom() - 3.0)));
                    slash.line_to((f64::from(chip.right() - 3.0), f64::from(chip.y + 3.0)));
                    s.c.stroke_path(&slash, 1.4, theme::ROSE);
                }
            }
        }
        s.c.text(
            none,
            row.x + 30.0,
            row.y + ROW / 2.0,
            Font::new(theme::UI, 12.5),
            theme::INK,
        );
        s.hit(
            row,
            color_action(target, None),
            format!("couleur:{none}"),
            "",
        );
        let mut y = row.bottom() + 4.0;
        for (title, colors) in sets {
            s.c.text(
                title,
                r.x + 10.0,
                y + 8.0,
                Font::new(theme::MONO, 8.5),
                theme::SLATE,
            );
            y += 18.0;
            for (i, (name, value)) in colors.iter().enumerate() {
                let q = R::new(r.x + 10.0 + i as f32 * cell, y, cell, cell);
                let rgb: Rgba = self
                    .editor
                    .doc
                    .styles
                    .color(value)
                    .map_or(theme::INK, |[r, g, b]| [r, g, b, 255]);
                s.c.round(q.inset(3.0), 2.0, rgb);
                s.c.frame(q.inset(3.0), 2.0, theme::RULE);
                if s.hovered(q) {
                    s.c.frame(q.inset(1.0), 3.0, theme::NAVY);
                }
                s.hit(
                    q,
                    color_action(target, Some(value)),
                    format!("couleur:{name}"),
                    *name,
                );
            }
            y += cell + 6.0;
        }
    }

    fn popup_table(&mut self, s: &mut Scene, anchor: R) {
        let (cols, rows, cell) = (10, 8, 22.0);
        let w = cols as f32 * cell + 20.0;
        let r = self.panel(s, anchor, w, rows as f32 * cell + 76.0);
        let (mut hr, mut hc) = self.table_hover;
        let grid = R::new(
            r.x + 10.0,
            r.y + 30.0,
            cols as f32 * cell,
            rows as f32 * cell,
        );
        if grid.contains(s.pointer.0, s.pointer.1) {
            hc = ((s.pointer.0 - grid.x) / cell) as usize + 1;
            hr = ((s.pointer.1 - grid.y) / cell) as usize + 1;
        }
        let title = if hr > 0 {
            format!("Tableau {hc} × {hr}")
        } else {
            "Insérer un tableau".into()
        };
        s.c.text(
            &title,
            r.x + 10.0,
            r.y + 16.0,
            Font::new(theme::UI, 12.0).bold(),
            theme::NAVY,
        );
        for row in 0..rows {
            for col in 0..cols {
                let q = R::new(
                    grid.x + col as f32 * cell,
                    grid.y + row as f32 * cell,
                    cell,
                    cell,
                );
                let on = row < hr && col < hc;
                if on {
                    s.c.round(q.inset(2.0), 2.0, theme::PRESSED);
                }
                s.c.frame(
                    q.inset(2.0),
                    2.0,
                    if on { theme::NAVY } else { theme::RULE },
                );
                let action = with("insert.table", json!({"rows": row + 1, "cols": col + 1}));
                s.hit(q, action, format!("tableau:{}x{}", row + 1, col + 1), "");
            }
        }
        let other = R::new(r.x + 6.0, grid.bottom() + 8.0, r.w - 12.0, ROW);
        s.backdrop(other, true, false);
        s.c.icon("table", other.x + 6.0, other.y + 7.0, 14.0, theme::NAVY);
        s.c.text(
            "Insérer un tableau…",
            other.x + 28.0,
            other.y + ROW / 2.0,
            Font::new(theme::UI, 12.5),
            theme::INK,
        );
        s.hit(
            other,
            Action::Ui(Ui::Dialog(DialogKind::Table)),
            "item:Insérer un tableau…",
            "",
        );
    }

    fn popup_symbols(
        &mut self,
        s: &mut Scene,
        anchor: R,
        groups: &[(&'static str, Vec<String>)],
        command: &'static str,
    ) {
        let (cols, cell) = (14, 30.0);
        let w = cols as f32 * cell + 20.0;
        let content: f32 = groups
            .iter()
            .map(|(_, g)| 22.0 + g.len().div_ceil(cols) as f32 * cell)
            .sum::<f32>()
            + 12.0;
        let r = self.panel(s, anchor, w, content);
        let scroll = self.menu_scroll.min((content - r.h).max(0.0));
        self.menu_scroll = scroll;
        s.c.push_clip(r.inset(1.0));
        let mut y = r.y + 6.0 - scroll;
        for (title, symbols) in groups {
            s.c.text(
                &title.to_uppercase(),
                r.x + 10.0,
                y + 10.0,
                Font::new(theme::MONO, 8.5),
                theme::SLATE,
            );
            y += 22.0;
            for (i, ch) in symbols.iter().enumerate() {
                let q = R::new(
                    r.x + 10.0 + (i % cols) as f32 * cell,
                    y + (i / cols) as f32 * cell,
                    cell,
                    cell,
                );
                if q.y < r.y || q.bottom() > r.bottom() {
                    continue;
                }
                s.backdrop(q, true, false);
                s.c.text_center(
                    ch,
                    q.x + cell / 2.0,
                    q.y + cell / 2.0,
                    Font::new(theme::MATH_UI, 17.0),
                    theme::INK,
                );
                s.hit(
                    q,
                    with(command, json!({"char": ch})),
                    format!("symbole:{ch}"),
                    "",
                );
            }
            y += symbols.len().div_ceil(cols) as f32 * cell;
        }
        s.c.pop_clip();
    }

    fn popup_structures(&mut self, s: &mut Scene, anchor: R, index: u8) {
        let Some(category) = maths::categories().get(index as usize) else {
            return;
        };
        // Les fonctions ne sont que des noms : une grille de texte.
        let names = category.name == "Fonction";
        let (cols, cw, ch) = if names {
            (6, 72.0, 28.0)
        } else {
            (4, 100.0, 76.0)
        };
        let cols = cols.min(category.items.len().max(1));
        let cw: f32 = cw;
        let w = (cols as f32 * cw + 16.0).max(200.0);
        let content = category.items.len().div_ceil(cols) as f32 * ch + 36.0;
        let r = self.panel(s, anchor, w, content);
        let scroll = self.menu_scroll.min((content - r.h).max(0.0));
        self.menu_scroll = scroll;
        s.c.text(
            category.name,
            r.x + 10.0,
            r.y + 16.0,
            Font::new(theme::UI, 12.0).bold(),
            theme::NAVY,
        );
        let body = R::new(r.x + 1.0, r.y + 30.0, r.w - 2.0, r.h - 34.0);
        s.c.push_clip(body);
        for (i, (label, action)) in category.items.iter().enumerate() {
            let q = R::new(
                r.x + 8.0 + (i % cols) as f32 * cw,
                body.y + (i / cols) as f32 * ch - scroll,
                cw,
                ch,
            );
            if q.y < body.y - 1.0 || q.bottom() > body.bottom() + 1.0 {
                continue;
            }
            s.backdrop(q, true, false);
            if names {
                s.c.text_center(
                    label,
                    q.x + cw / 2.0,
                    q.y + ch / 2.0,
                    Font::new(theme::MATH_UI, 14.0),
                    theme::INK,
                );
            } else {
                s.c.frame(q.inset(3.0), 4.0, theme::LINE);
                maths::draw(
                    s,
                    &maths::preview_of(action),
                    q.inset(10.0),
                    17.0,
                    theme::INK,
                );
            }
            s.hit(q, action.clone(), format!("item:{label}"), *label);
        }
        s.c.pop_clip();
    }

    fn popup_styles(&mut self, s: &mut Scene, anchor: R) {
        let cols = 4;
        let (cw, ch) = (112.0, 76.0);
        let w = cols as f32 * cw + 16.0;
        let h = GALLERY.len().div_ceil(cols) as f32 * ch + 12.0;
        let r = self.panel(s, anchor, w, h);
        let (_, _, current) = self.current_format();
        for (i, id) in GALLERY.iter().enumerate() {
            let q = R::new(
                r.x + 8.0 + (i % cols) as f32 * cw,
                r.y + 8.0 + (i / cols) as f32 * ch,
                cw - 4.0,
                ch - 4.0,
            );
            if q.bottom() <= r.bottom() {
                self.style_card(s, id, q, *id == current);
            }
        }
    }

    fn popup_group(&mut self, s: &mut Scene, anchor: R, index: u8) {
        let tab = if self.tab == Tab::File {
            Tab::Home
        } else {
            self.tab
        };
        let groups = self.groups(tab);
        let Some(group) = groups.get(index as usize) else {
            return;
        };
        let cards = 4;
        let w = self.group_width(s, group, cards) + 16.0;
        let r = self.panel(s, anchor, w, 124.0);
        // Un bouton du groupe déplié peut ouvrir son propre menu par-dessus.
        self.draw_group(s, group, r.x + 8.0, r.y + 8.0, cards);
        s.c.text_center(
            &group.title.to_uppercase(),
            r.x + r.w / 2.0,
            r.bottom() - 13.0,
            Font::new(theme::MONO, 8.5),
            theme::SLATE,
        );
    }

    fn selected_wrap(&self) -> String {
        self.editor
            .selected_image()
            .and_then(|r| self.editor.image(&r.block, r.offset))
            .map(|i| cahier_core::edit::wrap_of(i).to_string())
            .unwrap_or_default()
    }

    /// La grille de tableau et le menu du clic droit suivent la souris.
    pub(crate) fn hover_menu(&mut self, x: f32, y: f32) {
        if self.menu == Some(MenuId::Context) {
            self.hover_context(x, y);
            return;
        }
        if self.menu != Some(MenuId::Table) {
            return;
        }
        let found = self
            .targets()
            .into_iter()
            .rev()
            .find(|h| h.r.contains(x, y));
        if let Some(h) = found
            && let Action::Cmd("insert.table", p) = h.action
        {
            let n = |k: &str| p[k].as_u64().unwrap_or(0) as usize;
            self.table_hover = (n("rows"), n("cols"));
        }
    }
}

impl App {
    fn spelling_entries(&mut self) -> Vec<Entry> {
        let Some(m) = self.proofing.target.clone() else {
            return Vec::new();
        };
        let spell = |a| Action::Ui(Ui::Spell(a));
        let mut list: Vec<Entry> = note_lines(&m.explanation)
            .into_iter()
            .map(|l| {
                let mut e = entry(l, Action::None);
                e.note = true;
                e
            })
            .collect();
        if m.repeated {
            list.push(entry(
                "Supprimer le mot répété",
                spell(SpellAction::Replace(String::new())),
            ));
        } else {
            match self.suggestions() {
                None => list.push(entry("Recherche…", Action::None)),
                Some(s) if s.is_empty() => {
                    list.push(entry("Aucune suggestion", Action::None));
                }
                Some(s) => list.extend(
                    s.into_iter()
                        .map(|w| entry(w.clone(), spell(SpellAction::Replace(w)))),
                ),
            }
        }
        let label = if m.grammar {
            "Ignorer une fois"
        } else {
            "Ignorer"
        };
        let mut ignore = entry(label, spell(SpellAction::Ignore));
        ignore.icon = "x";
        list.push(ignore);
        if !m.grammar {
            list.push(entry("Ignorer tout", spell(SpellAction::IgnoreAll)));
        }
        if !m.repeated && !m.grammar {
            let mut add = entry("Ajouter au dictionnaire", spell(SpellAction::Add));
            add.icon = "book-open";
            list.push(add);
        }
        list
    }
}

impl Body {
    /// Coche le style courant dans les listes qui en proposent.
    fn checked_style(mut self, style: &str) -> Body {
        if let Body::List(entries) = &mut self {
            for e in entries {
                if let Action::Cmd("style.apply", p) = &e.action {
                    e.checked = p["style"] == style;
                }
            }
        }
        self
    }
}

/// Une police de symboles écrirait son propre nom en dessins.
fn readable(name: &str) -> bool {
    ![
        "Symbol",
        "Wingdings",
        "Webdings",
        "MDL2",
        "Icons",
        "MT Extra",
        "Marlett",
        "Outlook",
        "Reference Specialty",
    ]
    .iter()
    .any(|s| name.contains(s))
}

/// Identifiant et début du texte de chaque commentaire.
fn comments(v: &Value) -> Vec<(String, String)> {
    let list = v
        .get("comments")
        .and_then(Value::as_array)
        .or_else(|| v.as_array());
    list.into_iter()
        .flatten()
        .filter_map(|c| {
            let id = c["id"].as_str()?.to_string();
            let text = c["c"][0].as_str().unwrap_or("Commentaire").to_string();
            Some((id, text.chars().take(36).collect()))
        })
        .collect()
}
