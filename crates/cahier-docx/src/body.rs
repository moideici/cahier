//! Le corps : paragraphes, segments, champs, notes, commentaires, sections.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use cahier_core::inline;
use cahier_core::model::{Blocks, HeaderFooter, ListRef, Manifest, PageSetup};
use cahier_core::{Block, BlockKind, Document, Inline, Marks, ParProps, Section, Seq};
use serde_json::{Value, json};

use crate::props::{self, Fonts};
use crate::styles::{Look, Mapping, Numbering, Styles, diff, merge_par};
use crate::xml::{M, Node, NodeExt, R, W, number};
use crate::{Package, Rels, Report};

/// Ce qui entoure les blocs en cours de lecture.
#[derive(Clone)]
pub struct Context {
    pub rels: Arc<Rels>,
    /// Réglages d'un style de tableau, sous ceux des styles de paragraphe.
    pub under: Option<Arc<(ParProps, Marks)>>,
    /// Dans une case ou une zone de texte.
    pub boxed: bool,
    /// Section courante : ses marges situent les objets flottants.
    pub page: PageSetup,
    pub depth: u8,
}

struct Field {
    instr: String,
    separated: bool,
    /// Le résultat est remplacé par un champ vivant.
    skip: bool,
}

struct Comment {
    block: String,
    quote: String,
    open: bool,
}

pub struct Parser<'p> {
    pub package: &'p Package,
    pub report: &'p mut Report,
    pub styles: Styles,
    pub map: Mapping,
    pub numbering: Numbering,
    pub fonts: Fonts,
    pub theme: HashMap<String, String>,
    pub line_widths: Vec<f64>,
    pub media: BTreeMap<String, Arc<[u8]>>,
    notes: serde_json::Map<String, Value>,
    note_parts: HashMap<bool, (String, Arc<Rels>)>,
    started: HashMap<(String, u8), ()>,
    fields: Vec<Field>,
    comments: BTreeMap<String, Comment>,
    bookmarks: HashMap<String, String>,
}

/// Morceau d'un paragraphe en cours d'assemblage.
#[allow(clippy::large_enum_variant)]
pub enum Piece {
    Inline(Inline),
    /// Saut de page ou de colonne.
    Break(&'static str),
    /// Équation, alignement, et vrai si Word la tient hors texte (`m:oMathPara`).
    Math(Seq, Option<String>, bool),
    /// Objet dessiné qui prend sa place après le paragraphe.
    Block(Block),
}

#[derive(Clone, Default)]
struct RunState {
    link: Option<String>,
    base: Marks,
}

pub fn import(package: &Package, title: &str, report: &mut Report) -> Result<Document, String> {
    let root_rels = package.rels("");
    let main = root_rels
        .values()
        .find(|(t, ext)| !ext && t.ends_with("document.xml"))
        .map_or_else(|| "word/document.xml".to_string(), |x| x.0.clone());
    let rels = Arc::new(package.rels(&main));
    let text = package
        .text(&main)
        .ok_or("ce fichier n’est pas un document Word")?;
    let xml = roxmltree::Document::parse(&text).map_err(|e| format!("document illisible : {e}"))?;
    let body = xml
        .root_element()
        .child("body")
        .ok_or("document Word sans corps")?;

    let part = |name: &str| {
        let fixed = format!("word/{name}");
        package.text(&fixed)
    };
    let theme_text = rels
        .values()
        .find(|(t, _)| t.contains("theme/"))
        .and_then(|(t, _)| package.text(t));
    let theme_xml = theme_text
        .as_deref()
        .and_then(|t| roxmltree::Document::parse(t).ok());
    let mut fonts = Fonts::default();
    let mut theme = HashMap::new();
    let mut line_widths = Vec::new();
    if let Some(t) = &theme_xml {
        let root = t.root_element();
        let latin = |name: &str| {
            root.find(name)
                .and_then(|f| f.child("latin"))
                .and_then(|l| l.at("typeface"))
                .and_then(props::font_name)
        };
        fonts.minor = latin("minorFont");
        fonts.major = latin("majorFont");
        if let Some(scheme) = root.find("clrScheme") {
            for c in scheme.elements() {
                if let Some(v) = c.elements().first() {
                    let value = v.at("lastClr").or(v.at("val")).and_then(props::hex);
                    if let Some(value) = value {
                        theme.insert(c.name().to_string(), value);
                    }
                }
            }
        }
        if let Some(l) = root.find("lnStyleLst") {
            line_widths = l
                .elements()
                .iter()
                .map(|l| l.num("w").unwrap_or(9525.0) / 12_700.0)
                .collect();
        }
    }

    let styles_text = part("styles.xml");
    let styles_xml = parse(&styles_text);
    let styles = Styles::read(
        styles_xml.as_ref().map(|d| d.root_element()),
        &fonts,
        report,
    );
    let numbering_text = part("numbering.xml");
    let numbering_xml = parse(&numbering_text);
    let numbering = Numbering::read(numbering_xml.as_ref().map(|d| d.root_element()), report);
    let settings_text = part("settings.xml");
    // Le réglage peut être écrit et éteint (`w:val="false"`) : on lit sa valeur.
    let even_odd = parse(&settings_text)
        .is_some_and(|d| d.root_element().toggle("evenAndOddHeaders") == Some(true));
    let map = Mapping::new(&styles);

    let mut p = Parser {
        package,
        report,
        styles,
        map,
        numbering,
        fonts,
        theme,
        line_widths,
        media: BTreeMap::new(),
        notes: Default::default(),
        note_parts: HashMap::new(),
        started: HashMap::new(),
        fields: Vec::new(),
        comments: BTreeMap::new(),
        bookmarks: HashMap::new(),
    };
    for (end, name) in [(false, "footnotes"), (true, "endnotes")] {
        let path = format!("word/{name}.xml");
        if let Some(t) = package.text(&path) {
            p.note_parts.insert(end, (t, Arc::new(package.rels(&path))));
        }
    }

    // Les sections se lisent d'abord : un objet flottant a besoin des marges de la sienne.
    let sects: Vec<Node> = body
        .descendants()
        .filter(|n| n.is(W, "sectPr") && !n.ancestors().any(|a| a.name() == "sectPrChange"))
        .collect();
    let pages: Vec<PageSetup> = sects.iter().map(|s| p.page_setup(*s)).collect();

    let mut sections: Vec<Section> = Vec::new();
    let mut blocks: Blocks = Vec::new();
    let mut index = 0;
    let mut previous: [Option<HeaderFooter>; 2] = [None, None];
    let mut context = Context {
        rels: rels.clone(),
        under: None,
        boxed: false,
        page: pages.first().cloned().unwrap_or_default(),
        depth: 0,
    };
    let mut pending: Vec<Piece> = Vec::new();
    let mut children = body.elements();
    let mut i = 0;
    while i < children.len() {
        let node = children[i];
        i += 1;
        // Les conteneurs transparents sont remplacés par leur contenu.
        if matches!(
            node.name(),
            "sdt" | "sdtContent" | "customXml" | "ins" | "moveTo" | "smartTag"
        ) {
            let inner = if node.name() == "sdt" {
                node.child("sdtContent")
                    .map_or(Vec::new(), |c| c.elements())
            } else {
                node.elements()
            };
            children.splice(i..i, inner);
            continue;
        }
        p.block_node(node, &context, &mut blocks, &mut pending);
        let ended = node
            .child("pPr")
            .and_then(|pr| pr.child("sectPr"))
            .or_else(|| node.is(W, "sectPr").then_some(node));
        let Some(sect) = ended else { continue };
        let section = p.section(
            sect,
            pages.get(index).cloned().unwrap_or_default(),
            std::mem::take(&mut blocks),
            &mut previous,
            even_odd,
            &context,
        );
        let continuous = sect.val("type") == Some("continuous");
        match sections.last_mut() {
            Some(last) if continuous && last.page == section.page => {
                last.blocks.extend(section.blocks);
            }
            last => {
                if continuous && last.is_some() {
                    p.report
                        .add("section continue rendue sur une nouvelle page".into());
                }
                sections.push(section);
            }
        }
        index += 1;
        context.page = pages.get(index).cloned().unwrap_or(context.page);
    }
    p.flush(&mut pending, &context, &mut blocks);
    if sections.is_empty() {
        let mut s = Section::new(Vec::new());
        s.blocks = std::mem::take(&mut blocks);
        sections.push(s);
    } else if let Some(last) = sections.last_mut() {
        last.blocks.extend(blocks);
    }
    for s in &mut sections {
        if s.blocks.is_empty() {
            s.blocks
                .push(Arc::new(Block::paragraph("normal", Vec::new())));
        }
    }
    let links = std::mem::take(&mut p.bookmarks);
    for s in &mut sections {
        link_blocks(&mut s.blocks, &links, p.report);
    }

    let core = package.text("docProps/core.xml");
    let created = core.as_deref().and_then(|t| {
        let d = roxmltree::Document::parse(t).ok()?;
        let c = d.root_element().child("created")?.text()?;
        (c.len() >= 19 && c.len() <= 32).then(|| c.to_string())
    });
    let annotations = p.annotations(&sections);
    Ok(Document {
        manifest: Manifest {
            id: cahier_core::id::new('d'),
            title: title.chars().take(200).collect(),
            lang: "fr-FR".into(),
            created: created.unwrap_or_else(cahier_core::format::now_iso),
            modified: cahier_core::format::now_iso(),
            extra: Default::default(),
        },
        sections,
        notes: p.notes,
        styles: p.map.sheet,
        annotations,
        media: p.media,
        other: Default::default(),
    })
}

/// Remplace les liens vers un signet par le bloc visé.
fn link_blocks(blocks: &mut Blocks, marks: &HashMap<String, String>, report: &mut Report) {
    for block in blocks {
        let needs = match &block.kind {
            BlockKind::Paragraph { content } => content.iter().any(
                |x| matches!(x, Inline::Text { marks, .. } if marks.link.as_deref().is_some_and(|l| l.starts_with("#bm:"))),
            ),
            BlockKind::Table { .. } => true,
            _ => false,
        };
        if !needs {
            continue;
        }
        match &mut Arc::make_mut(block).kind {
            BlockKind::Paragraph { content } => {
                for x in content {
                    if let Inline::Text { marks: m, .. } = x
                        && let Some(name) = m.link.as_deref().and_then(|l| l.strip_prefix("#bm:"))
                    {
                        m.link = marks.get(name).map(|id| format!("#{id}"));
                        if m.link.is_none() {
                            report.add("lien interne sans cible".into());
                        }
                    }
                }
            }
            BlockKind::Table { rows, .. } => {
                for c in rows.iter_mut().flat_map(|r| &mut r.cells) {
                    link_blocks(&mut c.blocks, marks, report);
                }
            }
            _ => {}
        }
    }
}

fn paragraph_block(id: &str, style: &str, par: &ParProps, list: &Option<ListRef>) -> Block {
    let mut b = Block::paragraph(style, Vec::new());
    b.id = id.to_string();
    b.par = par.clone();
    b.list = list.clone();
    b
}

impl Parser<'_> {
    /// Blocs d'un conteneur (case, zone de texte, en-tête, note).
    pub fn container(&mut self, node: Node, context: &Context) -> Blocks {
        let mut blocks = Blocks::new();
        let mut pending = Vec::new();
        if context.depth > 8 {
            self.report
                .add("contenu trop imbriqué : repris à plat".into());
            let text: String = node
                .descendants()
                .filter(|n| n.name() == "t")
                .filter_map(|n| n.text())
                .collect();
            blocks.push(Arc::new(Block::paragraph(
                "normal",
                vec![Inline::text(text)],
            )));
            return blocks;
        }
        for c in node.elements() {
            self.block_node(c, context, &mut blocks, &mut pending);
        }
        self.flush(&mut pending, context, &mut blocks);
        blocks
    }

    /// Contenu resté d'un paragraphe dont la marque a été supprimée, sans suivant.
    fn flush(&mut self, pending: &mut Vec<Piece>, context: &Context, out: &mut Blocks) {
        if !pending.is_empty() {
            let id = cahier_core::id::new('b');
            let pieces = std::mem::take(pending);
            let look = self.map.shown("normal");
            self.assemble(
                &id,
                "normal",
                &ParProps::default(),
                &None,
                pieces,
                None,
                &look,
                context,
                out,
            );
        }
    }

    fn block_node(
        &mut self,
        node: Node,
        context: &Context,
        out: &mut Blocks,
        pending: &mut Vec<Piece>,
    ) {
        match (node.ns(), node.name()) {
            (W, "p") => self.paragraph(node, context, out, pending),
            (W, "tbl") => {
                self.flush(pending, context, out);
                if let Some(b) = self.table(node, context) {
                    out.push(Arc::new(b));
                }
            }
            (W, "sdt" | "sdtContent" | "customXml" | "ins" | "moveTo" | "smartTag") => {
                let inner = if node.name() == "sdt" {
                    node.child("sdtContent")
                } else {
                    Some(node)
                };
                for c in inner.map_or(Vec::new(), |n| n.elements()) {
                    self.block_node(c, context, out, pending);
                }
            }
            (M, "oMathPara" | "oMath") => {
                let mut pieces = Vec::new();
                self.math(node, &mut pieces);
                let id = cahier_core::id::new('b');
                let look = self.map.shown("normal");
                self.assemble(
                    &id,
                    "normal",
                    &ParProps::default(),
                    &None,
                    pieces,
                    None,
                    &look,
                    context,
                    out,
                );
            }
            (W, "bookmarkStart") => {
                if let Some(name) = node.at("name") {
                    self.bookmarks.entry(name.to_string()).or_default();
                }
            }
            (W, "commentRangeStart") => self.comment_start(node, ""),
            (W, "commentRangeEnd") => self.comment_end(node),
            (
                W,
                "sectPr" | "tcPr" | "bookmarkEnd" | "proofErr" | "del" | "moveFrom" | "permStart"
                | "permEnd" | "sdtPr" | "sdtEndPr" | "moveFromRangeStart" | "moveFromRangeEnd"
                | "moveToRangeStart" | "moveToRangeEnd" | "customXmlPr",
            ) => {}
            (_, "AlternateContent") => {
                if let Some(c) = choose(node) {
                    for x in c.elements() {
                        self.block_node(x, context, out, pending);
                    }
                }
            }
            (_, name) => {
                self.report.add(format!("élément « {name} » du corps"));
                for p in node.descendants().filter(|n| n.is(W, "p")) {
                    self.paragraph(p, context, out, pending);
                }
            }
        }
    }

    fn paragraph(
        &mut self,
        node: Node,
        context: &Context,
        out: &mut Blocks,
        pending: &mut Vec<Piece>,
    ) {
        let ppr = node.child("pPr");
        let word_style = ppr
            .and_then(|p| p.val("pStyle"))
            .filter(|s| self.styles.map.contains_key(*s))
            .map(str::to_string)
            .or_else(|| self.styles.default_paragraph.clone());
        let style = word_style
            .as_deref()
            .and_then(|s| self.map.ids.get(s))
            .map_or("normal", String::as_str)
            .to_string();
        let under = context.under.as_ref().map(|u| (&u.0, &u.1));
        let wanted = self.styles.effective(word_style.as_deref(), under);
        let shown = self.map.shown(&style);
        let mut par = diff(&wanted.par, &shown.par);
        let base = diff(&wanted.marks, &shown.marks);

        let direct = ppr.map(|p| props::par(p, self.report)).unwrap_or_default();
        let mut merged = wanted.par.clone();
        merge_par(&mut merged, &direct);
        let mut over = direct.clone();
        if direct.tabs.is_some() {
            over.tabs = merged.tabs.clone();
        }
        par.overlay(&over);

        // Numérotation : celle du paragraphe, sinon celle du style.
        let own = ppr.and_then(|p| p.child("numPr"));
        let from_style = self.styles.numbering(word_style.as_deref());
        let num = match own {
            Some(n) => {
                let level = n
                    .val("ilvl")
                    .and_then(number)
                    .map(|l| l.clamp(0.0, 8.0) as u8);
                let id = n.val("numId").map(str::to_string);
                match (id, &from_style) {
                    (Some(id), _) => Some((id, level.unwrap_or(0))),
                    (None, Some((id, l))) => Some((id.clone(), level.unwrap_or(*l))),
                    (None, None) => None,
                }
            }
            None => from_style,
        };
        let mut list = None;
        if let Some((num, level)) = num.filter(|n| n.0 != "0") {
            match self
                .numbering
                .list(&num, level, &mut self.map.sheet, &mut self.started)
            {
                Some((id, restart)) => {
                    list = Some(ListRef { id, level, restart });
                    // Le style fixe lui-même son retrait : il l'emporte sur celui de la liste.
                    if own.is_none() {
                        par.indent_left = par.indent_left.or(wanted.par.indent_left);
                        par.indent_first = par.indent_first.or(wanted.par.indent_first);
                    }
                }
                None if self.numbering.knows(&num) => {
                    self.report.add("numérotation sans niveaux".into())
                }
                None => {}
            }
        }
        if context.boxed {
            // Dans une case, la mise en page resserre tout ce qui n'est pas dit.
            par.space_after = par.space_after.or(merged.space_after);
            par.line = par.line.or(merged.line);
        }

        let mark = ppr.and_then(|p| p.child("rPr"));
        let mark_size = mark
            .and_then(|r| props::marks(r, &self.fonts, &mut Report::default()).size)
            .or(wanted.marks.size);

        let id = cahier_core::id::new('b');
        let mut pieces = std::mem::take(pending);
        let state = RunState { link: None, base };
        self.inline_children(node, &state, context, &id, &mut pieces);
        // Marque de paragraphe supprimée en suivi : le contenu rejoint le suivant.
        if mark.is_some_and(|m| m.child("del").is_some() || m.child("moveFrom").is_some()) {
            *pending = pieces;
            return;
        }
        self.assemble(
            &id, &style, &par, &list, pieces, mark_size, &shown, context, out,
        );
        let breaks = ppr.and_then(|p| p.child("sectPr")).is_some();
        // Un paragraphe vide qui ne porte que la fin de section ne prend pas de place.
        if breaks
            && out.len() > 1
            && out
                .last()
                .is_some_and(|b| b.content().is_some_and(Vec::is_empty))
        {
            out.pop();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn assemble(
        &mut self,
        id: &str,
        style: &str,
        par: &ParProps,
        list: &Option<ListRef>,
        pieces: Vec<Piece>,
        mark_size: Option<f64>,
        shown: &Look,
        context: &Context,
        out: &mut Blocks,
    ) {
        let sized = |par: &ParProps| {
            let mut par = par.clone();
            if let Some(s) = mark_size
                && shown.marks.size != Some(s)
            {
                par.extra.insert("markSize".into(), json!(s));
            }
            par
        };
        // Un paragraphe fait seulement d'équations est hors texte, comme dans Word : un simple
        // blanc à côté suffit à la remettre dans le texte.
        let display = list.is_none()
            && pieces.iter().any(|p| matches!(p, Piece::Math(..)))
            && pieces.iter().all(|p| match p {
                Piece::Math(..) | Piece::Block(_) | Piece::Break(_) => true,
                Piece::Inline(Inline::Text { text, .. }) => text.is_empty(),
                Piece::Inline(Inline::Break) => true,
                Piece::Inline(_) => false,
            });
        let mut content: Vec<Inline> = Vec::new();
        let mut after: Vec<Block> = Vec::new();
        let start = out.len();
        let mut used = false;
        let mut broke = false;
        // Une équation hors texte entourée de texte coupe le paragraphe en blocs sans blanc.
        let mut cut = false;
        let emit = |content: &mut Vec<Inline>,
                    out: &mut Blocks,
                    used: &mut bool,
                    par: &ParProps,
                    list: &Option<ListRef>| {
            let mut content = std::mem::take(content);
            inline::normalize(&mut content);
            let block_id = if *used {
                cahier_core::id::new('b')
            } else {
                id.to_string()
            };
            *used = true;
            let empty = content.is_empty();
            let mut b = paragraph_block(
                &block_id,
                style,
                &if empty { sized(par) } else { par.clone() },
                list,
            );
            if let Some(c) = b.content_mut() {
                *c = content;
            }
            out.push(Arc::new(b));
        };
        let joined = |cut: bool| {
            let mut par = par.clone();
            if cut {
                par.space_before = Some(0.0);
            }
            par
        };
        for piece in pieces {
            match piece {
                // Le saut qui suivait l'équation est déjà fait par son bloc.
                Piece::Inline(Inline::Break)
                    if !display
                        && cut
                        && content.is_empty()
                        && out
                            .last()
                            .is_some_and(|b| matches!(b.kind, BlockKind::Math { .. })) => {}
                Piece::Math(m, jc, true) if !display && list.is_none() => {
                    if matches!(content.last(), Some(Inline::Break)) {
                        content.pop();
                    }
                    if content
                        .iter()
                        .any(|x| !matches!(x, Inline::Text { text, .. } if text.is_empty()))
                    {
                        let mut before = joined(cut);
                        before.space_after = Some(0.0);
                        emit(&mut content, out, &mut used, &before, list);
                        cut = true;
                    }
                    content.clear();
                    let mut b = Block::new(BlockKind::Math {
                        m,
                        jc: jc.filter(|j| j != "center"),
                        number: None,
                        lin: None,
                    });
                    if !used {
                        b.id = id.to_string();
                        used = true;
                    }
                    b.style = Some(style.into());
                    b.par = joined(cut);
                    b.par.space_after = Some(0.0);
                    out.push(Arc::new(b));
                    cut = true;
                }
                Piece::Inline(x) if !display => content.push(x),
                Piece::Inline(_) => {}
                Piece::Math(m, jc, _) => {
                    if display {
                        let mut b = Block::new(BlockKind::Math {
                            m,
                            jc: jc.filter(|j| j != "center"),
                            number: None,
                            lin: None,
                        });
                        if !used {
                            b.id = id.to_string();
                            used = true;
                        }
                        b.style = Some(style.into());
                        b.par = sized(par);
                        out.push(Arc::new(b));
                    } else {
                        content.push(Inline::Math { m });
                    }
                }
                Piece::Break(kind) => {
                    if content
                        .iter()
                        .any(|x| !matches!(x, Inline::Text { text, .. } if text.is_empty()))
                    {
                        emit(&mut content, out, &mut used, &joined(cut), list);
                    }
                    let mut b = Block::new(BlockKind::Break { kind: kind.into() });
                    b.style = Some(style.into());
                    out.push(Arc::new(b));
                    broke = true;
                }
                Piece::Block(b) => after.push(b),
            }
        }
        let text_left = !content.is_empty();
        if text_left || (out.len() == start && !broke && after.is_empty()) {
            emit(&mut content, out, &mut used, &joined(cut), list);
        } else if cut
            && let Some(last) = out.last_mut()
            && matches!(last.kind, BlockKind::Math { .. })
        {
            // Le dernier bloc garde le blanc après du paragraphe.
            Arc::make_mut(last).par.space_after = par.space_after;
        }
        for b in after {
            out.push(Arc::new(b));
        }
        let _ = context;
    }

    fn inline_children(
        &mut self,
        node: Node,
        state: &RunState,
        context: &Context,
        block: &str,
        pieces: &mut Vec<Piece>,
    ) {
        for c in node.elements() {
            self.inline_node(c, state, context, block, pieces);
        }
    }

    fn inline_node(
        &mut self,
        c: Node,
        state: &RunState,
        context: &Context,
        block: &str,
        pieces: &mut Vec<Piece>,
    ) {
        match (c.ns(), c.name()) {
            (W, "pPr") => {}
            (W, "r") => self.run(c, state, context, block, pieces),
            (W, "hyperlink") => {
                let mut state = state.clone();
                let external = c
                    .attribute((R, "id"))
                    .and_then(|id| context.rels.get(id))
                    .map(|x| x.0.clone());
                state.link = match (external, c.at("anchor")) {
                    (Some(url), anchor) => {
                        let url = anchor.map_or(url.clone(), |a| format!("{url}#{a}"));
                        Some(url)
                    }
                    (None, Some(a)) => Some(format!("#bm:{a}")),
                    (None, None) => None,
                };
                self.safe_link(&mut state.link);
                self.inline_children(c, &state, context, block, pieces);
            }
            (W, "fldSimple") => {
                let instr = c.at("instr").unwrap_or("");
                match live_field(instr) {
                    Some(f) => pieces.push(Piece::Inline(Inline::Field(f.into()))),
                    None => self.inline_children(c, state, context, block, pieces),
                }
            }
            (W, "ins" | "moveTo" | "smartTag" | "customXml" | "dir" | "bdo" | "sdtContent") => {
                self.inline_children(c, state, context, block, pieces)
            }
            (W, "sdt") => {
                if let Some(x) = c.child("sdtContent") {
                    self.inline_children(x, state, context, block, pieces);
                }
            }
            (M, "oMath" | "oMathPara") => self.math(c, pieces),
            (W, "bookmarkStart") => {
                if let Some(name) = c.at("name") {
                    self.bookmarks.insert(name.to_string(), block.to_string());
                }
            }
            (W, "commentRangeStart") => self.comment_start(c, block),
            (W, "commentRangeEnd") => self.comment_end(c),
            (
                W,
                "del" | "moveFrom" | "proofErr" | "bookmarkEnd" | "permStart" | "permEnd" | "sdtPr"
                | "sdtEndPr" | "moveFromRangeStart" | "moveFromRangeEnd" | "moveToRangeStart"
                | "moveToRangeEnd" | "customXmlPr" | "smartTagPr",
            ) => {}
            (_, "AlternateContent") => {
                if let Some(x) = choose(c) {
                    self.inline_children(x, state, context, block, pieces);
                }
            }
            (_, name) => {
                self.report
                    .add(format!("élément « {name} » d’un paragraphe"));
                for r in c.descendants().filter(|n| n.is(W, "r")) {
                    self.run(r, state, context, block, pieces);
                }
            }
        }
    }

    fn safe_link(&mut self, link: &mut Option<String>) {
        if let Some(l) = link
            && !l.starts_with("#bm:")
            && !cahier_core::format::link_is_safe(l)
        {
            self.report
                .add("lien vers un fichier ou un schéma refusé (texte gardé)".into());
            *link = None;
        }
    }

    fn math(&mut self, node: Node, pieces: &mut Vec<Piece>) {
        if node.name() == "oMathPara" {
            let jc = node
                .child("oMathParaPr")
                .and_then(|p| p.val("jc"))
                .map(|j| match j {
                    "left" => "left",
                    "right" => "right",
                    _ => "center",
                });
            for c in node.elements() {
                if c.is(M, "oMath") {
                    let split = lines(crate::math::sequence(c, self.report, 0));
                    push_lines(split, jc, true, pieces);
                } else if c.is(W, "r") && c.child("br").is_some() {
                    // Entre deux équations d'un même bloc : rien à garder.
                }
            }
        } else {
            let split = lines(crate::math::sequence(node, self.report, 0));
            push_lines(split, None, false, pieces);
        }
    }

    fn comment_start(&mut self, node: Node, block: &str) {
        if let Some(id) = node.at("id") {
            self.comments.insert(
                id.to_string(),
                Comment {
                    block: block.to_string(),
                    quote: String::new(),
                    open: true,
                },
            );
        }
    }

    fn comment_end(&mut self, node: Node) {
        if let Some(c) = node.at("id").and_then(|id| self.comments.get_mut(id)) {
            c.open = false;
        }
    }

    fn text(&mut self, text: &str, marks: &Marks, block: &str, pieces: &mut Vec<Piece>) {
        if text.is_empty() || self.fields.iter().any(|f| f.skip || !f.separated) {
            return;
        }
        for c in self.comments.values_mut().filter(|c| c.open) {
            if c.block.is_empty() {
                c.block = block.to_string();
            }
            if c.block == block && c.quote.len() < 400 {
                c.quote.push_str(text);
            }
        }
        pieces.push(Piece::Inline(Inline::styled(text, marks.clone())));
    }

    fn run(
        &mut self,
        node: Node,
        state: &RunState,
        context: &Context,
        block: &str,
        pieces: &mut Vec<Piece>,
    ) {
        let rpr = node.child("rPr");
        let style = rpr
            .and_then(|r| r.val("rStyle"))
            // Word ne tient pas compte d'un style de paragraphe posé sur des caractères.
            .filter(|s| {
                self.styles
                    .map
                    .get(*s)
                    .is_some_and(|w| w.kind == "character")
            })
            .and_then(|s| self.map.ids.get(s))
            .cloned();
        let mut marks = state.base.clone();
        if let Some(id) = &style {
            // Le style de caractères passe au-dessus des réglages venus du paragraphe.
            let mut plain = serde_json::to_value(&marks).unwrap_or_default();
            if let (Some(p), Some(s)) = (plain.as_object_mut(), self.map.sheet.styles.get(id))
                && let Ok(Value::Object(over)) = serde_json::to_value(&s.text)
            {
                p.retain(|k, _| !over.contains_key(k));
            }
            marks = serde_json::from_value(plain).unwrap_or_default();
            marks.style = Some(id.clone());
        }
        if let Some(r) = rpr {
            let direct = props::marks(r, &self.fonts, self.report);
            marks.overlay(&direct);
        }
        // Le lien ne garde que son adresse ; la teinte est celle du fichier.
        marks.link = state.link.clone();
        if let Some(f) = self.fields.last()
            && f.separated
            && let Some(url) = hyperlink_of(&f.instr)
        {
            marks.link = Some(url);
            self.safe_link(&mut marks.link);
        }
        for c in node.elements() {
            self.run_child(c, &marks, context, block, pieces);
        }
    }

    fn run_child(
        &mut self,
        c: Node,
        marks: &Marks,
        context: &Context,
        block: &str,
        pieces: &mut Vec<Piece>,
    ) {
        let hidden_by_field = self.fields.iter().any(|f| f.skip);
        match c.name() {
            "rPr"
            | "lastRenderedPageBreak"
            | "delText"
            | "delInstrText"
            | "footnoteRef"
            | "endnoteRef"
            | "annotationRef"
            | "separator"
            | "continuationSeparator" => {}
            "t" => self.text(c.text().unwrap_or(""), marks, block, pieces),
            "tab" => self.text("\t", marks, block, pieces),
            "ptab" => self.text("\t", marks, block, pieces),
            "noBreakHyphen" => self.text("\u{2011}", marks, block, pieces),
            "softHyphen" => self.text("\u{AD}", marks, block, pieces),
            "cr" => pieces.push(Piece::Inline(Inline::Break)),
            "br" => match c.at("type") {
                Some("page") => pieces.push(Piece::Break("page")),
                Some("column") => pieces.push(Piece::Break("column")),
                _ => pieces.push(Piece::Inline(Inline::Break)),
            },
            "sym" => {
                let font = c.at("font").unwrap_or("");
                let code = c
                    .at("char")
                    .and_then(|v| u32::from_str_radix(v, 16).ok())
                    .unwrap_or(0xFFFD);
                match crate::symbols::map(font, code) {
                    Some(s) => self.text(&s, marks, block, pieces),
                    None => {
                        self.report
                            .add(format!("symbole {font} {code:04X} sans équivalent sûr"));
                        let mut m = marks.clone();
                        m.font = props::font_name(font);
                        let s = char::from_u32(code).unwrap_or('\u{FFFD}').to_string();
                        self.text(&s, &m, block, pieces);
                    }
                }
            }
            "symEx" => {
                if let Some(s) = c
                    .at("char")
                    .and_then(|v| u32::from_str_radix(v, 16).ok())
                    .and_then(char::from_u32)
                {
                    self.text(&s.to_string(), marks, block, pieces);
                }
            }
            "pgNum" => pieces.push(Piece::Inline(Inline::Field("page".into()))),
            "fldChar" => match c.at("fldCharType") {
                Some("begin") => self.fields.push(Field {
                    instr: String::new(),
                    separated: false,
                    skip: false,
                }),
                Some("separate") => {
                    let live = self.fields.last().and_then(|f| live_field(&f.instr));
                    if let Some(f) = self.fields.last_mut() {
                        f.separated = true;
                        f.skip = live.is_some();
                    }
                    if let Some(name) = live
                        && !hidden_by_field
                    {
                        pieces.push(Piece::Inline(Inline::Field(name.into())));
                    }
                }
                Some("end") => {
                    if let Some(f) = self.fields.pop()
                        && !f.separated
                        && let Some(name) = live_field(&f.instr)
                    {
                        pieces.push(Piece::Inline(Inline::Field(name.into())));
                    }
                }
                _ => {}
            },
            "instrText" => {
                if let Some(f) = self.fields.last_mut() {
                    f.instr.push_str(c.text().unwrap_or(""));
                }
            }
            "footnoteReference" => self.note(c, false, context, pieces),
            "endnoteReference" => self.note(c, true, context, pieces),
            "commentReference" => {
                if let Some(id) = c.at("id") {
                    let entry = self.comments.entry(id.to_string()).or_insert(Comment {
                        block: String::new(),
                        quote: String::new(),
                        open: false,
                    });
                    if entry.block.is_empty() {
                        entry.block = block.to_string();
                    }
                }
            }
            "drawing" => self.drawing(c, context, pieces),
            "pict" => self.vml(c, context, pieces),
            "object" => {
                self.report
                    .add("objet incorporé (OLE) : seule son image est reprise".into());
                self.vml(c, context, pieces);
            }
            "AlternateContent" => {
                if let Some(x) = choose(c) {
                    for y in x.elements() {
                        self.run_child(y, marks, context, block, pieces);
                    }
                }
            }
            "contentPart" => self.report.add("encre sans image de repli".into()),
            "ruby" => {
                self.report
                    .add("guide phonétique : texte de base gardé".into());
                if let Some(base) = c.child("rubyBase") {
                    for t in base.descendants().filter(|n| n.name() == "t") {
                        self.text(t.text().unwrap_or(""), marks, block, pieces);
                    }
                }
            }
            other => self.report.add(format!("élément « {other} » d’un segment")),
        }
    }

    fn note(&mut self, node: Node, end: bool, context: &Context, pieces: &mut Vec<Piece>) {
        let Some(wanted) = node.at("id") else { return };
        let Some((text, rels)) = self
            .note_parts
            .get(&end)
            .map(|x| (x.0.clone(), x.1.clone()))
        else {
            self.report.add("note introuvable".into());
            return;
        };
        let Ok(xml) = roxmltree::Document::parse(&text) else {
            self.report.add("notes illisibles".into());
            return;
        };
        let Some(note) = xml
            .root_element()
            .elements()
            .into_iter()
            .find(|n| n.at("id") == Some(wanted))
        else {
            self.report.add("note introuvable".into());
            return;
        };
        let inner = Context {
            rels,
            under: None,
            boxed: false,
            page: context.page.clone(),
            depth: context.depth + 1,
        };
        let fields = std::mem::take(&mut self.fields);
        let mut blocks = self.container(note, &inner);
        self.fields = fields;
        // Cahier pose lui-même le numéro et l'espace.
        if let Some(c) = blocks
            .first_mut()
            .and_then(|b| Arc::make_mut(b).content_mut())
            && let Some(Inline::Text { text, .. }) = c.first_mut()
            && text.starts_with(' ')
        {
            text.remove(0);
            inline::normalize(c);
        }
        let id = cahier_core::id::new('f');
        self.notes.insert(
            id.clone(),
            json!({
                "kind": if end { "end" } else { "foot" },
                "blocks": serde_json::to_value(&blocks).unwrap_or_default(),
            }),
        );
        pieces.push(Piece::Inline(Inline::Note(id)));
    }

    fn annotations(&mut self, sections: &[Section]) -> Option<Value> {
        let text = self.package.text("word/comments.xml")?;
        let xml = roxmltree::Document::parse(&text).ok()?;
        let first = sections.first()?.blocks.first()?.id.clone();
        let list: Vec<Value> = xml
            .root_element()
            .elements()
            .into_iter()
            .filter(|c| c.name() == "comment")
            .map(|c| {
                let body: Vec<String> = c
                    .descendants()
                    .filter(|p| p.is(W, "p"))
                    .map(|p| {
                        p.descendants()
                            .filter(|t| t.is(W, "t"))
                            .filter_map(|t| t.text())
                            .collect()
                    })
                    .collect();
                let found = c.at("id").and_then(|id| self.comments.get(id));
                json!({
                    "id": cahier_core::id::new('c'),
                    "block": found.map(|f| f.block.clone()).filter(|b| !b.is_empty()).unwrap_or(first.clone()),
                    "quote": found.map(|f| f.quote.clone()).unwrap_or_default(),
                    "occurrence": 1,
                    "author": c.at("author").unwrap_or(""),
                    "date": c.at("date").unwrap_or(""),
                    "c": [body.join("\n")],
                    "replies": [],
                    "resolved": false,
                })
            })
            .collect();
        (!list.is_empty()).then(|| json!({ "comments": list }))
    }

    fn page_setup(&mut self, sect: Node) -> PageSetup {
        let mut page = PageSetup::default();
        let tw = |n: Node, k: &str| n.at(k).and_then(props::tw);
        if let Some(s) = sect.child("pgSz") {
            let w = tw(s, "w").unwrap_or(595.3).clamp(72.0, 4000.0);
            let h = tw(s, "h").unwrap_or(841.9).clamp(72.0, 4000.0);
            let a4 = (w.min(h) - 595.3).abs() < 1.5 && (w.max(h) - 841.9).abs() < 1.5;
            page.size = if a4 { "A4".into() } else { json!([w, h]) };
            if s.at("orient") == Some("landscape") || w > h {
                page.orientation = Some("landscape".into());
            }
        }
        if let Some(m) = sect.child("pgMar") {
            let get = |k: &str| tw(m, k).unwrap_or(70.85).abs().min(1000.0);
            page.margins = [get("top"), get("right"), get("bottom"), get("left")];
            page.margins[3] += tw(m, "gutter").unwrap_or(0.0);
            page.header_distance = tw(m, "header").filter(|v| (*v - 35.4).abs() > 0.01);
            page.footer_distance = tw(m, "footer").filter(|v| (*v - 35.4).abs() > 0.01);
        }
        if let Some(c) = sect.child("cols") {
            let count = c.num("num").unwrap_or(1.0).clamp(1.0, 8.0) as u8;
            if count > 1 {
                page.columns = Some(cahier_core::model::Columns {
                    count,
                    gap: tw(c, "space").unwrap_or(35.4),
                });
                if matches!(c.at("equalWidth"), Some("0" | "false")) {
                    self.report.add("colonnes inégales rendues égales".into());
                }
            }
        }
        if sect
            .child("pgNumType")
            .and_then(|p| p.at("start"))
            .is_some_and(|s| s != "1")
        {
            self.report
                .add("reprise de la numérotation des pages non appliquée".into());
        }
        if sect.child("pgBorders").is_some() {
            self.report.add("bordure de page non reprise".into());
        }
        page
    }

    fn section(
        &mut self,
        sect: Node,
        page: PageSetup,
        blocks: Blocks,
        previous: &mut [Option<HeaderFooter>; 2],
        even_odd: bool,
        context: &Context,
    ) -> Section {
        let title_page = sect.toggle("titlePg") == Some(true);
        let mut made: [Option<HeaderFooter>; 2] = [None, None];
        for (i, tag) in ["headerReference", "footerReference"].iter().enumerate() {
            let mut variants: HashMap<&str, Blocks> = HashMap::new();
            for r in sect.elements().into_iter().filter(|r| r.name() == *tag) {
                let Some((part, _)) = r.attribute((R, "id")).and_then(|id| context.rels.get(id))
                else {
                    continue;
                };
                let kind = match r.at("type") {
                    Some("first") => "first",
                    Some("even") => "even",
                    _ => "default",
                };
                let part = part.clone();
                let Some(text) = self.package.text(&part) else {
                    continue;
                };
                let Ok(xml) = roxmltree::Document::parse(&text) else {
                    self.report.add("en-tête ou pied illisible".into());
                    continue;
                };
                let inner = Context {
                    rels: Arc::new(self.package.rels(&part)),
                    under: None,
                    boxed: false,
                    page: page.clone(),
                    depth: context.depth + 1,
                };
                let found = self.container(xml.root_element(), &inner);
                variants.insert(kind, found);
            }
            if variants.is_empty() {
                made[i] = previous[i].clone();
                continue;
            }
            let empty = |b: &Blocks| {
                b.iter()
                    .all(|x| x.content().is_some_and(Vec::is_empty) && x.par.border.is_none())
            };
            let default = variants.remove("default").unwrap_or_default();
            let first = title_page.then(|| variants.remove("first").unwrap_or_default());
            let even = even_odd.then(|| variants.remove("even").unwrap_or_default());
            if empty(&default)
                && first.as_ref().is_none_or(&empty)
                && even.as_ref().is_none_or(&empty)
            {
                continue;
            }
            let mut hf = HeaderFooter {
                blocks: if empty(&default) { Vec::new() } else { default },
                extra: Default::default(),
            };
            for (name, value) in [("first", first), ("even", even)] {
                if let Some(b) = value {
                    let b = if empty(&b) { Vec::new() } else { b };
                    hf.extra.insert(
                        name.into(),
                        json!({ "blocks": serde_json::to_value(&b).unwrap_or_default() }),
                    );
                }
            }
            made[i] = Some(hf);
        }
        previous.clone_from(&made);
        let [header, footer] = made;
        let mut s = Section::new(Vec::new());
        s.page = page;
        s.header = header;
        s.footer = footer;
        s.blocks = blocks;
        s
    }
}

/// Plusieurs lignes d'une même équation : un saut les sépare quand elles restent dans le texte.
fn push_lines(
    (lines, trailing): (Vec<Seq>, bool),
    jc: Option<&str>,
    own: bool,
    pieces: &mut Vec<Piece>,
) {
    for (i, m) in lines.into_iter().enumerate() {
        if i > 0 {
            pieces.push(Piece::Inline(Inline::Break));
        }
        let (m, emoji) = split_emoji(m);
        if !m.is_empty() {
            pieces.push(Piece::Math(m, jc.map(str::to_string), own));
        }
        if !emoji.is_empty() {
            pieces.push(Piece::Inline(Inline::text(emoji)));
        }
    }
    // Le texte qui suit passe à la ligne.
    if trailing {
        pieces.push(Piece::Inline(Inline::Break));
    }
}

/// Les polices de maths n'ont pas les emojis : ceux qui finissent l'équation redeviennent du texte.
fn split_emoji(mut m: Seq) -> (Seq, String) {
    use cahier_core::MathItem;
    let emoji = |c: char| ('\u{1F000}'..='\u{1FAFF}').contains(&c) || c == '\u{FE0F}';
    let mut tail = String::new();
    if let Some(MathItem::Run { text, .. }) = m.0.last_mut() {
        let mut keep = text.trim_end_matches(emoji).len();
        // Un sélecteur de variante seul appartient au signe qui le précède.
        if !text[keep..].chars().any(|c| c >= '\u{1F000}') {
            keep = text.len();
        }
        tail = text.split_off(keep);
        if text.is_empty() {
            m.0.pop();
        }
    }
    (m, tail)
}

/// Les sauts à l'intérieur d'une équation en font plusieurs lignes.
fn lines(m: Seq) -> (Vec<Seq>, bool) {
    use cahier_core::MathItem;
    let trailing = matches!(m.0.last(), Some(MathItem::Run { text, .. }) if text.ends_with('\n'));
    let mut out = vec![Seq::default()];
    for item in m.0 {
        match item {
            MathItem::Run { text, marks } if text.contains('\n') => {
                for (i, part) in text.split('\n').enumerate() {
                    if i > 0 {
                        out.push(Seq::default());
                    }
                    if !part.is_empty()
                        && let Some(last) = out.last_mut()
                    {
                        last.0.push(MathItem::Run {
                            text: part.into(),
                            marks: marks.clone(),
                        });
                    }
                }
            }
            other => {
                if let Some(last) = out.last_mut() {
                    last.0.push(other);
                }
            }
        }
    }
    out.retain(|s| !s.is_empty());
    (out, trailing)
}

/// Champ que Cahier sait recalculer.
fn live_field(instr: &str) -> Option<&'static str> {
    match instr
        .split_whitespace()
        .next()?
        .to_ascii_uppercase()
        .as_str()
    {
        "PAGE" => Some("page"),
        "NUMPAGES" => Some("pages"),
        _ => None,
    }
}

fn hyperlink_of(instr: &str) -> Option<String> {
    let rest = instr.trim().strip_prefix("HYPERLINK")?.trim();
    let target = rest.split('"').nth(1)?;
    Some(if rest.starts_with("\\l") {
        format!("#bm:{target}")
    } else {
        target.to_string()
    })
}

/// La branche de `mc:AlternateContent` que Cahier comprend : le dessin moderne, sinon le repli.
pub fn choose<'a, 'i>(node: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    let choice = node
        .elements()
        .into_iter()
        .find(|c| c.name() == "Choice" && matches!(c.at("Requires"), Some("wps" | "wpg")));
    choice.or_else(|| node.elements().into_iter().find(|c| c.name() == "Fallback"))
}

fn parse(t: &Option<String>) -> Option<roxmltree::Document<'_>> {
    t.as_deref()
        .and_then(|t| roxmltree::Document::parse(t).ok())
}
