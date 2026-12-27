//! `styles.xml` et `numbering.xml`. Les styles de la charte sont reconnus par leur nom et
//! prennent les réglages du fichier ; chaque style est aplati (réglages hérités compris).

use std::collections::{BTreeMap, HashMap};

use cahier_core::model::Tab;
use cahier_core::styles::{ListDef, ListLevel, Style, StyleSheet};
use cahier_core::{Marks, ParProps};
use serde_json::Value;

use crate::Report;
use crate::props::{self, Fonts};
use crate::xml::{Node, NodeExt, number};

#[derive(Clone, Default)]
pub struct WordStyle {
    pub name: String,
    pub kind: String,
    pub based: Option<String>,
    pub par: ParProps,
    pub marks: Marks,
    pub num: Option<(String, u8)>,
    /// Bordures, marges et mises en forme conditionnelles d'un style de tableau.
    pub table: TableStyle,
}

/// Ce qu'un style de tableau apporte : réglages du tableau et de chaque zone.
#[derive(Clone, Default)]
pub struct TableStyle {
    pub borders: BTreeMap<String, Option<cahier_core::model::Border>>,
    pub margins: [Option<f64>; 4],
    pub fill: Option<String>,
    pub valign: Option<String>,
    pub row_band: usize,
    pub zones: BTreeMap<String, Zone>,
}

#[derive(Clone, Default)]
pub struct Zone {
    pub par: ParProps,
    pub marks: Marks,
    pub fill: Option<String>,
    pub borders: BTreeMap<String, Option<cahier_core::model::Border>>,
    pub valign: Option<String>,
}

#[derive(Default)]
pub struct Styles {
    pub map: HashMap<String, WordStyle>,
    pub default_par: ParProps,
    pub default_marks: Marks,
    pub default_paragraph: Option<String>,
    pub default_table: Option<String>,
}

/// Marges `top`/`left`/`bottom`/`right` en points, rangées haut, droite, bas, gauche.
pub fn margins(node: Node) -> [Option<f64>; 4] {
    let get = |a: &str, b: &str| {
        node.child(a)
            .or_else(|| node.child(b))
            .and_then(|c| c.at("w"))
            .and_then(props::tw)
    };
    [
        get("top", "top"),
        get("right", "end"),
        get("bottom", "bottom"),
        get("left", "start"),
    ]
}

pub fn borders(
    node: Node,
    report: &mut Report,
) -> BTreeMap<String, Option<cahier_core::model::Border>> {
    node.elements()
        .into_iter()
        .map(|c| {
            let name = match c.name() {
                "start" => "left",
                "end" => "right",
                n => n,
            };
            (name.to_string(), props::border(c, report))
        })
        .collect()
}

pub fn valign(node: Node) -> Option<String> {
    node.val("vAlign").map(|v| v.to_string())
}

fn num_ref(ppr: Node) -> Option<(String, u8)> {
    let n = ppr.child("numPr")?;
    let level = n
        .val("ilvl")
        .and_then(number)
        .unwrap_or(0.0)
        .clamp(0.0, 8.0) as u8;
    Some((n.val("numId").unwrap_or("").to_string(), level))
}

impl Styles {
    pub fn read(root: Option<Node>, fonts: &Fonts, report: &mut Report) -> Styles {
        let mut s = Styles::default();
        let Some(root) = root else { return s };
        if let Some(d) = root.child("docDefaults") {
            if let Some(r) = d.child("rPrDefault").and_then(|x| x.child("rPr")) {
                s.default_marks = props::marks(r, fonts, report);
            }
            if let Some(p) = d.child("pPrDefault").and_then(|x| x.child("pPr")) {
                s.default_par = props::par(p, report);
            }
        }
        for x in root.elements().into_iter().filter(|x| x.name() == "style") {
            let Some(id) = x.at("styleId") else { continue };
            let kind = x.at("type").unwrap_or("paragraph").to_string();
            let mut w = WordStyle {
                name: x.val("name").unwrap_or(id).to_string(),
                kind: kind.clone(),
                based: x.val("basedOn").map(str::to_string),
                ..Default::default()
            };
            // Les réglages ignorés d'un style inutilisé ne comptent pas.
            let mut quiet = Report::default();
            if let Some(p) = x.child("pPr") {
                w.par = props::par(p, &mut quiet);
                w.num = num_ref(p);
            }
            if let Some(r) = x.child("rPr") {
                w.marks = props::marks(r, fonts, &mut quiet);
            }
            if kind == "table" {
                let t = &mut w.table;
                if let Some(pr) = x.child("tblPr") {
                    if let Some(b) = pr.child("tblBorders") {
                        t.borders = borders(b, &mut quiet);
                    }
                    if let Some(m) = pr.child("tblCellMar") {
                        t.margins = margins(m);
                    }
                    t.row_band = pr
                        .val("tblStyleRowBandSize")
                        .and_then(number)
                        .unwrap_or(1.0)
                        .max(0.0) as usize;
                }
                if let Some(c) = x.child("tcPr") {
                    t.fill = c.child("shd").and_then(props::fill);
                    t.valign = valign(c);
                }
                for z in x
                    .elements()
                    .into_iter()
                    .filter(|z| z.name() == "tblStylePr")
                {
                    let mut zone = Zone::default();
                    if let Some(p) = z.child("pPr") {
                        zone.par = props::par(p, &mut quiet);
                    }
                    if let Some(r) = z.child("rPr") {
                        zone.marks = props::marks(r, fonts, &mut quiet);
                    }
                    if let Some(c) = z.child("tcPr") {
                        zone.fill = c.child("shd").and_then(props::fill);
                        zone.valign = valign(c);
                        if let Some(b) = c.child("tcBorders") {
                            zone.borders = borders(b, &mut quiet);
                        }
                    }
                    t.zones.insert(z.at("type").unwrap_or("").to_string(), zone);
                }
            }
            let default = matches!(x.at("default"), Some("1" | "true"));
            if default && kind == "paragraph" {
                s.default_paragraph = Some(id.to_string());
            }
            if default && kind == "table" {
                s.default_table = Some(id.to_string());
            }
            s.map.insert(id.to_string(), w);
        }
        s
    }

    /// Chaîne d'héritage, racine d'abord.
    pub fn chain(&self, id: Option<&str>) -> Vec<&WordStyle> {
        let mut out = Vec::new();
        let mut next = id;
        while let Some(s) = next.and_then(|i| self.map.get(i)) {
            if out.len() > 16 {
                break;
            }
            out.push(s);
            next = s.based.as_deref();
        }
        out.reverse();
        out
    }

    /// Numérotation portée par le style ou ses parents.
    pub fn numbering(&self, id: Option<&str>) -> Option<(String, u8)> {
        let mut out: Option<(String, u8)> = None;
        for s in self.chain(id) {
            if let Some((n, l)) = &s.num {
                let n = if n.is_empty() {
                    out.as_ref().map(|o| o.0.clone()).unwrap_or_default()
                } else {
                    n.clone()
                };
                out = Some((n, *l));
            }
        }
        out
    }

    /// Mise en forme effective d'un paragraphe de style `id`, avec `under` (style de tableau)
    /// entre les réglages par défaut et le style : le style de paragraphe l'emporte, `Normal`
    /// compris pour ce qu'il précise.
    pub fn effective(&self, id: Option<&str>, under: Option<(&ParProps, &Marks)>) -> Look {
        let mut par = self.default_par.clone();
        let mut marks = self.default_marks.clone();
        if let Some((p, m)) = under {
            merge_par(&mut par, p);
            marks.overlay(m);
        }
        for s in self.chain(id) {
            merge_par(&mut par, &s.par);
            marks.overlay(&s.marks);
        }
        Look::complete(par, marks)
    }
}

/// Espace « automatique » de Word.
pub const AUTO_SPACE: f64 = 14.0;

impl Styles {
    /// Vrai si les réglages par défaut ou un style demandent un espacement automatique.
    pub fn uses_auto_spacing(&self) -> bool {
        self.map
            .values()
            .map(|s| &s.par)
            .chain([&self.default_par])
            .any(|p| p.space_before == Some(AUTO_SPACE) || p.space_after == Some(AUTO_SPACE))
    }
}

/// Comme `overlay`, mais les tabulations s'ajoutent (et `clear` retire), comme dans Word.
pub fn merge_par(base: &mut ParProps, over: &ParProps) {
    let tabs = over.tabs.as_ref().map(|new| {
        let mut all: Vec<Tab> = base.tabs.clone().unwrap_or_default();
        for t in new {
            all.retain(|x| (x.pos - t.pos).abs() > 0.5);
            if t.align != "clear" {
                all.push(t.clone());
            }
        }
        all.sort_by(|a, b| a.pos.total_cmp(&b.pos));
        all
    });
    let old = base.clone();
    base.overlay(over);
    if tabs.is_some() {
        base.tabs = tabs;
    }
    // Un retrait partiel n'efface pas les autres côtés.
    if over.indent_first.is_none() {
        base.indent_first = old.indent_first;
    }
}

/// Mise en forme complète : chaque réglage que Cahier hériterait a une valeur.
#[derive(Clone, Default)]
pub struct Look {
    pub par: ParProps,
    pub marks: Marks,
}

impl Look {
    fn complete(mut par: ParProps, mut marks: Marks) -> Look {
        par.align.get_or_insert("left".into());
        par.space_before.get_or_insert(0.0);
        par.space_after.get_or_insert(0.0);
        par.line
            .get_or_insert(cahier_core::model::LineSpacing::Multiple(1.0));
        par.widow_control.get_or_insert(true);
        marks.size.get_or_insert(10.0);
        marks.font.get_or_insert("Times New Roman".into());
        marks.color.get_or_insert("#000000".into());
        Look { par, marks }
    }
}

fn object<T: serde::Serialize>(v: &T) -> serde_json::Map<String, Value> {
    match serde_json::to_value(v) {
        Ok(Value::Object(m)) => m,
        _ => Default::default(),
    }
}

/// Valeur neutre d'un réglage, pour annuler ce qu'un style de base poserait.
fn neutral(key: &str) -> Option<Value> {
    Some(match key {
        "b" | "i" | "u" | "s" | "caps" | "smallCaps" | "hidden" | "keepNext" | "keepLines"
        | "pageBreakBefore" | "contextualSpacing" => Value::Bool(false),
        "indentLeft" | "indentRight" | "indentFirst" | "spaceBefore" | "spaceAfter" | "spacing" => {
            0.into()
        }
        "widowControl" => Value::Bool(true),
        "tabs" => Value::Array(Vec::new()),
        "border" => serde_json::json!({}),
        "va" => "base".into(),
        _ => return None,
    })
}

/// Ce qu'il faut écrire par-dessus `base` pour obtenir `wanted`.
pub fn diff<T>(wanted: &T, base: &T) -> T
where
    T: serde::Serialize + serde::de::DeserializeOwned + Default,
{
    let (w, b) = (object(wanted), object(base));
    let mut out = serde_json::Map::new();
    for (k, v) in &w {
        if b.get(k) != Some(v) && !(b.get(k).is_none() && neutral(k).as_ref() == Some(v)) {
            out.insert(k.clone(), v.clone());
        }
    }
    for k in b.keys() {
        if !w.contains_key(k)
            && let Some(n) = neutral(k)
            && b.get(k) != Some(&n)
        {
            out.insert(k.clone(), n);
        }
    }
    serde_json::from_value(Value::Object(out)).unwrap_or_default()
}

/// Identifiant de la charte d'un nom de style, avec son rang de priorité (0 : nom de la charte).
fn charter_id(name: &str) -> Option<(&'static str, u8)> {
    let n = name
        .to_lowercase()
        .replace(" - ", "-")
        .replace("- ", "-")
        .replace('\u{2019}', "'");
    Some(match n.as_str() {
        "normal" => ("normal", 0),
        "body text" | "corps de texte" => ("bodyText", 0),
        "titre 1-thème" => ("heading1", 0),
        "heading 1" | "titre 1" => ("heading1", 1),
        "titre 2-chapitre" => ("heading2", 0),
        "heading 2" | "titre 2" => ("heading2", 1),
        "titre 3-section" => ("heading3", 0),
        "heading 3" | "titre 3" => ("heading3", 1),
        "titre 4-sous-partie" => ("heading4", 0),
        "heading 4" | "titre 4" => ("heading4", 1),
        "heading 5" | "titre 5" => ("heading5", 1),
        "heading 6" | "titre 6" => ("heading6", 1),
        "heading 7" | "titre 7" => ("heading7", 1),
        "heading 8" | "titre 8" => ("heading8", 1),
        "heading 9" | "titre 9" => ("heading9", 1),
        "title" | "titre" => ("title", 0),
        "subtitle" | "sous-titre" => ("subtitle", 0),
        "quote" | "citation" => ("quote", 0),
        "caption" | "légende" => ("caption", 0),
        "étiquette" => ("label", 0),
        "définition" => ("definition", 0),
        "formule à retenir" => ("formula", 0),
        "attention-remarque" => ("warning", 0),
        "exercice" => ("exercise", 0),
        "correction" => ("solution", 0),
        "list paragraph" | "paragraphe de liste" => ("listParagraph", 0),
        "list bullet" | "liste à puces" => ("listBullet", 0),
        "list number" | "liste numérotée" => ("listNumber", 0),
        "liste a-b-c" => ("listLetter", 0),
        "header" | "en-tête" => ("header", 0),
        "footer" | "pied de page" => ("footer", 0),
        "footnote text" | "note de bas de page" => ("footnoteText", 0),
        "hyperlink" | "lien hypertexte" => ("hyperlink", 0),
        "footnote reference" => ("footnoteReference", 0),
        "strong" | "élevé" => ("strong", 0),
        "en-tête de leçon" => ("lessonHeader", 0),
        _ => return None,
    })
}

/// Styles du document importé et correspondance des identifiants de Word.
pub struct Mapping {
    pub sheet: StyleSheet,
    pub ids: HashMap<String, String>,
}

impl Mapping {
    pub fn new(styles: &Styles) -> Mapping {
        let mut sheet = StyleSheet::charter();
        let mut ids = HashMap::new();
        let mut word: Vec<(&String, &WordStyle)> = styles
            .map
            .iter()
            .filter(|(_, s)| s.kind == "paragraph" || s.kind == "character")
            .collect();
        // Le nom exact de la charte l'emporte sur le style intégré de même rang.
        word.sort_by_key(|(id, s)| (charter_id(&s.name).map_or(9, |c| c.1), id.as_str()));
        let mut taken: HashMap<String, ()> = HashMap::new();
        for (id, s) in &word {
            let default = styles.default_paragraph.as_deref() == Some(id.as_str());
            let known = if default {
                Some("normal")
            } else {
                charter_id(&s.name).map(|c| c.0)
            };
            let new = match known {
                Some(k) => k.to_string(),
                None => {
                    let clean: String = id
                        .chars()
                        .filter(char::is_ascii_alphanumeric)
                        .take(40)
                        .collect();
                    let mut name = format!("w{clean}");
                    while sheet.styles.contains_key(&name) {
                        name.push('x');
                    }
                    name
                }
            };
            ids.insert((*id).clone(), new.clone());
            if taken.insert(new.clone(), ()).is_some() {
                continue;
            }
            let entry = sheet.styles.entry(new.clone()).or_insert_with(|| Style {
                kind: s.kind.clone(),
                next: (s.kind == "paragraph").then(|| "normal".into()),
                ..Default::default()
            });
            entry.name = s.name.chars().take(80).collect();
            entry.based = None;
            if s.kind == "paragraph" {
                let look = styles.effective(Some(id), None);
                entry.par = look.par;
                entry.text = look.marks;
            } else {
                let mut marks = Marks::default();
                for c in styles.chain(Some(id)) {
                    marks.overlay(&c.marks);
                }
                entry.text = marks;
            }
        }
        if styles.default_paragraph.is_none() {
            let look = styles.effective(None, None);
            if let Some(n) = sheet.styles.get_mut("normal") {
                n.par = look.par;
                n.text = look.marks;
            }
        }
        // Un style absent du fichier ne garde pas l'interligne aéré de la charte.
        if let Some(b) = sheet.styles.get_mut("bodyText")
            && !taken.contains_key("bodyText")
        {
            b.par = ParProps::default();
            b.text = Marks::default();
        }
        // Les autres styles se comparent à Normal : on les complète par rapport à lui.
        let normal = sheet.styles.get("normal").cloned().unwrap_or_default();
        for (id, s) in sheet.styles.iter_mut() {
            if id != "normal"
                && s.kind == "paragraph"
                && s.based.is_none()
                && taken.contains_key(id)
            {
                s.par = diff(&s.par, &normal.par);
                s.text = diff(&s.text, &normal.text);
            }
        }
        Mapping { sheet, ids }
    }

    /// Mise en forme que Cahier donnera à un paragraphe de ce style, sans surcharge.
    pub fn shown(&self, id: &str) -> Look {
        let mut block = cahier_core::Block::paragraph(id, Vec::new());
        block.style = Some(id.into());
        let (par, marks) = self.sheet.resolve_par(&block);
        Look { par, marks }
    }
}

#[derive(Clone)]
struct Level {
    def: ListLevel,
}

/// Un `w:num` : abstractId, redémarrages par niveau, niveaux redéfinis.
type Num = (String, BTreeMap<u8, u32>, Vec<(u8, Level)>);

/// Numérotations : un `w:num` mène à une liste de Cahier et, parfois, à un redémarrage.
#[derive(Default)]
pub struct Numbering {
    abstracts: HashMap<String, Vec<Level>>,
    nums: HashMap<String, Num>,
}

fn level(x: Node, report: &mut Report) -> Level {
    let format = x.val("numFmt").unwrap_or("decimal");
    let text = x.val("lvlText").unwrap_or("");
    let mut font = "";
    if let Some(f) = x.child("rPr").and_then(|r| r.child("rFonts")) {
        font = f.at("ascii").unwrap_or("");
    }
    let (format, text) = match format {
        "bullet" => {
            let shown: String = text
                .chars()
                .map(|c| {
                    let code = u32::from(c);
                    match crate::symbols::map(font, code) {
                        Some(s) => s,
                        // Courier « o » : le rond creux de Word.
                        None if c == 'o' && font.contains("Courier") => "○".into(),
                        None if (0xF000..=0xF0FF).contains(&code) => "•".into(),
                        None => c.to_string(),
                    }
                })
                .collect();
            ("bullet", shown)
        }
        "decimal" | "lowerLetter" | "upperLetter" | "lowerRoman" | "upperRoman" => {
            (format, text.to_string())
        }
        "none" => ("bullet", text.to_string()),
        other => {
            report.add(format!("numérotation « {other} » rendue en chiffres"));
            ("decimal", text.to_string())
        }
    };
    if x.child("lvlPicBulletId").is_some() {
        report.add("puce en image remplacée par un caractère".into());
    }
    let ind = x.child("pPr").and_then(|p| p.child("ind"));
    let get = |a: &str, b: &str| {
        ind.and_then(|i| i.at(a).or(i.at(b)))
            .and_then(props::tw)
            .unwrap_or(0.0)
    };
    Level {
        def: ListLevel {
            format: format.into(),
            text: text.chars().take(32).collect(),
            indent: get("left", "start"),
            hanging: get("hanging", "hanging"),
            start: x.val("start").and_then(number).unwrap_or(1.0).max(0.0) as u32,
            legal: x
                .child("isLgl")
                .is_some_and(|l| !matches!(l.at("val"), Some("0" | "false" | "off"))),
        },
    }
}

impl Numbering {
    pub fn read(root: Option<Node>, report: &mut Report) -> Numbering {
        let mut n = Numbering::default();
        let Some(root) = root else { return n };
        let mut links: HashMap<String, String> = HashMap::new();
        let mut styled: HashMap<String, String> = HashMap::new();
        for x in root.elements() {
            if x.name() != "abstractNum" {
                continue;
            }
            let Some(id) = x.at("abstractNumId") else {
                continue;
            };
            let levels = x
                .elements()
                .into_iter()
                .filter(|l| l.name() == "lvl")
                .take(9)
                .map(|l| level(l, report))
                .collect();
            if let Some(s) = x.val("numStyleLink") {
                links.insert(id.to_string(), s.to_string());
            }
            if let Some(s) = x.val("styleLink") {
                styled.insert(s.to_string(), id.to_string());
            }
            n.abstracts.insert(id.to_string(), levels);
        }
        for (id, style) in links {
            if let Some(levels) = styled.get(&style).and_then(|a| n.abstracts.get(a)).cloned() {
                n.abstracts.insert(id, levels);
            }
        }
        for x in root.elements() {
            if x.name() != "num" {
                continue;
            }
            let (Some(id), Some(abs)) = (x.at("numId"), x.val("abstractNumId")) else {
                continue;
            };
            let mut starts = BTreeMap::new();
            let mut over = Vec::new();
            for o in x
                .elements()
                .into_iter()
                .filter(|o| o.name() == "lvlOverride")
            {
                let l = o.at("ilvl").and_then(number).unwrap_or(0.0).clamp(0.0, 8.0) as u8;
                if let Some(s) = o.val("startOverride").and_then(number) {
                    starts.insert(l, s.max(0.0) as u32);
                }
                if let Some(lvl) = o.child("lvl") {
                    over.push((l, level(lvl, report)));
                }
            }
            n.nums
                .insert(id.to_string(), (abs.to_string(), starts, over));
        }
        n
    }

    /// Le fichier définit-il cette numérotation ? Sinon Word ne montre rien non plus.
    pub fn knows(&self, num: &str) -> bool {
        self.nums.contains_key(num)
    }

    /// Liste de Cahier d'un `numId`, créée dans `sheet` à la demande, et redémarrage éventuel.
    pub fn list(
        &self,
        num: &str,
        level: u8,
        sheet: &mut StyleSheet,
        started: &mut HashMap<(String, u8), ()>,
    ) -> Option<(String, Option<u32>)> {
        let (abs, starts, over) = self.nums.get(num)?;
        let base = self.abstracts.get(abs)?;
        let id = if over.is_empty() {
            format!("a{abs}")
        } else {
            format!("n{num}")
        };
        if !sheet.lists.contains_key(&id) {
            let mut levels = base.clone();
            for (i, l) in over {
                if let Some(slot) = levels.get_mut(usize::from(*i)) {
                    *slot = l.clone();
                }
            }
            if levels.is_empty() {
                return None;
            }
            sheet.lists.insert(
                id.clone(),
                ListDef {
                    levels: levels.into_iter().map(|l| l.def).collect(),
                    extra: Default::default(),
                },
            );
        }
        let restart = starts
            .get(&level)
            .copied()
            .filter(|_| started.insert((num.to_string(), level), ()).is_none());
        Some((id, restart))
    }
}
