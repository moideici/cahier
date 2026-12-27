//! Fabrique les trois documents d'exemple (`exemples/*.dpr`), au contenu inventé ou de culture
//! générale. Le résultat est identique d'une fois à l'autre.
//!
//! `cargo run -p cahier-app --example exemples` les écrit ;
//! `cargo run -p cahier-app --example exemples -- dossier` écrit en plus leurs pages et celles
//! des modèles en PNG (100 % et 150 %), sans fenêtre.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use cahier_app::canvas::{Canvas, Font, R, TextKit};
use cahier_core::model::{Border, Borders, Cell, Image, LineSpacing, ListRef, Row};
use cahier_core::template::{self, callout, lesson_header, section_heading, set_footer};
use cahier_core::{Block, BlockKind, Document, Inline, Marks, format};
use cahier_layout::LayoutEngine;
use cahier_math::parse_linear;
use vello_cpu::Pixmap;
use vello_cpu::kurbo::BezPath;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const DATE: &str = "2026-01-12T08:00:00Z";
const NAVY: [u8; 4] = [0x19, 0x32, 0x5B, 255];
const ROSE: [u8; 4] = [0xC1, 0x3D, 0x68, 255];
const INK: [u8; 4] = [0x11, 0x16, 0x1F, 255];
const SLATE: [u8; 4] = [0x44, 0x4E, 0x5E, 255];
const RULE: [u8; 4] = [0xCA, 0xCE, 0xD4, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

// ----- écriture du texte -----

/// `$…$` : équation ; `**…**` : gras ; `_{…}` : indice ; `^{…}` : exposant ; `\n` : à la ligne.
fn rich(src: &str) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut bold = false;
    let flush = |out: &mut Vec<Inline>, text: &mut String, bold: bool, va: Option<&str>| {
        if !text.is_empty() {
            let marks = Marks {
                b: bold.then_some(true),
                va: va.map(Into::into),
                ..Default::default()
            };
            out.push(Inline::styled(std::mem::take(text), marks));
        }
    };
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '$' => {
                flush(&mut out, &mut text, bold, None);
                let m: String = chars.by_ref().take_while(|&c| c != '$').collect();
                out.push(Inline::Math {
                    m: parse_linear(&m),
                });
            }
            '*' if chars.peek() == Some(&'*') => {
                chars.next();
                flush(&mut out, &mut text, bold, None);
                bold = !bold;
            }
            '_' | '^' if chars.peek() == Some(&'{') => {
                chars.next();
                flush(&mut out, &mut text, bold, None);
                text = chars.by_ref().take_while(|&c| c != '}').collect();
                let va = if c == '_' { "sub" } else { "sup" };
                flush(&mut out, &mut text, bold, Some(va));
            }
            '\n' => {
                flush(&mut out, &mut text, bold, None);
                out.push(Inline::Break);
            }
            c => text.push(c),
        }
    }
    flush(&mut out, &mut text, bold, None);
    out
}

fn p(src: &str) -> Block {
    Block::paragraph("bodyText", rich(src))
}

fn styled(style: &str, src: &str) -> Block {
    Block::paragraph(style, rich(src))
}

/// Encadré du gabarit, texte riche.
fn boxed(style: &str, title: &str, body: &str) -> Block {
    let mut b = callout(style, title, "");
    if let Some(c) = b.content_mut() {
        c.extend(rich(body));
    }
    b
}

/// Correction : des paragraphes voisins de même style, donc un seul cadre, comme dans Word.
fn solution(title: &str, lines: &[&str]) -> Vec<Block> {
    let mut out = vec![boxed("solution", title, lines[0])];
    out.extend(lines[1..].iter().map(|l| styled("solution", l)));
    out
}

fn on_new_page(mut b: Block) -> Block {
    b.par.page_break_before = Some(true);
    b
}

fn equation(linear: &str) -> Block {
    Block::new(BlockKind::Math {
        m: parse_linear(linear),
        jc: None,
        number: None,
        lin: None,
    })
}

fn list(style: &str, id: &str, items: &[&str]) -> Vec<Block> {
    items
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let mut b = styled(style, t);
            b.list = Some(ListRef {
                id: id.into(),
                level: 0,
                restart: (i == 0 && id != "bullet").then_some(1),
            });
            b
        })
        .collect()
}

fn bullets(items: &[&str]) -> Vec<Block> {
    list("listBullet", "bullet", items)
}

fn steps(items: &[&str]) -> Vec<Block> {
    list("listNumber", "number", items)
}

// ----- tableaux -----

fn cell(src: &str, align: &str, marks: Option<&Marks>) -> Cell {
    let mut content = rich(src);
    if let Some(m) = marks {
        for x in &mut content {
            if let Inline::Text { marks, .. } = x {
                marks.overlay(m);
            }
        }
    }
    let mut b = Block::paragraph("bodyText", content);
    b.par.align = Some(align.into());
    b.par.space_after = Some(0.0);
    b.par.space_before = Some(0.0);
    b.par.line = Some(LineSpacing::Multiple(1.2));
    Cell {
        colspan: 1,
        rowspan: 1,
        fill: None,
        borders: None,
        blocks: vec![b.into()],
        extra: Default::default(),
    }
}

fn plain_table(cols: &[f64], rows: Vec<Row>) -> Block {
    let mut b = Block::new(BlockKind::Table {
        cols: cols.to_vec(),
        rows,
    });
    b.style = Some("plain".into());
    b
}

fn row(header: bool, cells: Vec<Cell>) -> Row {
    Row {
        header,
        cells,
        extra: Default::default(),
    }
}

/// Tableau à en-tête bleu nuit ; les colonnes de `centered` sont centrées.
fn grid(cols: &[f64], centered: usize, head: &[&str], body: &[&[&str]]) -> Block {
    let white = Marks {
        b: Some(true),
        color: Some("@paper".into()),
        ..Default::default()
    };
    let align = |i: usize| if i < centered { "center" } else { "left" };
    let mut rows = vec![row(
        true,
        head.iter()
            .enumerate()
            .map(|(i, t)| {
                let mut c = cell(t, align(i), Some(&white));
                c.fill = Some("@accent1".into());
                c
            })
            .collect(),
    )];
    for line in body {
        rows.push(row(
            false,
            line.iter()
                .enumerate()
                .map(|(i, t)| cell(t, align(i), None))
                .collect(),
        ));
    }
    plain_table(cols, rows)
}

/// Tableau de signes : un cadre, un filet sous la ligne des `x` et entre les lignes, un seul
/// trait vertical après les noms.
fn sign_table(rows: &[[&str; 8]]) -> Block {
    let line = |width: f64| {
        Some(Border {
            style: "single".into(),
            width,
            color: "@ink".into(),
            space: None,
        })
    };
    let last = rows.len() - 1;
    let out = rows
        .iter()
        .enumerate()
        .map(|(r, cells)| {
            let cells = cells
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    let mut c = cell(t, "center", None);
                    c.borders = Some(Borders {
                        top: line(if r == 0 { 1.0 } else { 0.5 }),
                        bottom: (r == last).then(|| line(1.0)).flatten(),
                        left: match i {
                            0 => line(1.0),
                            1 => line(1.0),
                            _ => None,
                        },
                        right: (i == 7).then(|| line(1.0)).flatten(),
                    });
                    c
                })
                .collect();
            row(false, cells)
        })
        .collect();
    plain_table(&[108.9, 52.0, 52.0, 52.0, 52.0, 52.0, 52.0, 52.0], out)
}

// ----- figures -----

fn png_bytes(pix: &Pixmap) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, pix.width().into(), pix.height().into());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()?
        .write_image_data(pix.data_as_u8_slice())?;
    Ok(out)
}

/// Figure de `w` × `h` points, tramée à 3 pixels par point, et son bloc centré.
fn figure(
    doc: &mut Document,
    (w, h): (f32, f32),
    alt: &str,
    draw: impl FnOnce(&mut Canvas),
) -> Result<Block> {
    const SCALE: f32 = 3.0;
    let mut kit = TextKit::default();
    let mut c = Canvas::new(&mut kit, (w * SCALE) as u16, (h * SCALE) as u16, SCALE);
    c.rect(R::new(0.0, 0.0, w, h), WHITE);
    draw(&mut c);
    let src = doc.add_media(png_bytes(&c.finish())?, "png");
    let mut b = Block::new(BlockKind::Image(Image {
        src,
        width: w.into(),
        height: h.into(),
        alt: Some(alt.into()),
        ..Default::default()
    }));
    b.par.align = Some("center".into());
    Ok(b)
}

fn path(points: &[(f32, f32)]) -> BezPath {
    let mut path = BezPath::new();
    for (i, &(x, y)) in points.iter().enumerate() {
        let at = (f64::from(x), f64::from(y));
        if i == 0 {
            path.move_to(at);
        } else {
            path.line_to(at);
        }
    }
    path
}

fn mono(size: f32) -> Font<'static> {
    Font::new("IBM Plex Mono", size)
}

/// La courbe de x² − 4x + 3, ses racines et son sommet.
fn parabola(c: &mut Canvas) {
    let at = |x: f32, y: f32| (70.0 + 52.0 * (x + 0.6), 140.0 - 27.0 * y);
    for x in 0..=4 {
        c.stroke_path(&path(&[at(x as f32, -1.6), at(x as f32, 4.4)]), 0.4, RULE);
    }
    for y in -1..=4 {
        c.stroke_path(&path(&[at(-0.6, y as f32), at(4.8, y as f32)]), 0.4, RULE);
    }
    c.stroke_path(&path(&[at(-0.6, 0.0), at(5.0, 0.0)]), 0.9, INK);
    c.stroke_path(&path(&[at(0.0, -1.6), at(0.0, 4.7)]), 0.9, INK);
    let curve: Vec<(f32, f32)> = (0..=120)
        .map(|i| {
            let x = -0.3 + 4.6 * i as f32 / 120.0;
            at(x, x * x - 4.0 * x + 3.0)
        })
        .collect();
    c.stroke_path(&path(&curve), 1.6, NAVY);
    for (x, y, label, dx, dy) in [
        (1.0, 0.0, "1", -10.0, 10.0),
        (3.0, 0.0, "3", 6.0, 10.0),
        (2.0, -1.0, "S (2 ; −1)", 8.0, 6.0),
        (0.0, 3.0, "3", -12.0, 0.0),
    ] {
        let (px, py) = at(x, y);
        c.round(R::new(px - 2.5, py - 2.5, 5.0, 5.0), 2.5, ROSE);
        c.text(label, px + dx, py + dy, mono(8.0), INK);
    }
    let (px, py) = at(5.0, 0.0);
    c.text("x", px + 4.0, py, mono(8.0), INK);
    let (px, py) = at(0.0, 4.7);
    c.text("y", px + 5.0, py + 2.0, mono(8.0), INK);
}

/// Frise de 1760 à 1890.
fn timeline(c: &mut Canvas) {
    let at = |year: f32| 14.0 + (year - 1760.0) * 3.4;
    c.rect(R::new(at(1760.0), 62.0, at(1890.0) - at(1760.0), 2.0), NAVY);
    for year in (1760..=1890).step_by(10) {
        let x = at(year as f32);
        c.rect(R::new(x - 0.4, 59.0, 0.8, 8.0), NAVY);
        c.text_center(&year.to_string(), x, 76.0, mono(7.0), SLATE);
    }
    for (year, name, top) in [
        (1769.0, "Watt", true),
        (1785.0, "Métier mécanique", false),
        (1807.0, "Bateau à vapeur", true),
        (1830.0, "Liverpool – Manchester", false),
        (1837.0, "Télégraphe", true),
        (1856.0, "Bessemer", false),
        (1879.0, "Ampoule", true),
    ] {
        let x = at(year);
        let (from, to, y) = if top {
            (34.0, 62.0, 26.0)
        } else {
            (64.0, 94.0, 102.0)
        };
        // Un trait du bas qui tombe sur une année de l’axe s’interrompt pour la laisser lire.
        if !top && (year as i32 + 2) % 10 < 5 {
            c.rect(R::new(x - 0.35, from, 0.7, 70.0 - from), ROSE);
            c.rect(R::new(x - 0.35, 82.0, 0.7, to - 82.0), ROSE);
        } else {
            c.rect(R::new(x - 0.35, from, 0.7, to - from), ROSE);
        }
        c.round(R::new(x - 3.0, 60.0, 6.0, 6.0), 3.0, ROSE);
        c.text_center(name, x, y, Font::new("IBM Plex Sans", 8.0).bold(), INK);
        let y = if top { 15.0 } else { 113.0 };
        c.text_center(&(year as i32).to_string(), x, y, mono(7.5), ROSE);
    }
}

// ----- les trois documents -----

fn document(title: &str, label: &str) -> Result<Document> {
    let mut doc = template::create("blank").ok_or("modèle vierge")?;
    doc.manifest.title = title.into();
    set_footer(&mut doc, label);
    Ok(doc)
}

fn finish(doc: &mut Document, blocks: Vec<Block>) {
    doc.sections[0].blocks = blocks.into_iter().map(Arc::new).collect();
}

fn maths() -> Result<Document> {
    let mut doc = document("Le second degré", "Mathématiques — Second degré")?;
    let curve = figure(
        &mut doc,
        (400.0, 196.0),
        "Parabole d’équation y = x² − 4x + 3",
        parabola,
    )?;
    let mut b = vec![
        lesson_header("Mathématiques — Second degré", "12 / 01"),
        styled("heading1", "Le second degré"),
        section_heading("01", "Trinôme et forme canonique"),
        boxed(
            "definition",
            "Définition",
            "Un **trinôme du second degré** est une fonction $f(x)=ax^2+bx+c$ où $a$, $b$ et $c$ sont des réels et $a≠0$.",
        ),
        p("Tout trinôme s’écrit sous **forme canonique** :"),
        equation("f(x)=a(x-α)^2+β"),
        p("avec $α=-b/2a$ et $β=f(α)$. Le point $S(α;β)$ est le **sommet** de la parabole."),
        styled("heading4", "Exemple"),
        equation("x^2-4x+3=(x-2)^2-4+3=(x-2)^2-1"),
        section_heading("02", "Discriminant et racines"),
        boxed("formula", "Formule à retenir", "Δ = b² − 4ac"),
        p("Les solutions de l’équation $ax^2+bx+c=0$ dépendent du signe de $Δ$."),
        grid(
            &[92.0, 190.0, 190.9],
            1,
            &["Signe de Δ", "Solutions", "Factorisation"],
            &[
                &[
                    "$Δ>0$",
                    "$x_1=(-b-√Δ)/2a$ et $x_2=(-b+√Δ)/2a$",
                    "$a(x-x_1 )(x-x_2 )$",
                ],
                &["$Δ=0$", "$x_0=-b/2a$", "$a(x-x_0 )^2$"],
                &["$Δ<0$", "aucune solution réelle", "pas de factorisation"],
            ],
        ),
        styled("caption", "Tableau 1 — les trois cas"),
        boxed(
            "warning",
            "Attention",
            "Avant de calculer $Δ$, on écrit l’équation sous la forme $ax^2+bx+c=0$, et on garde le signe de chaque coefficient.",
        ),
        p("La somme et le produit des racines se lisent sur les coefficients :"),
        equation("x_1+x_2=-b/a"),
        equation("x_1×x_2=c/a"),
        section_heading("03", "Signe du trinôme"),
        boxed(
            "definition",
            "Propriété",
            "Le trinôme est du signe de $a$, sauf entre ses racines lorsqu’il en a deux.",
        ),
        p("Pour $f(x)=x^2-4x+3$, les racines sont $1$ et $3$ :"),
        sign_table(&[
            ["$x$", "$-∞$", "", "$1$", "", "$3$", "", "$+∞$"],
            ["$x-1$", "", "−", "0", "+", "", "+", ""],
            ["$x-3$", "", "−", "", "−", "0", "+", ""],
            ["$f(x)$", "", "+", "0", "−", "0", "+", ""],
        ]),
        styled("caption", "Tableau 2 — tableau de signes"),
        curve,
        styled("caption", "Figure 1 — la parabole coupe l’axe en 1 et 3"),
        section_heading("04", "Exercice corrigé"),
        boxed(
            "exercise",
            "Exercice",
            "Résoudre $2x^2-3x-2=0$, puis l’inéquation $2x^2-3x-2≤0$.",
        ),
    ];
    b.extend(solution(
        "Correction",
        &[
            "On identifie $a=2$, $b=-3$ et $c=-2$, puis on calcule le discriminant :",
            "$Δ=(-3)^2-4×2×(-2)=9+16=25$",
            "Comme $Δ>0$, il y a deux racines :",
            "$x_1=(3-√25)/(2×2)=-1/2$ et $x_2=(3+√25)/(2×2)=2$",
            "Le coefficient $a=2$ est positif : le trinôme est négatif entre les racines. L’inéquation a pour solutions les réels $x$ tels que $-1/2≤x≤2$.",
        ],
    ));
    b.extend([styled("heading2", "À retenir")]);
    b.extend(bullets(&[
        "La forme canonique donne le sommet.",
        "Le signe de $Δ$ donne le nombre de racines.",
        "Le trinôme est du signe de $a$ à l’extérieur des racines.",
    ]));
    finish(&mut doc, b);
    Ok(doc)
}

fn history() -> Result<Document> {
    let mut doc = document(
        "La révolution industrielle",
        "Histoire — La révolution industrielle",
    )?;
    let frise = figure(
        &mut doc,
        (470.0, 122.0),
        "Frise des grandes innovations de 1769 à 1879",
        timeline,
    )?;
    let mut b = vec![
        lesson_header("Histoire — L’Europe industrielle", "19 / 01"),
        styled("heading1", "La révolution industrielle"),
        p(
            "À partir de la fin du XVIII^{e} siècle, d’abord en Grande-Bretagne puis sur le continent, la production passe de l’atelier à l’usine. Les sociétés européennes en sortent transformées.",
        ),
        section_heading("01", "Une transformation des techniques"),
        boxed(
            "definition",
            "Définition",
            "**Révolution industrielle** : passage d’une économie surtout agricole et artisanale à une économie dominée par l’industrie mécanisée.",
        ),
        p(
            "La **machine à vapeur**, perfectionnée par James Watt, fournit une énergie que l’on peut installer partout. Alimentée par le **charbon**, elle actionne les métiers à tisser, les pompes des mines, puis les locomotives et les navires.",
        ),
        frise,
        styled("caption", "Figure 1 — repères, 1769-1879"),
        grid(
            &[60.0, 262.9, 150.0],
            1,
            &["Date", "Innovation", "Domaine"],
            &[
                &["1769", "Brevet de Watt pour la machine à vapeur", "Énergie"],
                &["1785", "Métier à tisser mécanique de Cartwright", "Textile"],
                &["1830", "Ligne Liverpool – Manchester", "Transports"],
                &["1856", "Procédé Bessemer pour l’acier", "Sidérurgie"],
                &["1879", "Lampe à incandescence d’Edison", "Électricité"],
            ],
        ),
        styled("caption", "Tableau 1 — quelques innovations"),
        section_heading("02", "Une société transformée"),
        p(
            "Les usines attirent une main-d’œuvre venue des campagnes. Les villes grandissent vite, souvent sans logements ni réseaux suffisants.",
        ),
        boxed(
            "definition",
            "Définition",
            "**Exode rural** : départ durable d’habitants des campagnes vers les villes.",
        ),
    ];
    b.extend(bullets(&[
        "La **bourgeoisie** possède les capitaux, les usines et les banques.",
        "Les **ouvriers** vendent leur travail pour un salaire ; les journées sont longues.",
        "Les **classes moyennes** se développent : employés, ingénieurs, commerçants.",
    ]));
    b.extend([
        boxed(
            "warning",
            "Attention",
            "« Révolution » ne veut pas dire changement brutal : la transformation s’étale sur plus d’un siècle et n’avance pas partout au même rythme.",
        ),
        section_heading("03", "Les premières lois sociales en France"),
        grid(
            &[90.0, 382.9],
            1,
            &["Date", "Loi"],
            &[
                &["1841", "Travail des enfants limité dans les manufactures ; interdit avant 8 ans."],
                &["1864", "La coalition n’est plus un délit : la grève devient possible."],
                &["1884", "Loi Waldeck-Rousseau : les syndicats sont autorisés."],
            ],
        ),
        styled("caption", "Tableau 2 — trois dates"),
        boxed(
            "exercise",
            "Question",
            "Expliquer en quelques lignes pourquoi la machine à vapeur change l’emplacement des usines.",
        ),
    ]);
    b.extend(solution(
        "Éléments de réponse",
        &["Avant elle, les ateliers mécanisés dépendent surtout des cours d’eau. Avec la vapeur, on peut les installer près du charbon, de la main-d’œuvre ou des voies de transport."],
    ));
    finish(&mut doc, b);
    Ok(doc)
}

fn physics() -> Result<Document> {
    let mut doc = document("Solutions et concentration", "Physique-chimie — Solutions")?;
    let mut b = vec![
        lesson_header("Physique-chimie — Constitution de la matière", "26 / 01"),
        styled("heading1", "Solutions et concentration"),
        section_heading("01", "Quantité de matière"),
        boxed(
            "definition",
            "Définition",
            "La **mole** est l’unité de quantité de matière : une mole contient $6,022×10^23$ entités.",
        ),
        p(
            "La quantité de matière $n$ d’un échantillon se déduit de sa masse $m$ et de la masse molaire $M$ :",
        ),
        equation("n=m/M"),
        grid(
            &[90.0, 232.9, 150.0],
            1,
            &["Symbole", "Grandeur", "Unité"],
            &[
                &["$n$", "quantité de matière", "mol"],
                &["$m$", "masse de l’échantillon", "g"],
                &["$M$", "masse molaire", "g·mol^{−1}"],
            ],
        ),
        styled("caption", "Tableau 1 — grandeurs et unités"),
        section_heading("02", "Concentration d’une solution"),
        boxed(
            "definition",
            "Définition",
            "La **concentration en quantité de matière** d’un soluté est la quantité dissoute par litre de solution.",
        ),
        equation("c=n/V"),
        p("La concentration en masse $c_m$ s’en déduit :"),
        equation("c_m=m/V=c×M"),
        boxed(
            "warning",
            "Attention",
            "$V$ est le volume de la **solution**, exprimé en litres, et non celui du solvant versé au départ.",
        ),
        section_heading("03", "Dilution"),
        p(
            "Diluer, c’est ajouter du solvant. La quantité de soluté ne change pas entre la solution mère (indice 0) et la solution fille (indice 1) :",
        ),
        boxed("formula", "Formule à retenir", "c₀ × V₀ = c₁ × V₁"),
    ];
    b.extend(steps(&[
        "Prélever le volume $V_0$ de solution mère à la pipette jaugée.",
        "Le verser dans une fiole jaugée de volume $V_1$.",
        "Ajouter de l’eau distillée aux deux tiers, puis agiter.",
        "Compléter jusqu’au trait de jauge et homogénéiser.",
    ]));
    b.extend([
        on_new_page(section_heading("04", "Exercice corrigé")),
        boxed(
            "exercise",
            "Exercice",
            "On dissout $9,0$ g de glucose C_{6}H_{12}O_{6} dans de l’eau pour obtenir $250$ mL de solution. Données : $M=180$ g·mol^{−1}.\n1. Calculer la concentration $c_0$.\n2. Quel volume prélever pour préparer $100$ mL de solution à $0,050$ mol·L^{−1} ?",
        ),
    ]);
    b.extend(solution(
        "Correction",
        &[
            "**1.** La quantité de glucose dissoute vaut :",
            "$n=m/M=(9,0)/180=0,050 \"mol\"$",
            "La concentration de la solution mère est donc :",
            "$c_0=n/V=(0,050)/(0,250)=0,20 \"mol·L\"^(-1)$",
            "**2.** La quantité de glucose se conserve lors de la dilution :",
            "$V_0=(c_1×V_1)/c_0=(0,050×100)/(0,20)=25 \"mL\"$",
            "On prélève **25 mL** de solution mère à la pipette jaugée, que l’on complète à 100 mL.",
        ],
    ));
    b.extend([styled("heading2", "À retenir")]);
    b.extend(bullets(&[
        "$n=m/M$ relie la masse à la quantité de matière.",
        "$c=n/V$, avec le volume de la solution.",
        "Une dilution conserve la quantité de soluté.",
    ]));
    finish(&mut doc, b);
    Ok(doc)
}

// ----- identifiants stables et fichiers -----

/// Remplace les identifiants tirés au hasard par des numéros : mêmes octets à chaque fois.
fn renumber(blocks: &mut [Arc<Block>], next: &mut u32) {
    for b in blocks {
        let b = Arc::make_mut(b);
        *next += 1;
        b.id = format!("b_{:08}", *next);
        if let BlockKind::Table { rows, .. } = &mut b.kind {
            for c in rows.iter_mut().flat_map(|r| &mut r.cells) {
                renumber(&mut c.blocks, next);
            }
        }
    }
}

fn settle(doc: &mut Document, key: &str) {
    doc.manifest.id = format!("d_{key}");
    doc.manifest.created = DATE.into();
    doc.manifest.modified = DATE.into();
    let mut next = 0;
    for (i, s) in doc.sections.iter_mut().enumerate() {
        s.id = format!("s_{:08}", i + 1);
        renumber(&mut s.blocks, &mut next);
        for hf in [&mut s.header, &mut s.footer].into_iter().flatten() {
            renumber(&mut hf.blocks, &mut next);
        }
    }
}

fn pages(engine: &mut LayoutEngine, doc: &Document, out: &Path, name: &str) -> Result {
    let layout = engine.layout(doc, &Default::default());
    for (i, page) in layout.pages.iter().enumerate() {
        for (percent, suffix) in [(1.0, ""), (1.5, "@150")] {
            let pix = cahier_layout::render::page(page, percent * 96.0 / 72.0);
            let file = out.join(format!("{name}-{}{suffix}.png", i + 1));
            std::fs::write(file, png_bytes(&pix)?)?;
        }
    }
    println!("{name} : {} page(s)", layout.pages.len());
    Ok(())
}

fn main() -> Result {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../exemples");
    std::fs::create_dir_all(&folder)?;
    let png = std::env::args().nth(1).map(PathBuf::from);
    let mut engine = LayoutEngine::default();
    for (file, key, mut doc) in [
        ("maths-second-degre", "maths000", maths()?),
        ("histoire-revolution-industrielle", "histoire", history()?),
        ("physique-chimie-solutions", "physique", physics()?),
    ] {
        settle(&mut doc, key);
        format::save(&doc, &folder.join(format!("{file}.dpr")))?;
        if let Some(out) = &png {
            std::fs::create_dir_all(out)?;
            pages(&mut engine, &doc, out, file)?;
        }
    }
    if let Some(out) = &png {
        for t in template::TEMPLATES {
            let doc = template::create(t.id).ok_or("modèle")?;
            pages(&mut engine, &doc, out, &format!("modele-{}", t.id))?;
        }
    }
    Ok(())
}
