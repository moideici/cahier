//! Styles, thème et listes (`docs/format.md` § 7). Les valeurs par défaut reproduisent
//! `design/charte/gabarit-lecon.docx` (twips et demi-points convertis en points).

// Les styles se lisent champ par champ, comme dans le gabarit.
#![allow(clippy::field_reassign_with_default)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::charter;
use crate::model::{Block, Border, Borders, Extra, LineSpacing, Marks, ParProps, Tab};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Style {
    /// Nom affiché, celui de Word.
    pub name: String,
    /// `paragraph`, `character`, `table`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based: Option<String>,
    /// Style du paragraphe créé par Entrée.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    #[serde(default, skip_serializing_if = "Marks::is_empty")]
    pub text: Marks,
    #[serde(default, skip_serializing_if = "ParProps::is_empty")]
    pub par: ParProps,
    /// Liste à laquelle le style rattache ses paragraphes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<String>,
    /// Absent de la galerie.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    #[serde(default)]
    pub colors: BTreeMap<String, String>,
    #[serde(default)]
    pub fonts: BTreeMap<String, String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ListLevel {
    /// `bullet`, `decimal`, `lowerLetter`, `upperLetter`, `lowerRoman`, `upperRoman`.
    pub format: String,
    /// Puce, ou gabarit du numéro (`%1.`, `%1.%2`).
    pub text: String,
    /// Retrait du texte en points.
    pub indent: f64,
    /// Retrait négatif de la puce ou du numéro.
    #[serde(default)]
    pub hanging: f64,
    #[serde(default = "first")]
    pub start: u32,
    /// Numérotation juridique (`w:isLgl`) : tous les rangs du gabarit s'écrivent en chiffres.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub legal: bool,
}

fn first() -> u32 {
    1
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListDef {
    pub levels: Vec<ListLevel>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StyleSheet {
    #[serde(default)]
    pub styles: BTreeMap<String, Style>,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub lists: BTreeMap<String, ListDef>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl StyleSheet {
    /// Chaîne d'héritage, de la racine au style demandé (bornée contre les cycles).
    fn chain(&self, id: &str) -> Vec<&Style> {
        let mut out = Vec::new();
        let mut next = Some(id);
        while let Some(s) = next.and_then(|i| self.styles.get(i)) {
            if out.len() > 16 {
                break;
            }
            out.push(s);
            next = s.based.as_deref();
        }
        out.reverse();
        out
    }

    /// Mise en forme effective d'un paragraphe : Normal, chaîne du style, liste, surcharges.
    pub fn resolve_par(&self, block: &Block) -> (ParProps, Marks) {
        let mut par = ParProps::default();
        let mut text = Marks::default();
        let id = block.style.as_deref().unwrap_or("normal");
        let normal = self.styles.get("normal");
        for s in normal.into_iter().chain(self.chain(id)) {
            par.overlay(&s.par);
            text.overlay(&s.text);
        }
        if let Some(l) = &block.list
            && let Some(level) = self
                .lists
                .get(&l.id)
                .and_then(|d| d.levels.get(l.level as usize).or(d.levels.last()))
        {
            par.indent_left = Some(level.indent);
            par.indent_first = Some(-level.hanging);
        }
        par.overlay(&block.par);
        (par, text)
    }

    /// Mise en forme effective d'un segment : paragraphe, style de caractères, marques directes.
    pub fn resolve_marks(&self, paragraph: &Marks, run: &Marks) -> Marks {
        let mut m = paragraph.clone();
        if let Some(id) = &run.style {
            for s in self.chain(id) {
                m.overlay(&s.text);
            }
        }
        m.overlay(run);
        m
    }

    /// `#RRGGBB` ou `@jeton` vers composantes ; `None` si la valeur est invalide.
    pub fn color(&self, value: &str) -> Option<[u8; 3]> {
        match value.strip_prefix('@') {
            Some(token) => charter::rgb(self.theme.colors.get(token)?),
            None => charter::rgb(value),
        }
    }

    /// Identifiant d'un style à partir de son identifiant ou de son nom Word.
    pub fn find(&self, id_or_name: &str) -> Option<&str> {
        self.styles
            .get_key_value(id_or_name)
            .or_else(|| {
                self.styles
                    .iter()
                    .find(|(_, s)| s.name.eq_ignore_ascii_case(id_or_name))
            })
            .map(|(k, _)| k.as_str())
    }
}

// ----- valeurs du gabarit -----

/// Twips (w:spacing, w:ind, w:pos) en points.
fn tw(v: i32) -> Option<f64> {
    Some(f64::from(v) / 20.0)
}

fn text(font: Option<&str>, size: f64, color: Option<&str>) -> Marks {
    Marks {
        font: font.map(Into::into),
        size: (size > 0.0).then_some(size),
        color: color.map(Into::into),
        ..Default::default()
    }
}

/// Bordure : `sz` en huitièmes de point, `space` en points, comme dans Word.
fn border(style: &str, sz: u32, space: f64, color: &str) -> Option<Border> {
    Some(Border {
        style: style.into(),
        width: f64::from(sz) / 8.0,
        color: color.into(),
        space: Some(space),
    })
}

fn boxed(style: &str, sz: u32, color: &str) -> Option<Borders> {
    let b = border(style, sz, 8.0, color);
    Some(Borders {
        top: b.clone(),
        right: b.clone(),
        bottom: b.clone(),
        left: b,
    })
}

/// Encadré du gabarit : bordure, fond, 8 pt avant, retraits égaux.
fn frame(borders: Option<Borders>, shading: Option<&str>, indent: i32) -> ParProps {
    ParProps {
        border: borders,
        shading: shading.map(Into::into),
        space_before: tw(160),
        indent_left: tw(indent),
        indent_right: tw(indent),
        ..Default::default()
    }
}

fn spacing(before: i32, after: i32) -> ParProps {
    ParProps {
        space_before: tw(before),
        space_after: tw(after),
        ..Default::default()
    }
}

impl StyleSheet {
    /// Les styles de la charte.
    pub fn charter() -> StyleSheet {
        let mut sheet = StyleSheet::default();
        for (k, v) in [
            ("accent1", charter::NAVY),
            ("accent2", charter::ROSE),
            ("ink", charter::INK),
            ("muted", charter::SLATE),
            ("paper", charter::PAPER),
            ("rosePale", charter::ROSE_PALE),
            ("lavender", charter::LAVENDER),
            ("rule", charter::RULE),
            ("link", charter::LINK),
        ] {
            sheet.theme.colors.insert(k.into(), v.into());
        }
        for (k, v) in [
            ("body", charter::SANS),
            ("heading", charter::HEADING),
            ("mono", charter::MONO),
            ("math", charter::MATH),
        ] {
            sheet.theme.fonts.insert(k.into(), v.into());
        }

        let mut add = |id: &str, name: &str, based: Option<&str>, next: Option<&str>, t, p| {
            sheet.styles.insert(
                id.into(),
                Style {
                    name: name.into(),
                    kind: "paragraph".into(),
                    based: based.map(Into::into),
                    next: next.map(Into::into),
                    text: t,
                    par: p,
                    ..Default::default()
                },
            );
        };
        let none = Marks::default;
        let body = Some("bodyText");

        let mut normal = text(Some(charter::SANS), 11.0, Some("@ink"));
        normal.lang = Some("fr-FR".into());
        let mut normal_par = ParProps {
            line: Some(LineSpacing::Multiple(1.5)),
            space_after: tw(160),
            ..Default::default()
        };
        normal_par.widow_control = Some(true);
        add("normal", "Normal", None, None, normal, normal_par);
        add(
            "bodyText",
            "Corps de texte",
            None,
            None,
            none(),
            ParProps::default(),
        );

        let heading = |size: f64, color: Option<&str>| {
            let mut t = text(Some(charter::HEADING), size, color);
            t.b = Some(true);
            t
        };
        let keep = |before, after| {
            let mut p = spacing(before, after);
            p.keep_next = Some(true);
            p
        };
        let mut h1 = keep(480, 240);
        h1.border = Some(Borders {
            bottom: border("single", 18, 10.0, "@ink"),
            ..Default::default()
        });
        add(
            "heading1",
            "Titre 1 - Thème",
            None,
            body,
            heading(28.0, Some("@accent1")),
            h1,
        );
        add(
            "heading2",
            "Titre 2 - Chapitre",
            None,
            body,
            heading(19.0, Some("@accent1")),
            keep(360, 180),
        );
        add(
            "heading3",
            "Titre 3 - Section",
            None,
            body,
            heading(14.0, Some("@accent1")),
            keep(280, 140),
        );
        add(
            "heading4",
            "Titre 4 - Sous-partie",
            None,
            body,
            heading(11.5, None),
            keep(200, 100),
        );
        add(
            "heading5",
            "Titre 5",
            None,
            body,
            text(None, 0.0, Some("#2E74B5")),
            ParProps::default(),
        );
        add(
            "heading6",
            "Titre 6",
            None,
            body,
            text(None, 0.0, Some("#1F4D78")),
            ParProps::default(),
        );
        add(
            "title",
            "Titre",
            None,
            body,
            text(None, 28.0, None),
            ParProps::default(),
        );
        // Charte § 9 : absent du gabarit.
        add(
            "subtitle",
            "Sous-titre",
            None,
            body,
            text(Some(charter::HEADING), 13.0, Some("@muted")),
            ParProps::default(),
        );

        let mono = |size: f64, color: &str, tracking: f64| {
            let mut t = text(Some(charter::MONO), size, Some(color));
            t.caps = Some(true);
            t.spacing = Some(tracking);
            t
        };
        let mut label_par = ParProps::default();
        label_par.space_after = tw(80);
        add(
            "label",
            "Étiquette",
            None,
            body,
            mono(8.5, "@accent1", 1.0),
            label_par,
        );
        let mut caption_par = ParProps::default();
        caption_par.space_before = tw(80);
        add(
            "caption",
            "Légende",
            None,
            body,
            mono(8.0, "@muted", 0.8),
            caption_par,
        );

        let mut quote_text = text(None, 0.0, Some("@paper"));
        quote_text.i = Some(true);
        let mut quote = frame(boxed("single", 2, "@accent1"), Some("@accent1"), 200);
        quote.line = Some(LineSpacing::Multiple(1.25));
        add("quote", "Citation", body, body, quote_text, quote);
        add(
            "definition",
            "Définition",
            body,
            body,
            none(),
            frame(boxed("single", 14, "@accent1"), None, 120),
        );
        add(
            "formula",
            "Formule à retenir",
            body,
            body,
            text(Some(charter::MONO), 12.0, Some("@paper")),
            frame(boxed("single", 2, "@accent1"), Some("@accent1"), 120),
        );
        let mut warn = boxed("single", 2, "@accent2").unwrap_or_default();
        warn.left = border("single", 30, 10.0, "@accent2");
        add(
            "warning",
            "Attention - Remarque",
            body,
            body,
            text(None, 10.5, None),
            frame(Some(warn), Some("@rosePale"), 120),
        );
        let mut exercise = frame(boxed("single", 14, "@ink"), None, 120);
        exercise.space_after = tw(100);
        add(
            "exercise",
            "Exercice",
            body,
            body,
            text(None, 10.5, None),
            exercise,
        );
        add(
            "solution",
            "Correction",
            body,
            body,
            text(None, 10.5, None),
            frame(boxed("dashed", 12, "@ink"), Some("@lavender"), 120),
        );

        add(
            "listParagraph",
            "Paragraphe de liste",
            None,
            None,
            none(),
            ParProps::default(),
        );
        add(
            "strong",
            "Élevé 1",
            None,
            None,
            Marks {
                b: Some(true),
                ..Default::default()
            },
            ParProps::default(),
        );
        let item = || {
            let mut p = ParProps::default();
            p.space_after = tw(80);
            p.line = Some(LineSpacing::Multiple(1.25));
            p
        };
        add(
            "listBullet",
            "Liste à puces",
            Some("listParagraph"),
            None,
            none(),
            item(),
        );
        add(
            "listNumber",
            "Liste numérotée",
            Some("listParagraph"),
            None,
            none(),
            item(),
        );
        add(
            "listLetter",
            "Liste a-b-c",
            Some("listParagraph"),
            None,
            none(),
            item(),
        );

        let margin = |after_tabs: &[(i32, &str)]| ParProps {
            space_after: Some(0.0),
            line: Some(LineSpacing::Multiple(1.0)),
            tabs: Some(
                after_tabs
                    .iter()
                    .map(|(pos, align)| Tab {
                        pos: f64::from(*pos) / 20.0,
                        align: (*align).into(),
                        leader: None,
                    })
                    .collect(),
            ),
            ..Default::default()
        };
        let tabs = [(4536, "center"), (9072, "right")];
        add("header", "En-tête", None, None, none(), margin(&tabs));
        // Le pied du gabarit : mono 7,5 pt, filet gris au-dessus, une seule tabulation de droite
        // (9638 twips, au-delà de la marge : le numéro de page finit à la marge).
        let mut footer = margin(&[(9638, "right")]);
        footer.border = Some(Borders {
            top: border("single", 4, 4.0, "@rule"),
            ..Default::default()
        });
        add(
            "footer",
            "Pied de page",
            None,
            None,
            text(Some(charter::MONO), 7.5, Some("@muted")),
            footer,
        );
        // Ligne « MATIÈRE — TITRE DU CHAPITRE » du gabarit (mise en forme directe dans Word).
        let mut lesson = ParProps {
            space_after: tw(200),
            tabs: Some(vec![Tab {
                pos: 9638.0 / 20.0,
                align: "right".into(),
                leader: None,
            }]),
            ..Default::default()
        };
        lesson.border = Some(Borders {
            bottom: border("single", 4, 4.0, "@ink"),
            ..Default::default()
        });
        add(
            "lessonHeader",
            "En-tête de leçon",
            None,
            body,
            text(Some(charter::MONO), 8.5, Some("@muted")),
            lesson,
        );
        let mut note = ParProps::default();
        note.space_after = Some(0.0);
        note.line = Some(LineSpacing::Multiple(1.0));
        add(
            "footnoteText",
            "Note de bas de page",
            None,
            None,
            text(None, 10.0, None),
            note,
        );

        for (id, name, marks, hidden) in [
            (
                "hyperlink",
                "Lien hypertexte",
                Marks {
                    u: Some(true.into()),
                    ..text(None, 0.0, Some("@link"))
                },
                false,
            ),
            (
                "footnoteReference",
                "Appel de note",
                Marks {
                    va: Some("sup".into()),
                    ..Default::default()
                },
                true,
            ),
            (
                "tag",
                "Étiquette d’encadré",
                mono(8.0, "@accent1", 0.8),
                false,
            ),
            (
                "tagWarning",
                "Étiquette d’attention",
                Marks {
                    b: Some(true),
                    ..mono(8.0, "@accent2", 0.8)
                },
                false,
            ),
            (
                "sectionNumber",
                "Numéro de section",
                text(Some(charter::MONO), 9.0, None),
                false,
            ),
        ] {
            sheet.styles.insert(
                id.into(),
                Style {
                    name: name.into(),
                    kind: "character".into(),
                    text: marks,
                    hidden,
                    ..Default::default()
                },
            );
        }
        for id in [
            "heading5",
            "heading6",
            "header",
            "footer",
            "listParagraph",
            "footnoteText",
        ] {
            if let Some(s) = sheet.styles.get_mut(id) {
                s.hidden = true;
            }
        }

        for (list, style, format, marker) in [
            ("bullet", "listBullet", "bullet", "•"),
            ("number", "listNumber", "decimal", "."),
            ("letter", "listLetter", "lowerLetter", "."),
        ] {
            let levels = (0..9)
                .map(|n| {
                    // Niveau 1 comme le gabarit (340 / 220 twips), puis 18 pt par niveau.
                    let (format, text) = match (list, n % 3) {
                        ("bullet", 1) => (format, "○".to_string()),
                        ("bullet", 2) => (format, "■".to_string()),
                        ("bullet", _) => (format, marker.to_string()),
                        _ => (
                            match (format, n % 3) {
                                ("decimal", 0) | ("lowerLetter", 2) => "decimal",
                                ("decimal", 1) | ("lowerLetter", 0) => "lowerLetter",
                                _ => "lowerRoman",
                            },
                            format!("%{}.", n + 1),
                        ),
                    };
                    ListLevel {
                        format: format.into(),
                        text,
                        indent: 17.0 + 18.0 * f64::from(n),
                        hanging: 11.0,
                        start: 1,
                        legal: false,
                    }
                })
                .collect();
            sheet.lists.insert(
                list.into(),
                ListDef {
                    levels,
                    extra: Extra::new(),
                },
            );
            if let Some(s) = sheet.styles.get_mut(style) {
                s.list = Some(list.into());
            }
        }
        sheet
    }
}
