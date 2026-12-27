//! Galeries de l'onglet Équation : structures et symboles, dessinés par le moteur de maths.

use cahier_core::{MathItem, MathNode, NodeKind, Seq};
use cahier_math::{Item, layout};
use serde_json::{Value, json};

use super::{Action, Scene, Ui};
use crate::canvas::R;
use crate::theme::Rgba;

pub const RIBBON_SYMBOLS: [&str; 24] = [
    "±", "∞", "=", "≠", "≈", "×", "÷", "∓", //
    "≤", "≥", "∈", "∀", "∃", "→", "⇒", "⇔", //
    "π", "α", "β", "θ", "λ", "Δ", "ℝ", "∅",
];

pub const SYMBOLS: [(&str, &str); 4] = [
    (
        "Opérateurs",
        "± ∓ × ÷ ∙ ∗ ∘ = ≠ ≈ ≅ ≡ ∼ ∝ < > ≤ ≥ ≪ ≫ + − ¬ ∧ ∨ ∩ ∪ ∑ ∏ ∫ ∂ ∇ √ ∛ ∜ % ° ! ⋯ …",
    ),
    (
        "Ensembles et logique",
        "∅ ∈ ∉ ∋ ⊂ ⊃ ⊆ ⊇ ∀ ∃ ∄ ∁ ∴ ∵ ℕ ℤ 𝔻 ℚ ℝ ℂ ∞ ∆",
    ),
    ("Flèches", "← → ↔ ↑ ↓ ⇐ ⇒ ⇔ ↦ ⟶ ⟵ ⇌ ↗ ↘"),
    (
        "Lettres grecques",
        "α β γ δ ε ζ η θ ϑ ι κ λ μ ν ξ π ρ σ τ υ φ ϕ χ ψ ω Γ Δ Θ Λ Ξ Π Σ Φ Ψ Ω",
    ),
];

const EMPTY: &str = "□";

pub struct Category {
    pub name: &'static str,
    pub short: &'static str,
    pub icon: Value,
    pub items: Vec<(&'static str, Action)>,
}

fn structure(params: Value) -> Action {
    Action::Cmd("equation.structure", params)
}

fn category(
    name: &'static str,
    short: &'static str,
    items: Vec<(&'static str, Value)>,
) -> Category {
    Category {
        name,
        short,
        icon: items[0].1.clone(),
        items: items.into_iter().map(|(l, p)| (l, structure(p))).collect(),
    }
}

fn nary(chr: &str, limits: bool, under: bool) -> Value {
    let mut p = json!({"kind": "nary", "chr": chr});
    if !limits {
        p["subHide"] = true.into();
        p["supHide"] = true.into();
    }
    if under {
        p["limLoc"] = "undOvr".into();
    }
    p
}

fn bracket(open: &str, close: &str) -> Value {
    json!({"kind": "d", "begChr": open, "endChr": close})
}

fn accent(chr: &str) -> Value {
    json!({"kind": "acc", "chr": chr})
}

pub fn categories() -> &'static [Category] {
    static ALL: std::sync::OnceLock<Vec<Category>> = std::sync::OnceLock::new();
    ALL.get_or_init(build)
}

fn build() -> Vec<Category> {
    let functions: Vec<String> = serde_json::from_str(
        include_str!("../../../../docs/reference-word/math-functions.json")
            .trim_start_matches('\u{feff}'),
    )
    .unwrap_or_default();
    let mut all = vec![
        category(
            "Fraction",
            "Fraction",
            vec![
                ("Fraction empilée", json!({"kind": "f"})),
                ("Fraction oblique", json!({"kind": "f", "type": "skw"})),
                ("Fraction en ligne", json!({"kind": "f", "type": "lin"})),
                ("Sans barre", json!({"kind": "f", "type": "noBar"})),
            ],
        ),
        category(
            "Script",
            "Script",
            vec![
                ("Exposant", json!({"kind": "sSup"})),
                ("Indice", json!({"kind": "sSub"})),
                ("Indice et exposant", json!({"kind": "sSubSup"})),
                ("Scripts à gauche", json!({"kind": "sPre"})),
            ],
        ),
        category(
            "Radical",
            "Radical",
            vec![
                ("Racine carrée", json!({"kind": "rad", "degHide": true})),
                ("Racine n-ième", json!({"kind": "rad"})),
            ],
        ),
        category(
            "Intégrale",
            "Intégrale",
            vec![
                ("Intégrale bornée", nary("∫", true, false)),
                ("Intégrale", nary("∫", false, false)),
                ("Intégrale, bornes dessus", nary("∫", true, true)),
                ("Intégrale double", nary("∬", false, false)),
                ("Intégrale triple", nary("∭", false, false)),
                ("Intégrale de contour", nary("∮", false, false)),
            ],
        ),
        category(
            "Grand opérateur",
            "Somme",
            vec![
                ("Somme bornée", nary("∑", true, true)),
                ("Somme", nary("∑", false, true)),
                ("Produit", nary("∏", true, true)),
                ("Coproduit", nary("∐", true, true)),
                ("Union", nary("⋃", true, true)),
                ("Intersection", nary("⋂", true, true)),
                ("Ou", nary("⋁", true, true)),
                ("Et", nary("⋀", true, true)),
            ],
        ),
        category(
            "Crochet",
            "Crochet",
            vec![
                ("Parenthèses", bracket("(", ")")),
                ("Crochets", bracket("[", "]")),
                ("Accolades", bracket("{", "}")),
                ("Chevrons", bracket("⟨", "⟩")),
                ("Valeur absolue", bracket("|", "|")),
                ("Norme", bracket("‖", "‖")),
                ("Partie entière", bracket("⌊", "⌋")),
                ("Partie entière supérieure", bracket("⌈", "⌉")),
                ("Intervalle ouvert à la française", bracket("]", "[")),
                ("Intervalle ouvert à droite", bracket("[", "[")),
                ("Intervalle ouvert à gauche", bracket("]", "]")),
                ("Accolade seule", bracket("{", "")),
            ],
        ),
        category(
            "Accentuation",
            "Accent",
            vec![
                ("Circonflexe", accent("\u{302}")),
                ("Tilde", accent("\u{303}")),
                ("Point", accent("\u{307}")),
                ("Deux points", accent("\u{308}")),
                ("Vecteur", accent("\u{20D7}")),
                ("Barre", accent("\u{305}")),
                ("Barre au-dessus", json!({"kind": "bar", "pos": "top"})),
                ("Barre en dessous", json!({"kind": "bar", "pos": "bot"})),
                ("Encadré", json!({"kind": "borderBox"})),
                (
                    "Accolade en dessous",
                    json!({"kind": "groupChr", "chr": "⏟", "pos": "bot"}),
                ),
                (
                    "Accolade au-dessus",
                    json!({"kind": "groupChr", "chr": "⏞", "pos": "top"}),
                ),
            ],
        ),
        category(
            "Limite et logarithme",
            "Limite",
            vec![
                ("Limite en dessous", json!({"kind": "limLow"})),
                ("Limite au-dessus", json!({"kind": "limUpp"})),
            ],
        ),
    ];
    let mut names = Category {
        name: "Fonction",
        short: "Fonction",
        icon: json!({"kind": "func", "name": "sin"}),
        items: Vec::new(),
    };
    for name in functions {
        // Les libellés vivent aussi longtemps que le programme.
        let name: &'static str = String::leak(name);
        names
            .items
            .push((name, structure(json!({"kind": "func", "name": name}))));
    }
    all.insert(5, names);
    let mut matrices: Vec<(&'static str, Action)> = Vec::new();
    for (label, rows, cols, brackets) in [
        ("1 × 2", 1, 2, None),
        ("2 × 1", 2, 1, None),
        ("2 × 2", 2, 2, None),
        ("3 × 3", 3, 3, None),
        ("2 × 2 entre parenthèses", 2, 2, Some(("(", ")"))),
        ("3 × 3 entre parenthèses", 3, 3, Some(("(", ")"))),
        ("Colonne de 2", 2, 1, Some(("(", ")"))),
        ("Colonne de 3", 3, 1, Some(("(", ")"))),
        ("2 × 2 entre crochets", 2, 2, Some(("[", "]"))),
        ("Déterminant 2 × 2", 2, 2, Some(("|", "|"))),
    ] {
        matrices.push((label, Action::Ui(Ui::Matrix(rows, cols, brackets))));
    }
    matrices.push(("Système de 2 équations", Action::Ui(Ui::Cases(2))));
    matrices.push(("Système de 3 équations", Action::Ui(Ui::Cases(3))));
    all.push(Category {
        name: "Matrice",
        short: "Matrice",
        icon: json!({"kind": "m", "rows": 2, "cols": 2}),
        items: matrices,
    });
    all
}

/// La structure vide que dessine un choix de la galerie.
pub fn preview(params: &Value) -> Seq {
    let Some(kind) = NodeKind::from_code(params["kind"].as_str().unwrap_or("")) else {
        return Seq::default();
    };
    let mut n = MathNode::new(kind);
    if kind == NodeKind::Matrix {
        let size = |k: &str| params[k].as_u64().unwrap_or(2) as usize;
        n.cols = size("cols");
        n.args = vec![Seq::default(); size("rows") * size("cols")];
    }
    for (k, v) in params.as_object().into_iter().flatten() {
        if !["kind", "rows", "cols", "name"].contains(&k.as_str()) {
            n.props.insert(k.clone(), v.clone());
        }
    }
    for i in 0..n.args.len() {
        if n.arg_visible(i) {
            n.args[i] = Seq::text(EMPTY);
        }
    }
    if let Some(name) = params["name"].as_str() {
        let mut marks = serde_json::Map::new();
        marks.insert("sty".into(), "p".into());
        n.args[0] = Seq(vec![MathItem::Run {
            text: name.into(),
            marks,
        }]);
    }
    Seq(vec![MathItem::Node(n)])
}

/// Ce que dessine un choix de la galerie des structures.
pub fn preview_of(action: &Action) -> Seq {
    match action {
        Action::Cmd(_, p) => preview(p),
        Action::Ui(Ui::Matrix(rows, cols, brackets)) => {
            let matrix = preview(&json!({"kind": "m", "rows": rows, "cols": cols}));
            match brackets {
                Some((open, close)) => {
                    let mut n = MathNode::new(NodeKind::Delimiter);
                    n.props.insert("begChr".into(), (*open).into());
                    n.props.insert("endChr".into(), (*close).into());
                    n.args[0] = matrix;
                    Seq(vec![MathItem::Node(n)])
                }
                None => matrix,
            }
        }
        Action::Ui(Ui::Cases(rows)) => {
            let mut lines = MathNode::new(NodeKind::EqArray);
            lines.args = vec![Seq::text(EMPTY); *rows];
            let mut n = MathNode::new(NodeKind::Delimiter);
            n.props.insert("begChr".into(), "{".into());
            n.props.insert("endChr".into(), "".into());
            n.args[0] = Seq(vec![MathItem::Node(lines)]);
            Seq(vec![MathItem::Node(n)])
        }
        _ => Seq::default(),
    }
}

/// Dessine une équation centrée dans `r`, réduite s'il le faut.
pub fn draw(s: &mut Scene, seq: &Seq, r: R, size: f32, color: Rgba) {
    if !s.c.drawing() {
        return;
    }
    let Some((font, data)) = s.math.clone() else {
        return;
    };
    let mut size = size;
    let mut boxed = layout(&font, seq, size, true);
    let k = (r.w / boxed.width.max(1.0))
        .min(r.h / (boxed.ascent + boxed.descent).max(1.0))
        .min(1.0);
    if k < 1.0 {
        size *= k;
        boxed = layout(&font, seq, size, true);
    }
    let x = r.x + (r.w - boxed.width) / 2.0;
    let base = r.y + (r.h - boxed.ascent - boxed.descent) / 2.0 + boxed.ascent;
    let base = (base * s.c.scale).round() / s.c.scale;
    for item in &boxed.items {
        match *item {
            Item::Glyph {
                glyph,
                x: gx,
                y: gy,
                size,
            } => {
                s.c.glyph(&data, glyph.into(), x + gx, base + gy, size, color)
            }
            Item::Emoji {
                glyph,
                x: gx,
                y: gy,
                size,
            } => {
                if let Some(data) = cahier_math::emoji::font() {
                    let font = cahier_layout::FontData::new(
                        vello_cpu::peniko::Blob::new(std::sync::Arc::new(data)),
                        0,
                    );
                    s.c.glyph(&font, glyph.into(), x + gx, base + gy, size, color)
                }
            }
            Item::Rule(q) => s.c.rect(
                R::new(x + q.x, base + q.y, q.w, q.h.max(s.c.hairline())),
                color,
            ),
            // La galerie dessine d'une seule couleur.
            Item::Paint(_) => {}
        }
    }
}
