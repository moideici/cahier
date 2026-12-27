//! Structures du ruban Équation, prêtes à insérer avec [`crate::keys::insert`].
//!
//! Catégories et noms repris de Word en français (de mémoire, non relevés par COM).

use cahier_core::{MathItem, MathNode, NodeKind, Seq};

pub struct Structure {
    /// Bouton du groupe Structures.
    pub category: &'static str,
    pub label: &'static str,
    pub seq: Seq,
}

fn node(kind: NodeKind, props: &[(&str, serde_json::Value)], filled: &[(usize, Seq)]) -> MathNode {
    let mut n = MathNode::new(kind);
    for (k, v) in props {
        n.props.insert((*k).into(), v.clone());
    }
    for (i, s) in filled {
        n.args[*i] = s.clone();
    }
    n
}

fn one(n: MathNode) -> Seq {
    Seq(vec![MathItem::Node(n)])
}

fn upright(name: &str) -> Seq {
    let mut marks = serde_json::Map::new();
    marks.insert("sty".into(), "p".into());
    Seq(vec![MathItem::Run {
        text: name.into(),
        marks,
    }])
}

pub fn structures() -> Vec<Structure> {
    use NodeKind::*;
    let mut out = Vec::new();
    let mut add = |category, label, seq| {
        out.push(Structure {
            category,
            label,
            seq,
        })
    };
    let plain = |k| one(node(k, &[], &[]));
    let with = |k, p: &[(&str, serde_json::Value)]| one(node(k, p, &[]));
    let t = |s: &str| serde_json::Value::from(s);
    let yes = serde_json::Value::from(true);

    add("Fraction", "Fraction", plain(Fraction));
    add(
        "Fraction",
        "Fraction oblique",
        with(Fraction, &[("type", t("skw"))]),
    );
    add(
        "Fraction",
        "Fraction en ligne",
        with(Fraction, &[("type", t("lin"))]),
    );
    add(
        "Fraction",
        "Sans barre",
        with(Fraction, &[("type", t("noBar"))]),
    );
    add("Script", "Exposant", plain(Sup));
    add("Script", "Indice", plain(Sub));
    add("Script", "Indice et exposant", plain(SubSup));
    add("Script", "Placés avant", plain(Pre));
    add(
        "Radical",
        "Racine carrée",
        with(Radical, &[("degHide", yes.clone())]),
    );
    add("Radical", "Racine n-ième", plain(Radical));
    for (label, chr) in [
        ("Intégrale", "∫"),
        ("Somme", "∑"),
        ("Produit", "∏"),
        ("Union", "⋃"),
        ("Intersection", "⋂"),
    ] {
        let category = if chr == "∫" {
            "Intégrale"
        } else {
            "Grand opérateur"
        };
        let mut base: Vec<(&str, serde_json::Value)> = Vec::new();
        if chr != "∫" {
            base.push(("chr", t(chr)));
        }
        add(category, label, with(Nary, &base));
        let mut bare = base.clone();
        bare.extend([("subHide", yes.clone()), ("supHide", yes.clone())]);
        add(category, label, with(Nary, &bare));
    }
    for (label, a, b) in [
        ("Parenthèses", "(", ")"),
        ("Crochets", "[", "]"),
        ("Accolades", "{", "}"),
        ("Valeur absolue", "|", "|"),
        ("Norme", "‖", "‖"),
        ("Chevrons", "⟨", "⟩"),
        ("Partie entière", "⌊", "⌋"),
        ("Plafond", "⌈", "⌉"),
        ("Intervalle ouvert à droite", "[", "["),
        ("Intervalle ouvert à gauche", "]", "]"),
        ("Intervalle ouvert", "]", "["),
    ] {
        add(
            "Crochet",
            label,
            with(Delimiter, &[("begChr", t(a)), ("endChr", t(b))]),
        );
    }
    let system = one(node(EqArray, &[], &[]));
    add(
        "Crochet",
        "Système",
        one(node(
            Delimiter,
            &[("begChr", t("{")), ("endChr", t(""))],
            &[(0, system.clone())],
        )),
    );
    for name in ["sin", "cos", "tan", "ln", "log", "exp"] {
        add(
            "Fonction",
            name,
            one(node(Func, &[], &[(0, upright(name))])),
        );
    }
    for (label, chr) in [
        ("Point", "\u{307}"),
        ("Barre", "\u{305}"),
        ("Chapeau", "\u{302}"),
        ("Vecteur", "\u{20d7}"),
        ("Tilde", "\u{303}"),
    ] {
        add("Accentuation", label, with(Accent, &[("chr", t(chr))]));
    }
    add(
        "Accentuation",
        "Barre au-dessus",
        with(Bar, &[("pos", t("top"))]),
    );
    add("Accentuation", "Formule encadrée", plain(BorderBox));
    add("Accentuation", "Accolade au-dessous", plain(GroupChr));
    let lim = one(node(LimLow, &[], &[(0, upright("lim"))]));
    add(
        "Limite et logarithme",
        "Limite",
        one(node(Func, &[], &[(0, lim)])),
    );
    let log = one(node(Sub, &[], &[(0, upright("log"))]));
    add(
        "Limite et logarithme",
        "Logarithme en base",
        one(node(Func, &[], &[(0, log)])),
    );
    add("Opérateur", "Flèche commentée", plain(LimUpp));
    for (label, rows, cols) in [
        ("1 × 2", 1, 2),
        ("2 × 1", 2, 1),
        ("2 × 2", 2, 2),
        ("2 × 3", 2, 3),
        ("3 × 3", 3, 3),
    ] {
        let mut m = MathNode::new(Matrix);
        m.cols = cols;
        m.args = vec![Seq::default(); rows * cols];
        add("Matrice", label, one(m.clone()));
        add("Matrice", label, one(node(Delimiter, &[], &[(0, one(m))])));
    }
    out
}
