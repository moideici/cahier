//! Mise en page d'un arbre de maths (docs/format.md § 6) à la manière de Word.
//! Les longueurs sont en points, l'axe des y monte, l'origine est sur la ligne de base.
//! Les réglages marqués « mesuré » viennent des PDF de Word (ref/), pas de la table MATH.

use super::font::{Corner, Font};
use serde_json::Value;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug)]
pub enum Item {
    Glyph {
        g: u16,
        x: f32,
        y: f32,
        size: f32,
    },
    Emoji {
        g: u16,
        x: f32,
        y: f32,
        size: f32,
    },
    Rule {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    },
    /// Repère du curseur : position `offset` de la séquence `seq`, sur la ligne de base `y`.
    Stop {
        seq: usize,
        offset: usize,
        x: f32,
        y: f32,
        asc: f32,
        desc: f32,
    },
    /// Case vide de la séquence `seq`.
    Slot {
        seq: usize,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    },
    /// Couleur des glyphes et traits qui suivent ; `None` : celle du texte.
    Paint(Option<[u8; 3]>),
}

impl Item {
    fn moved(self, dx: f32, dy: f32) -> Item {
        match self {
            Item::Glyph { g, x, y, size } => Item::Glyph {
                g,
                x: x + dx,
                y: y + dy,
                size,
            },
            Item::Emoji { g, x, y, size } => Item::Emoji {
                g,
                x: x + dx,
                y: y + dy,
                size,
            },
            Item::Rule { x, y, w, h } => Item::Rule {
                x: x + dx,
                y: y + dy,
                w,
                h,
            },
            Item::Stop {
                seq,
                offset,
                x,
                y,
                asc,
                desc,
            } => Item::Stop {
                seq,
                offset,
                x: x + dx,
                y: y + dy,
                asc,
                desc,
            },
            Item::Slot { seq, x, y, w, h } => Item::Slot {
                seq,
                x: x + dx,
                y: y + dy,
                w,
                h,
            },
            paint @ Item::Paint(_) => paint,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Class {
    Ord,
    Op,
    Bin,
    Rel,
    Open,
    Close,
    Punct,
    Inner,
}

#[derive(Clone, Debug, Default)]
pub struct Bx {
    pub w: f32,
    pub asc: f32,
    pub desc: f32,
    /// Correction italique non encore ajoutée à la largeur.
    pub ic: f32,
    pub items: Vec<Item>,
    /// Le glyphe, quand la boîte n'en contient qu'un (scripts et accents en dépendent).
    single: Option<(u16, f32)>,
    /// Faite seulement de caractères : les scripts ne suivent pas sa hauteur.
    text: bool,
}

impl Bx {
    fn put(&mut self, b: &Bx, dx: f32, dy: f32) {
        self.items.extend(b.items.iter().map(|i| i.moved(dx, dy)));
        self.asc = self.asc.max(b.asc + dy);
        self.desc = self.desc.max(b.desc - dy);
    }
    fn rule(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.items.push(Item::Rule { x, y, w, h });
        self.asc = self.asc.max(y + h);
        self.desc = self.desc.max(-y);
    }
    /// Largeur correction italique comprise.
    fn wide(&self) -> f32 {
        self.w + self.ic
    }
}

struct Atom {
    bx: Bx,
    left: Class,
    right: Class,
    /// Marque d'alignement `&` d'un eqArr.
    align: bool,
    digit: bool,
    italic: bool,
    space: bool,
    prime: bool,
    text: bool,
    /// Positions que couvre l'atome : 1, ou tous les scalaires d'un emoji composé.
    chars: usize,
    kind: Kind,
    /// Positions du curseur au bord gauche et au bord droit : (séquence, position).
    before: Vec<(usize, usize)>,
    after: Vec<(usize, usize)>,
}

/// Cas où Word ajoute ou retire une espace fine que les seules classes ne disent pas.
#[derive(Clone, Copy, PartialEq, Default)]
enum Kind {
    #[default]
    Plain,
    Factorial,
    Delimited,
    Tight,
    Dots,
}

fn atom(bx: Bx, class: Class) -> Atom {
    Atom {
        bx,
        left: class,
        right: class,
        align: false,
        digit: false,
        italic: false,
        space: false,
        prime: false,
        text: false,
        chars: 1,
        kind: Kind::Plain,
        before: Vec::new(),
        after: Vec::new(),
    }
}

impl Atom {
    fn with_right(mut self, right: Class) -> Atom {
        self.right = right;
        self
    }
}

#[derive(Clone, Copy)]
pub struct Ctx {
    /// 0 : texte, 1 : script, 2 : script de script.
    level: u8,
    /// Style hors texte (grands opérateurs, fractions pleines).
    display: bool,
    cramped: bool,
    /// L'équation est hors texte : ses fractions gardent le plein corps à tout niveau d'imbrication.
    full_size: bool,
}

impl Ctx {
    pub fn new(display: bool) -> Ctx {
        Ctx {
            level: 0,
            display,
            cramped: false,
            full_size: display,
        }
    }
    fn script(self, cramped: bool) -> Ctx {
        Ctx {
            level: (self.level + 1).min(2),
            display: false,
            cramped: self.cramped || cramped,
            ..self
        }
    }
    /// Numérateur ou dénominateur. Mesuré : l'intérieur d'une fraction passe en style « en ligne »
    /// (petits opérateurs, petits décalages), en plein corps si l'équation est hors texte.
    fn fraction_part(self, cramped: bool) -> Ctx {
        let c = if self.full_size || self.level > 0 {
            self
        } else {
            self.script(false)
        };
        Ctx {
            display: false,
            cramped: self.cramped || cramped,
            ..c
        }
    }
    fn cramp(self) -> Ctx {
        Ctx {
            cramped: true,
            ..self
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Style<'a> {
    sty: Option<&'a str>,
    scr: Option<&'a str>,
    nor: bool,
}

pub struct Engine<'f, 'd> {
    pub font: &'f Font<'d>,
    /// Corps du texte en points.
    pub size: f32,
}

impl<'f, 'd> Engine<'f, 'd> {
    pub fn equation(&self, m: &Value, display: bool) -> Bx {
        self.seq(m, Ctx::new(display))
    }

    /// Comme `equation`, mais coupée devant les relations et les opérations quand elle dépasse
    /// `max` : Word passe à la ligne, dans une case étroite par exemple.
    pub fn wrapped(&self, m: &Value, display: bool, max: f32) -> Bx {
        let whole = self.equation(m, display);
        if whole.wide() <= max + 0.5 {
            return whole;
        }
        let ctx = Ctx::new(display);
        let mut atoms = Vec::new();
        self.atoms(m, ctx, &mut atoms);
        // Morceaux insécables : chacun commence à un point de coupure.
        let mut parts: Vec<Vec<Atom>> = Vec::new();
        for a in atoms {
            if parts.is_empty() || matches!(a.left, Class::Rel | Class::Bin) {
                parts.push(Vec::new());
            }
            if let Some(part) = parts.last_mut() {
                part.push(a);
            }
        }
        let space = self.u(ctx, self.font.upem) * 5.0 / 18.0;
        let mut rows: Vec<Vec<Atom>> = Vec::new();
        let mut used = 0.0;
        for part in parts {
            let w: f32 = part.iter().map(|a| a.bx.w).sum::<f32>() + 2.0 * space;
            match rows.last_mut() {
                Some(row) if used + w <= max => {
                    used += w;
                    row.extend(part);
                }
                _ => {
                    used = w;
                    rows.push(part);
                }
            }
        }
        let mut out = Bx::default();
        let mut y = 0.0;
        for (i, row) in rows.into_iter().enumerate() {
            let line = self.join(row, ctx);
            if i > 0 {
                y -= out.desc + y + line.asc.max(self.size * 0.75) + self.size * 0.3;
            }
            out.w = out.w.max(line.wide());
            out.put(&line, 0.0, y);
        }
        out
    }

    // ----- unités -----

    fn size_at(&self, level: u8) -> f32 {
        let c = self.font.c();
        let pct = match level {
            0 => return self.size,
            1 => c.script_percent_scale_down(),
            _ => c.script_script_percent_scale_down(),
        };
        // Mesuré : Word arrondit les corps réduits au demi-point.
        (self.size * pct as f32 / 100.0 * 2.0).round() / 2.0
    }
    /// Unités de police -> points au niveau courant.
    fn u(&self, ctx: Ctx, units: f32) -> f32 {
        units * self.size_at(ctx.level) / self.font.upem
    }
    /// Réglage mesuré sur Cambria Math (cadratin de 2048 unités), ramené au cadratin de la police :
    /// sans quoi une autre police (STIX Two Math, 1000) reçoit des longueurs doublées.
    fn cambria(&self, units: f32) -> f32 {
        units * self.font.upem / 2048.0
    }
    fn measured(&self, ctx: Ctx, units: f32) -> f32 {
        self.u(ctx, self.cambria(units))
    }
    fn axis(&self, ctx: Ctx) -> f32 {
        self.u(ctx, self.font.c().axis_height().value as f32)
    }

    // ----- glyphes -----

    fn glyph(&self, g: u16, ctx: Ctx) -> Bx {
        let size = self.size_at(ctx.level);
        let k = size / self.font.upem;
        let (_, y0, _, y1) = self.font.ink(g);
        Bx {
            w: self.font.advance(g) * k,
            asc: y1 * k,
            desc: -y0 * k,
            ic: self.font.italic_correction(g) * k,
            items: vec![Item::Glyph {
                g,
                x: 0.0,
                y: 0.0,
                size,
            }],
            single: Some((g, size)),
            text: false,
        }
    }
    fn char_glyph(&self, ch: char, ctx: Ctx) -> Bx {
        let mut g = self.font.gid(ch);
        if ctx.level > 0 {
            g = self.font.substitute(g, b"ssty", ctx.level as u16 - 1);
        }
        self.glyph(g, ctx)
    }

    // ----- suites -----

    fn atoms(&self, seq: &Value, ctx: Ctx, out: &mut Vec<Atom>) {
        let Some(list) = seq.as_array() else { return };
        let id = seq as *const Value as usize;
        if list.is_empty() {
            out.push(self.slot(id, ctx));
            return;
        }
        let mut offset = 0;
        for x in list {
            let first = out.len();
            match x {
                Value::String(s) => self.run(s, Style::default(), ctx, out),
                Value::Array(a) => {
                    let text = a.first().and_then(Value::as_str).unwrap_or("");
                    let marks = a.get(1);
                    let get = |k: &str| marks.and_then(|m| m.get(k));
                    let style = Style {
                        sty: get("sty").and_then(Value::as_str),
                        scr: get("scr").and_then(Value::as_str),
                        nor: get("nor").and_then(Value::as_bool).unwrap_or(false),
                    };
                    let from = out.len();
                    self.run(text, style, ctx, out);
                    let color = get("color")
                        .and_then(Value::as_str)
                        .and_then(cahier_core::charter::rgb);
                    if let Some(rgb) = color {
                        for a in &mut out[from..] {
                            a.bx.items.insert(0, Item::Paint(Some(rgb)));
                            a.bx.items.push(Item::Paint(None));
                        }
                    }
                    // Surlignage : un aplat derrière chaque caractère.
                    if let Some(rgb) = get("hl")
                        .and_then(Value::as_str)
                        .and_then(cahier_core::charter::rgb)
                    {
                        let size = self.size_at(ctx.level);
                        for a in &mut out[from..] {
                            let back = Item::Rule {
                                x: 0.0,
                                y: -0.25 * size,
                                w: a.bx.w,
                                h: 1.1 * size,
                            };
                            a.bx.items
                                .splice(0..0, [Item::Paint(Some(rgb)), back, Item::Paint(None)]);
                        }
                    }
                }
                Value::Object(_) => self.node(x, ctx, out),
                _ => {}
            }
            // Un atome couvre un caractère ou un emoji entier ; un nœud compte pour une position,
            // quoi qu'il donne.
            let node = x.is_object();
            let count = out.len() - first;
            if node {
                if count > 0 {
                    let last = out.len() - 1;
                    out[first].before.push((id, offset));
                    out[last].after.push((id, offset + 1));
                }
                offset += 1;
            } else {
                for a in &mut out[first..] {
                    a.before.push((id, offset));
                    offset += a.chars;
                    a.after.push((id, offset));
                }
            }
        }
    }

    /// Case vide : Word lui réserve la place d'un carré en pointillé.
    fn slot(&self, seq: usize, ctx: Ctx) -> Atom {
        let size = self.size_at(ctx.level);
        let (w, h) = (size * 0.55, size * 0.65);
        let mut bx = Bx {
            w,
            asc: h,
            ..Bx::default()
        };
        bx.items.push(Item::Slot {
            seq,
            x: 0.0,
            y: 0.0,
            w,
            h,
        });
        bx.items.push(Item::Stop {
            seq,
            offset: 0,
            x: w / 2.0,
            y: 0.0,
            asc: h,
            desc: 0.0,
        });
        atom(bx, Class::Ord)
    }

    /// Un emoji en couleurs, d'un seul tenant.
    fn emoji(&self, cluster: &str, ctx: Ctx) -> Option<Atom> {
        // ♾ reste le signe infini des maths.
        if !cahier_core::emoji::is_color(cluster) || cluster.starts_with('♾') {
            return None;
        }
        let shaped = crate::emoji::shape(cluster)?;
        let size = self.size_at(ctx.level);
        let bx = Bx {
            w: shaped.advance * size,
            asc: size * 0.9,
            desc: size * 0.22,
            items: shaped
                .glyphs
                .iter()
                .map(|&(g, x, y)| Item::Emoji {
                    g,
                    x: x * size,
                    y: -y * size,
                    size,
                })
                .collect(),
            ..Bx::default()
        };
        let mut a = atom(bx, Class::Ord);
        a.text = true;
        a.chars = cluster.chars().count();
        Some(a)
    }

    fn run(&self, text: &str, style: Style, ctx: Ctx, out: &mut Vec<Atom>) {
        for cluster in text.graphemes(true) {
            match self.emoji(cluster, ctx) {
                Some(a) => out.push(a),
                None => self.chars(cluster, style, ctx, out),
            }
        }
    }

    fn chars(&self, text: &str, style: Style, ctx: Ctx, out: &mut Vec<Atom>) {
        let from = out.len();
        // Positions sans dessin qui précèdent le premier atome.
        let mut skipped = 0;
        for mut ch in text.chars() {
            // Sélecteurs de variante et liaisons : sans dessin propre.
            if ('\u{FE00}'..='\u{FE0F}').contains(&ch) || ch == '\u{200D}' {
                match out[from..].last_mut() {
                    Some(a) => a.chars += 1,
                    None => skipped += 1,
                }
                continue;
            }
            // L'emoji infini, absent des polices de maths, se dessine comme le signe.
            if ch == '♾' && self.font.gid(ch) == 0 {
                ch = '∞';
            }
            if ch == '&' && !style.nor {
                let mut a = atom(Bx::default(), Class::Ord);
                a.align = true;
                out.push(a);
                continue;
            }
            let (ch, class) = if style.nor {
                (ch, Class::Ord)
            } else {
                classify(ch)
            };
            let mapped = if style.nor { ch } else { math_alnum(ch, style) };
            let mut a = atom(self.char_glyph(mapped, ctx), class);
            a.digit = ch.is_ascii_digit();
            a.italic = mapped != ch && ch.is_alphabetic();
            a.space = ch == ' ' && !style.nor;
            // Mesuré : un exposant tapé comme caractère se colle à la lettre, comme un prime.
            a.prime = matches!(ch, '′' | '″' | '‴' | '¹' | '²' | '³');
            a.text = true;
            a.chars += std::mem::take(&mut skipped);
            if ch == '⋯' {
                a.kind = Kind::Dots;
            }
            if ch == '!' {
                a.kind = Kind::Factorial;
            }
            out.push(a);
        }
    }

    pub fn seq(&self, seq: &Value, ctx: Ctx) -> Bx {
        let mut atoms = Vec::new();
        self.atoms(seq, ctx, &mut atoms);
        self.join(atoms, ctx)
    }

    /// Place des atomes côte à côte avec les espacements entre classes.
    fn join(&self, mut atoms: Vec<Atom>, ctx: Ctx) -> Bx {
        use Class::*;
        // Virgule ou point entre deux chiffres : partie d'un nombre.
        for i in 1..atoms.len().saturating_sub(1) {
            if atoms[i].left == Punct && atoms[i - 1].digit && atoms[i + 1].digit {
                atoms[i].left = Ord;
                atoms[i].right = Ord;
            }
        }
        // Un opérateur sans membre à gauche (ou à droite) est un signe, pas une opération.
        for i in 0..atoms.len() {
            if atoms[i].left == Bin {
                let prev = atoms[..i].iter().rev().find(|a| !a.align).map(|a| a.right);
                let next = atoms.get(i + 1).map(|a| a.left);
                if matches!(prev, None | Some(Bin | Op | Rel | Open | Punct))
                    || matches!(next, None | Some(Rel | Close | Punct))
                {
                    atoms[i].left = Ord;
                    atoms[i].right = Ord;
                }
            }
        }
        // Mesuré : Word absorbe l'espace tapée après une ponctuation ou avant une opération ou une relation.
        let mut i = 0;
        while i < atoms.len() {
            if atoms[i].space
                && ((i > 0 && atoms[i - 1].right == Punct)
                    || matches!(atoms.get(i + 1).map(|a| a.left), Some(Bin | Rel)))
            {
                let gone = atoms.remove(i);
                if i > 0 {
                    atoms[i - 1].after.extend(gone.after);
                } else if let Some(next) = atoms.first_mut() {
                    next.before.extend(gone.before);
                }
            } else {
                i += 1;
            }
        }
        let n = atoms.len();
        let single = if n == 1 { atoms[0].bx.single } else { None };
        let mut out = Bx::default();
        let mut x = 0.0;
        let mut prev: Option<Class> = None;
        let mut pending_ic = 0.0;
        let text = atoms.iter().all(|a| a.text);
        let mut prev_kind = Kind::Plain;
        for a in &atoms {
            if a.align {
                continue;
            }
            // Pas de correction italique entre deux lettres italiques, ni avant un prime.
            if !(a.italic || a.prime) {
                x += pending_ic;
            }
            if let Some(p) = prev {
                let mut s = spacing(p, a.left, ctx.level > 0);
                match prev_kind {
                    Kind::Factorial if matches!(a.left, Open | Ord) => s = 3.0,
                    Kind::Tight => s = 0.0,
                    Kind::Dots if a.left == Bin => s = 3.0,
                    _ => {}
                }
                x += self.u(ctx, self.font.upem) * s / 18.0;
            }
            prev_kind = a.kind;
            out.put(&a.bx, x, 0.0);
            let size = self.size_at(ctx.level);
            let stop = |(seq, offset): (usize, usize), x: f32| Item::Stop {
                seq,
                offset,
                x,
                y: 0.0,
                asc: a.bx.asc.max(size * 0.72),
                desc: a.bx.desc.max(size * 0.22),
            };
            out.items.extend(a.before.iter().map(|&s| stop(s, x)));
            x += a.bx.w;
            out.items.extend(a.after.iter().map(|&s| stop(s, x)));
            pending_ic = a.bx.ic;
            prev = Some(a.right);
        }
        out.w = x;
        out.ic = pending_ic;
        out.single = single;
        out.text = text;
        out
    }

    // ----- nœuds -----

    fn node(&self, n: &Value, ctx: Ctx, out: &mut Vec<Atom>) {
        use Class::*;
        let o = n.get("o").and_then(Value::as_str).unwrap_or("");
        let null = Value::Null;
        let arg = |k: &str| n.get(k).unwrap_or(&null);
        let flag = |k: &str| n.get(k).and_then(Value::as_bool).unwrap_or(false);
        let text =
            |k: &str, d: &'static str| n.get(k).and_then(Value::as_str).unwrap_or(d).to_string();
        match o {
            "f" => {
                let (bx, class) = self.fraction(arg("num"), arg("den"), &text("type", "bar"), ctx);
                out.push(atom(bx, class));
            }
            "rad" => {
                let deg = (!flag("degHide")).then(|| arg("deg"));
                // Mesuré : sous la racine, une fraction en dernier donne à la racine l'espace d'une fraction à droite.
                let last = arg("e").as_array().and_then(|l| l.last());
                let fraction = last
                    .is_some_and(|x| x["o"] == "f" && x["type"] != "lin" && x["type"] != "noBar");
                out.push(
                    atom(self.radical(deg, arg("e"), ctx), Ord).with_right(if fraction {
                        Inner
                    } else {
                        Ord
                    }),
                );
            }
            "sSup" => out.push(self.scripts(arg("e"), None, Some(arg("sup")), ctx)),
            "sSub" => out.push(self.scripts(arg("e"), Some(arg("sub")), None, ctx)),
            "sSubSup" => out.push(self.scripts(arg("e"), Some(arg("sub")), Some(arg("sup")), ctx)),
            "sPre" => out.push(atom(
                self.prescripts(arg("e"), arg("sub"), arg("sup"), ctx),
                Ord,
            )),
            "nary" => {
                let chr = text("chr", "∫").chars().next().unwrap_or('∫');
                let integral = ('∫'..='∳').contains(&chr);
                let lim_loc = text("limLoc", if integral { "subSup" } else { "undOvr" });
                let sub = (!flag("subHide")).then(|| arg("sub"));
                let sup = (!flag("supHide")).then(|| arg("sup"));
                // Mesuré : en ligne ou à l'intérieur d'une fraction, Word remet les bornes sur le côté.
                let under_over = lim_loc == "undOvr" && ctx.display;
                let (op, sup_shift) = self.nary_operator(chr, sub, sup, under_over, ctx);
                // Opérateur puis opérande, séparés par une espace fine.
                let mut head = atom(op, Op);
                let mut operand = Vec::new();
                self.atoms(arg("e"), ctx, &mut operand);
                // Mesuré sur les intégrales : pas d'espace devant une parenthèse, ni, avec des bornes
                // sur le côté, devant un intégrande qui reste sous la borne du haut.
                let asc = operand.iter().map(|a| a.bx.asc).fold(0.0, f32::max);
                let limits_aside = !under_over && (sub.is_some() || sup.is_some());
                if integral
                    && (operand.first().is_some_and(|a| a.kind == Kind::Delimited)
                        || (limits_aside && asc <= sup_shift))
                {
                    head.kind = Kind::Tight;
                }
                let mut inner = vec![head];
                let right = operand.last().map_or(Op, |a| a.right);
                inner.append(&mut operand);
                let mut a = atom(self.join(inner, ctx), Op);
                a.right = if right == Op { Op } else { Ord };
                out.push(a);
            }
            "d" => {
                let parts: Vec<Bx> = arg("e")
                    .as_array()
                    .map(|l| l.iter().map(|e| self.seq(e, ctx)).collect())
                    .unwrap_or_default();
                let grow = n.get("grow").and_then(Value::as_bool).unwrap_or(true);
                let bx = self.delimiters(
                    &text("begChr", "("),
                    &text("sepChr", "│"),
                    &text("endChr", ")"),
                    grow,
                    parts,
                    ctx,
                );
                // Mesuré : des parenthèses à leur taille de base s'espacent comme du texte ;
                // agrandies, comme un objet (classe « Inner » de TeX).
                let grown = !bx.text;
                let mut a = atom(bx, if grown { Inner } else { Open });
                a.right = if grown { Inner } else { Close };
                a.kind = Kind::Delimited;
                a.text = !grown;
                out.push(a);
            }
            "m" => {
                let rows: Vec<Vec<Bx>> = arg("mr")
                    .as_array()
                    .map(|r| {
                        r.iter()
                            .map(|row| {
                                row.as_array()
                                    .map(|c| c.iter().map(|e| self.seq(e, ctx)).collect())
                                    .unwrap_or_default()
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                out.push(atom(
                    self.grid(rows, |_| Align::Center, self.u(ctx, self.font.upem), ctx),
                    Ord,
                ));
            }
            "eqArr" => out.push(atom(self.equation_array(arg("e"), ctx), Ord)),
            "func" => {
                let mut name = Vec::new();
                self.atoms(arg("fName"), ctx, &mut name);
                let mut a = atom(self.join(name, ctx), Op);
                let mut e = Vec::new();
                self.atoms(arg("e"), ctx, &mut e);
                a.right = Op;
                out.push(a);
                out.append(&mut e);
            }
            "limLow" | "limUpp" => {
                let mut inner = Vec::new();
                self.atoms(arg("e"), ctx, &mut inner);
                let class = match inner.as_slice() {
                    [a] if a.left == Rel => Rel,
                    _ => Op,
                };
                let base = self.join(inner, ctx);
                let lim = self.seq(arg("lim"), ctx.script(o == "limLow"));
                let (under, over) = if o == "limLow" {
                    (Some(lim), None)
                } else {
                    (None, Some(lim))
                };
                let ic = base.ic;
                out.push(atom(self.limits(base, under, over, ic, ctx), class));
            }
            "acc" => {
                let chr = text("chr", "\u{302}").chars().next().unwrap_or('\u{302}');
                let base = self.seq(arg("e"), ctx.cramp());
                out.push(atom(self.accent(base, chr, ctx), Ord));
            }
            "bar" => {
                let top = text("pos", "bot") == "top";
                let base = self.seq(arg("e"), if top { ctx.cramp() } else { ctx });
                out.push(atom(self.bar(base, top, ctx), Ord));
            }
            "groupChr" => {
                let chr = text("chr", "⏟").chars().next().unwrap_or('⏟');
                let base = self.seq(arg("e"), ctx);
                out.push(atom(
                    self.group_char(base, chr, text("pos", "bot") == "top", ctx),
                    Ord,
                ));
            }
            "borderBox" => {
                let base = self.seq(arg("e"), ctx);
                out.push(atom(self.border_box(base, n, ctx), Ord));
            }
            "box" => out.push(atom(
                self.seq(arg("e"), ctx),
                if flag("opEmu") { Op } else { Ord },
            )),
            "phant" => {
                let mut b = self.seq(arg("e"), ctx);
                if !n.get("show").and_then(Value::as_bool).unwrap_or(true) {
                    b.items.clear();
                }
                if flag("zeroWid") {
                    b.w = 0.0;
                    b.ic = 0.0;
                }
                if flag("zeroAsc") {
                    b.asc = 0.0;
                }
                if flag("zeroDesc") {
                    b.desc = 0.0;
                }
                b.single = None;
                out.push(atom(b, Ord));
            }
            // Objet inconnu : on montre au moins son argument.
            _ => self.atoms(arg("e"), ctx, out),
        }
    }

    // ----- fractions -----

    fn fraction(&self, num: &Value, den: &Value, kind: &str, ctx: Ctx) -> (Bx, Class) {
        let c = self.font.c();
        let v = |x: ttf_parser::math::MathValue| x.value as f32;
        let part_num = ctx.fraction_part(false);
        let part_den = ctx.fraction_part(true);
        if kind == "lin" {
            let parts = vec![
                atom(self.seq(num, ctx), Class::Ord),
                atom(
                    self.centered_on_axis(self.char_glyph('⁄', ctx), ctx),
                    Class::Ord,
                ),
                atom(self.seq(den, ctx.cramp()), Class::Ord),
            ];
            return (self.join(parts, ctx), Class::Ord);
        }
        let n = self.seq(num, part_num);
        let d = self.seq(den, part_den);
        let axis = self.axis(ctx);
        let mut out = Bx::default();
        if kind == "skw" {
            let hgap = self.u(ctx, v(c.skewed_fraction_horizontal_gap()));
            let vgap = self.u(ctx, v(c.skewed_fraction_vertical_gap()));
            out.put(&n, 0.0, axis + vgap / 2.0 + n.desc);
            let slash = self.stretched_vertical('⁄', (n.asc + n.desc + d.asc + d.desc) * 0.86, ctx);
            out.put(
                &slash,
                n.wide() + hgap / 2.0 - slash.w / 2.0,
                self.measured(ctx, -221.0),
            );
            out.put(&d, n.wide() + hgap, axis - vgap / 2.0 - d.asc);
            out.w = n.wide() + hgap + d.wide();
            return (out, Class::Inner);
        }
        let display = ctx.display;
        let pick = |a: ttf_parser::math::MathValue, b: ttf_parser::math::MathValue| {
            self.u(ctx, v(if display { a } else { b }))
        };
        let w = n.wide().max(d.wide());
        let (mut up, mut down);
        if kind == "noBar" {
            up = pick(c.stack_top_display_style_shift_up(), c.stack_top_shift_up());
            down = pick(
                c.stack_bottom_display_style_shift_down(),
                c.stack_bottom_shift_down(),
            );
            let gap = pick(c.stack_display_style_gap_min(), c.stack_gap_min());
            let have = (up - n.desc) - (d.asc - down);
            if have < gap {
                up += (gap - have) / 2.0;
                down += (gap - have) / 2.0;
            }
        } else {
            let t = self.u(ctx, v(c.fraction_rule_thickness()));
            up = pick(
                c.fraction_numerator_display_style_shift_up(),
                c.fraction_numerator_shift_up(),
            );
            down = pick(
                c.fraction_denominator_display_style_shift_down(),
                c.fraction_denominator_shift_down(),
            );
            let gap_n = pick(
                c.fraction_num_display_style_gap_min(),
                c.fraction_numerator_gap_min(),
            );
            let gap_d = pick(
                c.fraction_denom_display_style_gap_min(),
                c.fraction_denominator_gap_min(),
            );
            up = up.max(axis + t / 2.0 + gap_n + n.desc);
            down = down.max(d.asc + gap_d + t / 2.0 - axis);
            out.rule(0.0, axis - t / 2.0, w, t);
        }
        out.put(&n, (w - n.wide()) / 2.0, up);
        out.put(&d, (w - d.wide()) / 2.0, -down);
        out.w = w;
        (
            out,
            if kind == "noBar" {
                Class::Ord
            } else {
                Class::Inner
            },
        )
    }

    fn centered_on_axis(&self, b: Bx, ctx: Ctx) -> Bx {
        let dy = self.axis(ctx) - (b.asc - b.desc) / 2.0;
        let mut out = Bx::default();
        out.put(&b, 0.0, dy);
        out.w = b.w;
        out
    }

    // ----- racines -----

    fn radical(&self, deg: Option<&Value>, e: &Value, ctx: Ctx) -> Bx {
        let c = self.font.c();
        let e = self.seq(e, ctx.cramp());
        let gap = self.u(
            ctx,
            // Mesuré : Word ne prend l'écart « hors texte » qu'en dehors d'une fraction.
            if ctx.display {
                c.radical_display_style_vertical_gap().value
            } else {
                c.radical_vertical_gap().value
            } as f32,
        );
        let t = self.u(ctx, c.radical_rule_thickness().value as f32);
        let need = e.asc + e.desc + gap + t;
        let mut sign = self.stretched_vertical('√', need, ctx);
        // Mesuré sur y et x₁ : sous une descente profonde, Word quitte le signe de base un peu plus tôt.
        let base_sign = self.font.gid('√');
        if e.desc > self.measured(ctx, 200.0) && sign.single.is_some_and(|(g, _)| g == base_sign) {
            sign = self.stretched_vertical('√', need + 2.0 * t, ctx);
        }
        let height = sign.asc + sign.desc;
        // Mesuré : le contenu est centré sous le trait, avec au moins l'écart de la table MATH.
        let mut top = (e.asc + gap + t).max((height + e.asc - e.desc) / 2.0 + t);
        // Mesuré : un signe d'une seule pièce ne descend pas plus que nécessaire sous un contenu bas.
        if sign.single.is_some() {
            top = top.max((sign.asc - self.measured(ctx, 150.0)).min(height - e.desc));
        }
        let dy = top - sign.asc;
        let mut out = Bx::default();
        let mut x = 0.0;
        if let Some(d) = deg {
            let level2 = Ctx {
                level: 2,
                display: false,
                ..ctx
            };
            let d = self.seq(d, level2);
            let before = self.u(ctx, c.radical_kern_before_degree().value as f32);
            let after = self.u(ctx, c.radical_kern_after_degree().value as f32);
            let raise =
                -sign.desc + dy + height * c.radical_degree_bottom_raise_percent() as f32 / 100.0;
            out.put(&d, before, raise + d.desc);
            x = (before + d.wide() + after).max(0.0);
        }
        out.put(&sign, x, dy);
        x += sign.w;
        out.put(&e, x, 0.0);
        out.rule(x, top - t, e.wide(), t);
        out.asc += self.u(ctx, c.radical_extra_ascender().value as f32);
        out.w = x + e.wide();
        out
    }

    // ----- exposants et indices -----

    fn scripts(&self, e: &Value, sub: Option<&Value>, sup: Option<&Value>, ctx: Ctx) -> Atom {
        let mut inner = Vec::new();
        self.atoms(e, ctx, &mut inner);
        let left = inner.first().map_or(Class::Ord, |a| a.left);
        let mut right = inner.last().map_or(Class::Ord, |a| a.right);
        if right == Class::Bin {
            right = Class::Ord;
        }
        let base = self.join(inner, ctx);
        let sub = sub.map(|s| self.seq(s, ctx.script(true)));
        let sup = sup.map(|s| self.seq(s, ctx.script(false)));
        let c = self.font.c();
        let v = |x: ttf_parser::math::MathValue| self.u(ctx, x.value as f32);
        let glyph_base = base.single.is_some() || base.text;

        let mut up = 0.0;
        let mut down = 0.0;
        if let Some(s) = &sup {
            up = v(if ctx.cramped {
                c.superscript_shift_up_cramped()
            } else {
                c.superscript_shift_up()
            });
            up = up.max(s.desc + v(c.superscript_bottom_min()));
            if !glyph_base {
                up = up.max(base.asc - v(c.superscript_baseline_drop_max()));
            }
        }
        if let Some(s) = &sub {
            down = v(c.subscript_shift_down());
            if !glyph_base {
                down = down.max(base.desc + v(c.subscript_baseline_drop_min()));
            }
            if sup.is_none() {
                down = down.max(s.asc - v(c.subscript_top_max()));
            }
        }
        if let (Some(b), Some(p)) = (&sub, &sup) {
            let gap = (up - p.desc) - (b.asc - down);
            let min = v(c.sub_superscript_gap_min());
            if gap < min {
                // Mesuré sur a_i² : Word partage le manque entre l'exposant et l'indice.
                up += (min - gap) / 2.0;
                down += (min - gap) / 2.0;
            }
        }

        let mut out = Bx::default();
        out.put(&base, 0.0, 0.0);
        let after = v(c.space_after_script());
        let mut end = base.w;
        if let Some(s) = &sup {
            let k = self.script_kern(&base, s, up, true);
            let x = base.wide() + k;
            out.put(s, x, up);
            end = end.max(x + s.wide());
        }
        if let Some(s) = &sub {
            let k = self.script_kern(&base, s, down, false);
            let x = base.w + k;
            out.put(s, x, -down);
            end = end.max(x + s.wide());
        }
        out.w = end + after;
        Atom {
            chars: 1,
            bx: out,
            ..atom(Bx::default(), left)
        }
        .with_right(right)
    }

    /// Crénage « en escalier » entre la base et un script, à partir de la table MathKernInfo.
    fn script_kern(&self, base: &Bx, script: &Bx, shift: f32, sup: bool) -> f32 {
        let (Some((bg, bs)), Some((sg, ss))) = (base.single, script.single) else {
            return 0.0;
        };
        let f = self.font;
        let units = |pt: f32, size: f32| pt * f.upem / size;
        let pts = |u: f32, size: f32| u * size / f.upem;
        let heights = if sup {
            [shift - script.desc, base.asc]
        } else {
            [script.asc - shift, -base.desc]
        };
        let (bc, sc, sign) = if sup {
            (Corner::TopRight, Corner::BottomLeft, -1.0)
        } else {
            (Corner::BottomRight, Corner::TopLeft, 1.0)
        };
        heights
            .iter()
            .map(|&h| {
                pts(f.kern(bg, bc, units(h, bs)), bs)
                    + pts(f.kern(sg, sc, units(h + sign * shift, ss)), ss)
            })
            .fold(f32::MIN, f32::max)
    }

    fn prescripts(&self, e: &Value, sub: &Value, sup: &Value, ctx: Ctx) -> Bx {
        let c = self.font.c();
        let base = self.seq(e, ctx);
        let sub = self.seq(sub, ctx.script(true));
        let sup = self.seq(sup, ctx.script(false));
        let v = |x: ttf_parser::math::MathValue| self.u(ctx, x.value as f32);
        let mut up = v(c.superscript_shift_up());
        let mut down = v(c.subscript_shift_down());
        if base.single.is_none() && !base.text {
            up = up.max(base.asc - v(c.superscript_baseline_drop_max()));
            down = down.max(base.desc + v(c.subscript_baseline_drop_min()));
        }
        let short =
            (v(c.sub_superscript_gap_min()) - ((up - sup.desc) - (sub.asc - down))).max(0.0);
        up += short / 2.0;
        down += short / 2.0;
        let w = sub.wide().max(sup.wide());
        let mut out = Bx::default();
        out.put(&sup, w - sup.wide(), up);
        out.put(&sub, w - sub.wide(), -down);
        out.put(&base, w, 0.0);
        out.w = w + base.wide();
        out
    }

    // ----- grands opérateurs et limites -----

    /// Le signe et ses bornes ; rend aussi la hauteur de la borne du haut placée sur le côté.
    fn nary_operator(
        &self,
        chr: char,
        sub: Option<&Value>,
        sup: Option<&Value>,
        under_over: bool,
        ctx: Ctx,
    ) -> (Bx, f32) {
        let c = self.font.c();
        let base_glyph = self.font.gid(chr);
        // Mesuré : hors texte Word prend la troisième variante (∫ compris, plus haute que le minimum OpenType).
        let g = if ctx.display {
            self.display_operator(base_glyph, ctx)
        } else {
            base_glyph
        };
        let mut op = self.glyph(g, ctx);
        let ic = op.ic;
        op.ic = 0.0;
        // Centré sur l'axe.
        let dy = self.axis(ctx) - (op.asc - op.desc) / 2.0;
        let mut centered = Bx::default();
        centered.put(&op, 0.0, if ctx.display { 0.0 } else { dy });
        centered.w = op.w;
        let sub = sub.map(|s| self.seq(s, ctx.script(true)));
        let sup = sup.map(|s| self.seq(s, ctx.script(false)));
        if under_over {
            return (self.limits(centered, sub, sup, ic, ctx), 0.0);
        }
        if sub.is_none() && sup.is_none() {
            centered.w = op.w;
            return (centered, 0.0);
        }
        let v = |x: ttf_parser::math::MathValue| self.u(ctx, x.value as f32);
        let mut out = Bx::default();
        out.put(&centered, 0.0, 0.0);
        let mut end = op.w;
        // Les règles de chute ne valent que pour le grand signe hors texte.
        let integral = ('∫'..='∳').contains(&chr);
        let drop = ctx.display || integral;
        let mut up = sup.as_ref().map_or(0.0, |s| {
            let u = v(c.superscript_shift_up()).max(s.desc + v(c.superscript_bottom_min()));
            if drop {
                u.max(centered.asc - v(c.superscript_baseline_drop_max()))
            } else {
                u
            }
        });
        let mut down = sub.as_ref().map_or(0.0, |_| {
            let d = v(c.subscript_shift_down());
            if drop {
                d.max(centered.desc + v(c.subscript_baseline_drop_min()))
            } else {
                d
            }
        });
        if let (Some(b), Some(p)) = (&sub, &sup) {
            let gap = (up - p.desc) - (b.asc - down);
            let short = (v(c.sub_superscript_gap_min()) - gap).max(0.0);
            up += short / 2.0;
            down += short / 2.0;
        }
        // Intégrales : la largeur d'avance porte l'exposant, l'indice recule de la correction italique.
        if let Some(s) = &sup {
            out.put(s, op.w, up);
            end = end.max(op.w + s.wide());
        }
        if let Some(s) = &sub {
            out.put(s, op.w - ic, -down);
            end = end.max(op.w - ic + s.wide());
        }
        out.w = end;
        (out, up)
    }

    fn limits(&self, base: Bx, under: Option<Bx>, over: Option<Bx>, ic: f32, ctx: Ctx) -> Bx {
        let c = self.font.c();
        let v = |x: ttf_parser::math::MathValue| self.u(ctx, x.value as f32);
        let w = [Some(&base), under.as_ref(), over.as_ref()]
            .iter()
            .flatten()
            .map(|b| b.wide())
            .fold(0.0, f32::max);
        let ox = over.as_ref().map(|o| (w - o.wide()) / 2.0 + ic / 2.0);
        let ux = under.as_ref().map(|u| (w - u.wide()) / 2.0 - ic / 2.0);
        let left = ux.unwrap_or(0.0).min(ox.unwrap_or(0.0)).min(0.0);
        let right = w
            .max(ox.zip(over.as_ref()).map_or(0.0, |(x, o)| x + o.wide()))
            .max(ux.zip(under.as_ref()).map_or(0.0, |(x, u)| x + u.wide()));
        let mut out = Bx::default();
        out.put(&base, (w - base.wide()) / 2.0 - left, 0.0);
        if let Some(o) = &over {
            // Mesuré : la descente de la borne (f, y) s'ajoute à la montée minimale.
            let rise = base.asc
                + v(c.upper_limit_baseline_rise_min()).max(v(c.upper_limit_gap_min()))
                + o.desc;
            out.put(o, ox.unwrap_or(0.0) - left, rise);
        }
        if let Some(u) = &under {
            let drop = base.desc
                + v(c.lower_limit_baseline_drop_min()).max(v(c.lower_limit_gap_min()) + u.asc);
            out.put(u, ux.unwrap_or(0.0) - left, -drop);
        }
        out.w = right - left;
        out
    }

    // ----- glyphes extensibles -----

    fn display_operator(&self, g: u16, ctx: Ctx) -> u16 {
        let third = self
            .font
            .variants()
            .vertical_constructions
            .get(ttf_parser::GlyphId(g))
            .and_then(|c| c.variants.get(2));
        third.map_or_else(
            || {
                self.vertical_variant(
                    g,
                    self.u(ctx, self.font.c().display_operator_min_height() as f32),
                    ctx,
                )
            },
            |v| v.variant_glyph.0,
        )
    }

    fn vertical_variant(&self, g: u16, min: f32, ctx: Ctx) -> u16 {
        let k = self.size_at(ctx.level) / self.font.upem;
        let Some(con) = self
            .font
            .variants()
            .vertical_constructions
            .get(ttf_parser::GlyphId(g))
        else {
            return g;
        };
        let mut last = g;
        for var in con.variants {
            last = var.variant_glyph.0;
            if var.advance_measurement as f32 * k >= min {
                break;
            }
        }
        last
    }

    /// Variante ou assemblage d'au moins `need` de haut ; la boîte garde la position propre du glyphe.
    fn stretched_vertical(&self, ch: char, need: f32, ctx: Ctx) -> Bx {
        let g = self.font.gid(ch);
        let k = self.size_at(ctx.level) / self.font.upem;
        let Some(con) = self
            .font
            .variants()
            .vertical_constructions
            .get(ttf_parser::GlyphId(g))
        else {
            return self.glyph(g, ctx);
        };
        for var in con.variants {
            if var.advance_measurement as f32 * k >= need {
                return self.glyph(var.variant_glyph.0, ctx);
            }
        }
        match con.assembly {
            Some(a) => self.assemble(a, need, true, ctx),
            None => self.glyph(self.vertical_variant(g, need, ctx), ctx),
        }
    }

    /// Assemblage OpenType : autant d'extensions que nécessaire, recouvrement réparti.
    fn assemble(
        &self,
        a: ttf_parser::math::GlyphAssembly,
        need: f32,
        vertical: bool,
        ctx: Ctx,
    ) -> Bx {
        let k = self.size_at(ctx.level) / self.font.upem;
        let min_overlap = self.font.variants().min_connector_overlap as f32 * k;
        let parts: Vec<_> = a.parts.into_iter().collect();
        let mut list = Vec::new();
        for repeats in 0..200 {
            list.clear();
            for p in &parts {
                let n = if p.part_flags.extender() { repeats } else { 1 };
                for _ in 0..n {
                    list.push(*p);
                }
            }
            let full: f32 = list.iter().map(|p| p.full_advance as f32 * k).sum();
            if !list.is_empty() && full - min_overlap * (list.len() - 1) as f32 >= need {
                break;
            }
        }
        let joints = list.len().saturating_sub(1);
        let full: f32 = list.iter().map(|p| p.full_advance as f32 * k).sum();
        let max_overlap = list
            .windows(2)
            .map(|w| (w[0].end_connector_length.min(w[1].start_connector_length)) as f32 * k)
            .fold(f32::MAX, f32::min);
        let overlap = if joints == 0 {
            0.0
        } else {
            ((full - need) / joints as f32).clamp(min_overlap, max_overlap.max(min_overlap))
        };
        let mut out = Bx {
            asc: f32::MIN,
            desc: f32::MIN,
            ..Bx::default()
        };
        let mut pos = 0.0;
        let size = self.size_at(ctx.level);
        for p in &list {
            let g = p.glyph_id.0;
            let (_, y0, _, y1) = self.font.ink(g);
            if vertical {
                out.items.push(Item::Glyph {
                    g,
                    x: 0.0,
                    y: pos,
                    size,
                });
                out.asc = out.asc.max(pos + y1 * k);
                out.desc = out.desc.max(-(pos + y0 * k));
                out.w = out.w.max(self.font.advance(g) * k);
            } else {
                out.items.push(Item::Glyph {
                    g,
                    x: pos,
                    y: 0.0,
                    size,
                });
                out.asc = out.asc.max(y1 * k);
                out.desc = out.desc.max(-y0 * k);
                out.w = pos + p.full_advance as f32 * k;
            }
            pos += p.full_advance as f32 * k - overlap;
        }
        out
    }

    fn delimiters(
        &self,
        beg: &str,
        sep: &str,
        end: &str,
        grow: bool,
        parts: Vec<Bx>,
        ctx: Ctx,
    ) -> Bx {
        let axis = self.axis(ctx);
        let delta = parts
            .iter()
            .map(|p| (p.asc - axis).max(p.desc + axis))
            .fold(0.0, f32::max);
        // Mesuré : Word accepte une parenthèse un peu plus courte que son contenu.
        let need = if grow { 2.0 * delta * 0.855 } else { 0.0 };
        let make = |s: &str| -> Option<Bx> {
            let ch = s.chars().next()?;
            let b = self.stretched_vertical(ch, need, ctx);
            let dy = axis - (b.asc - b.desc) / 2.0;
            let mut out = Bx::default();
            out.put(&b, 0.0, dy);
            out.w = b.w;
            Some(out)
        };
        // Restent « du texte » si aucun signe n'a dû grandir.
        let text = [beg, sep, end]
            .iter()
            .filter_map(|s| s.chars().next())
            .all(|ch| {
                let g = self.font.gid(ch);
                matches!(self.stretched_vertical(ch, need, ctx).single, Some((got, _)) if got == g)
            });
        let mut out = Bx::default();
        let mut x = 0.0;
        let place = |b: Option<Bx>, out: &mut Bx, x: &mut f32| {
            if let Some(b) = b {
                out.put(&b, *x, 0.0);
                *x += b.wide();
            }
        };
        place(make(beg), &mut out, &mut x);
        for (i, p) in parts.into_iter().enumerate() {
            if i > 0 {
                place(make(sep), &mut out, &mut x);
            }
            place(Some(p), &mut out, &mut x);
        }
        place(make(end), &mut out, &mut x);
        out.w = x;
        out.text = text;
        out
    }

    // ----- matrices et tableaux d'équations -----

    fn grid(
        &self,
        rows: Vec<Vec<Bx>>,
        align: impl Fn(usize) -> Align,
        col_gap: f32,
        ctx: Ctx,
    ) -> Bx {
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        let widths: Vec<f32> = (0..cols)
            .map(|j| {
                rows.iter()
                    .filter_map(|r| r.get(j))
                    .map(Bx::wide)
                    .fold(0.0, f32::max)
            })
            .collect();
        // Mesuré : interligne typographique de la police, ou encre + 630 unités si les lignes sont hautes.
        let line = self.measured(ctx, 2400.0);
        let clearance = self.measured(ctx, 630.0);
        let mut ys = Vec::new();
        let mut extents = Vec::new();
        for r in &rows {
            let asc = r.iter().map(|b| b.asc).fold(0.0, f32::max);
            let desc = r.iter().map(|b| b.desc).fold(0.0, f32::max);
            let y = match (ys.last(), extents.last()) {
                (Some(&y), Some(&(_, d))) => y - line.max(d + asc + clearance),
                _ => 0.0,
            };
            ys.push(y);
            extents.push((asc, desc));
        }
        let mut out = Bx::default();
        if rows.is_empty() {
            return out;
        }
        let top = extents[0].0;
        let bottom = ys[ys.len() - 1] - extents[extents.len() - 1].1;
        let shift = self.axis(ctx) - (top + bottom) / 2.0;
        let mut total = 0.0;
        for (i, r) in rows.iter().enumerate() {
            let mut x = 0.0;
            for (j, cell) in r.iter().enumerate() {
                let free = widths[j] - cell.wide();
                let dx = match align(j) {
                    Align::Left => 0.0,
                    Align::Center => free / 2.0,
                    Align::Right => free,
                };
                out.put(cell, x + dx, ys[i] + shift);
                x += widths[j] + if j + 1 < cols { col_gap } else { 0.0 };
            }
        }
        for (j, w) in widths.iter().enumerate() {
            total += w + if j + 1 < cols { col_gap } else { 0.0 };
        }
        out.w = total;
        out
    }

    /// Les `&` découpent chaque ligne ; les colonnes alternent droite puis gauche.
    fn equation_array(&self, e: &Value, ctx: Ctx) -> Bx {
        let Some(lines) = e.as_array() else {
            return Bx::default();
        };
        let mut rows = Vec::new();
        let mut aligned = false;
        for line in lines {
            let mut atoms = Vec::new();
            self.atoms(line, ctx, &mut atoms);
            let mut cells = Vec::new();
            let mut current = Vec::new();
            // Une cellule commençant par une relation garde l'espace qui la précède.
            let mut last: Option<Class> = None;
            let mut lead = 0.0;
            for a in atoms {
                if a.align {
                    aligned = true;
                    last = current.last().map(|a: &Atom| a.right);
                    cells.push(self.cell(std::mem::take(&mut current), lead, ctx));
                    continue;
                }
                if current.is_empty() {
                    lead = last.take().map_or(0.0, |p| {
                        self.u(ctx, self.font.upem) * spacing(p, a.left, ctx.level > 0) / 18.0
                    });
                }
                current.push(a);
            }
            cells.push(self.cell(current, lead, ctx));
            rows.push(cells);
        }
        let align = move |j: usize| match (aligned, j % 2) {
            (false, _) => Align::Center,
            (true, 0) => Align::Right,
            (true, _) => Align::Left,
        };
        self.grid(rows, align, 0.0, ctx)
    }

    fn cell(&self, atoms: Vec<Atom>, lead: f32, ctx: Ctx) -> Bx {
        let inner = self.join(atoms, ctx);
        let mut out = Bx::default();
        out.put(&inner, lead, 0.0);
        out.w = inner.w + lead;
        out.ic = inner.ic;
        out
    }

    // ----- accents, barres, accolades, encadrés -----

    fn accent(&self, base: Bx, chr: char, ctx: Ctx) -> Bx {
        let f = self.font;
        let size = self.size_at(ctx.level);
        let k = size / f.upem;
        let c = f.c();
        let mut base = base;
        // i et j perdent leur point sous un accent.
        if let Some((g, _)) = base.single {
            let dotless = f.substitute(g, b"dtls", 0);
            if dotless != g {
                let marks: Vec<Item> = base
                    .items
                    .iter()
                    .filter(|i| matches!(i, Item::Stop { .. }))
                    .copied()
                    .collect();
                base = self.glyph(dotless, ctx);
                base.items.extend(marks);
            }
        }
        let mut g = f.gid(chr);
        let target = base.w;
        let grows = matches!(
            chr,
            '\u{302}' | '\u{303}' | '\u{30C}' | '\u{305}' | '\u{20D6}' | '\u{20D7}' | '\u{20E1}'
        );
        let arrow = matches!(chr, '\u{20D6}' | '\u{20D7}' | '\u{20E1}');
        // Point d'attache de la base, où se centre l'accent.
        let base_at = match base.single {
            Some((bg, bs)) => f
                .accent_attach(bg)
                .map_or((base.w + base.ic) / 2.0, |a| a * bs / f.upem),
            None => base.wide() / 2.0,
        };
        let mut assembled = None;
        // Mesuré : sous une seule lettre, seules les flèches s'étirent.
        if grows && (arrow || base.single.is_none()) {
            if let Some(con) = f
                .variants()
                .horizontal_constructions
                .get(ttf_parser::GlyphId(g))
            {
                let fits = |adv: u16| adv as f32 * k <= target * 1.05;
                match con.assembly {
                    Some(a) if arrow && base.single.is_some() => {
                        // Mesuré sur 30 lettres : la flèche fait deux fois ce qui dépasse à droite du point
                        // d'attache, et n'est assemblée que si elle atteint le plus court assemblage.
                        let need = 2.0 * (base.w - base_at);
                        if need >= self.shortest_assembly(a, k) {
                            assembled =
                                Some((base_at - need / 2.0, self.assemble(a, need, false, ctx)));
                        }
                    }
                    // Sur plusieurs lettres, la flèche couvre toute la base.
                    Some(a)
                        if arrow
                            && target
                                > con
                                    .variants
                                    .get(0)
                                    .map_or(0.0, |v| v.advance_measurement as f32 * k) =>
                    {
                        assembled = Some((
                            (base.wide() - target) / 2.0,
                            self.assemble(a, target, false, ctx),
                        ));
                    }
                    _ => {
                        if !arrow {
                            for var in con.variants {
                                if fits(var.advance_measurement) {
                                    g = var.variant_glyph.0;
                                }
                            }
                        }
                    }
                }
            }
        }
        if base.asc > self.u(ctx, c.flattened_accent_base_height().value as f32) {
            g = f.substitute(g, b"flac", 0);
        }
        let lift = (base.asc - self.u(ctx, c.accent_base_height().value as f32)).max(0.0);
        let (x, acc) = assembled.unwrap_or_else(|| {
            let acc = self.glyph(g, ctx);
            let (x0, _, x1, _) = f.ink(g);
            let acc_at = f.accent_attach(g).unwrap_or((x0 + x1) / 2.0) * k;
            (base_at - acc_at, acc)
        });
        let mut out = Bx::default();
        out.put(&base, 0.0, 0.0);
        out.put(&acc, x, lift);
        out.w = base.w;
        out.ic = base.ic;
        out
    }

    /// Longueur du plus court assemblage qui contient des extensions (recouvrements au maximum).
    fn shortest_assembly(&self, a: ttf_parser::math::GlyphAssembly, k: f32) -> f32 {
        let parts: Vec<_> = a.parts.into_iter().collect();
        let full: f32 = parts.iter().map(|p| p.full_advance as f32).sum();
        let overlap: f32 = parts
            .windows(2)
            .map(|w| w[0].end_connector_length.min(w[1].start_connector_length) as f32)
            .sum();
        (full - overlap) * k
    }

    fn bar(&self, base: Bx, top: bool, ctx: Ctx) -> Bx {
        let c = self.font.c();
        let v = |x: ttf_parser::math::MathValue| self.u(ctx, x.value as f32);
        let mut out = Bx::default();
        out.put(&base, 0.0, 0.0);
        let w = base.wide();
        if top {
            let t = v(c.overbar_rule_thickness());
            out.rule(0.0, base.asc + v(c.overbar_vertical_gap()), w, t);
            out.asc += v(c.overbar_extra_ascender());
        } else {
            let t = v(c.underbar_rule_thickness());
            out.rule(0.0, -base.desc - v(c.underbar_vertical_gap()) - t, w, t);
            out.desc += v(c.underbar_extra_descender());
        }
        out.w = w;
        out
    }

    fn group_char(&self, base: Bx, chr: char, top: bool, ctx: Ctx) -> Bx {
        let g = self.font.gid(chr);
        let k = self.size_at(ctx.level) / self.font.upem;
        let target = base.wide();
        let mut mark = self.glyph(g, ctx);
        if let Some(con) = self
            .font
            .variants()
            .horizontal_constructions
            .get(ttf_parser::GlyphId(g))
        {
            // Mesuré : Word assemble l'accolade à la largeur exacte dès que c'est possible.
            let smallest: f32 = con.assembly.map_or(f32::MAX, |a| {
                a.parts
                    .into_iter()
                    .filter(|p| !p.part_flags.extender())
                    .map(|p| p.full_advance as f32 * k)
                    .sum()
            });
            match con.assembly {
                Some(a) if target > smallest => mark = self.assemble(a, target, false, ctx),
                _ => {
                    for var in con.variants {
                        if var.advance_measurement as f32 * k <= target {
                            mark = self.glyph(var.variant_glyph.0, ctx);
                        }
                    }
                }
            }
        }
        let gap = self.u(
            ctx,
            self.font.c().stretch_stack_gap_below_min().value as f32,
        );
        let mut out = Bx::default();
        out.put(&base, 0.0, 0.0);
        // `-desc` est l'ordonnée du bas, `asc` celle du haut (négative pour une accolade basse).
        let dy = if top {
            (base.asc + gap + mark.desc).max(0.0)
        } else {
            -(base.desc + gap + mark.asc).max(0.0)
        };
        let x = (target - mark.w) / 2.0;
        out.items.extend(mark.items.iter().map(|i| i.moved(x, dy)));
        let (lo, hi) = (dy - mark.desc, dy + mark.asc);
        out.asc = out.asc.max(hi);
        out.desc = out.desc.max(-lo);
        out.w = target;
        out
    }

    fn border_box(&self, base: Bx, n: &Value, ctx: Ctx) -> Bx {
        let hide = |k: &str| n.get(k).and_then(Value::as_bool).unwrap_or(false);
        let t = self.u(ctx, self.font.c().fraction_rule_thickness().value as f32);
        // Mesuré : un sixième de cadratin de marge.
        let pad = self.u(ctx, self.font.upem) / 6.0;
        let w = base.wide() + 2.0 * (pad + t);
        let (lo, hi) = (-base.desc - pad - t, base.asc + pad + t);
        let mut out = Bx::default();
        out.put(&base, pad + t, 0.0);
        if !hide("hideTop") {
            out.rule(0.0, hi - t, w, t);
        }
        if !hide("hideBot") {
            out.rule(0.0, lo, w, t);
        }
        if !hide("hideLeft") {
            out.rule(0.0, lo, t, hi - lo);
        }
        if !hide("hideRight") {
            out.rule(w - t, lo, t, hi - lo);
        }
        if hide("strikeH") {
            out.rule(0.0, (lo + hi) / 2.0, w, t);
        }
        if hide("strikeV") {
            out.rule(w / 2.0, lo, t, hi - lo);
        }
        out.w = w;
        out
    }
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Center,
    Right,
}

/// Espace entre deux classes, en dix-huitièmes de cadratin (règles de TeX, confirmées sur Word).
fn spacing(left: Class, right: Class, script: bool) -> f32 {
    use Class::*;
    let (v, text_only) = match (left, right) {
        (Ord | Close, Op) | (Op, Ord | Op) => (3.0, false),
        (Inner, Op) => (3.0, false),
        (Ord | Close, Inner) | (Op, Inner) | (Inner, Ord | Open | Inner | Punct) => (3.0, true),
        (Punct, _) => (3.0, true),
        (Ord | Close | Inner, Bin) | (Bin, Ord | Op | Open | Inner) => (4.0, true),
        (Ord | Close | Inner | Op, Rel) | (Rel, Ord | Op | Open | Inner) => (5.0, true),
        _ => (0.0, false),
    };
    if script && text_only { 0.0 } else { v }
}

/// Caractère affiché et classe d'espacement.
fn classify(ch: char) -> (char, Class) {
    use Class::*;
    let ch = match ch {
        '-' => '−',
        '\'' => '′',
        '*' => '∗',
        ':' => '∶',
        c => c,
    };
    let class = match ch {
        '+' | '−' | '±' | '∓' | '×' | '÷' | '⋅' | '∘' | '∪' | '∩' | '∧' | '∨' | '∗' | '⊕' | '⊗'
        | '∖' => Bin,
        '=' | '<' | '>' | '≤' | '≥' | '≠' | '≈' | '≡' | '∼' | '≃' | '∝' | '∈' | '∉' | '∋' | '⊂'
        | '⊃' | '⊆' | '⊇' | '→' | '←' | '↔' | '⇒' | '⇐' | '⇔' | '↦' | '∶' | '∥' | '⊥' | '≔' => {
            Rel
        }
        '(' | '[' | '{' | '⟨' | '⌊' | '⌈' => Open,
        ')' | ']' | '}' | '⟩' | '⌋' | '⌉' | '!' => Close,
        ',' | ';' => Punct,
        _ => Ord,
    };
    (ch, class)
}

/// Les lettres sont stockées droites : l'italique mathématique est appliqué ici.
fn math_alnum(ch: char, style: Style) -> char {
    let at = |base: u32, off: u32| char::from_u32(base + off).unwrap_or(ch);
    let c = ch as u32;
    if style.scr == Some("double-struck") {
        return match ch {
            'C' => 'ℂ',
            'H' => 'ℍ',
            'N' => 'ℕ',
            'P' => 'ℙ',
            'Q' => 'ℚ',
            'R' => 'ℝ',
            'Z' => 'ℤ',
            'A'..='Z' => at(0x1D538, c - 'A' as u32),
            'a'..='z' => at(0x1D552, c - 'a' as u32),
            '0'..='9' => at(0x1D7D8, c - '0' as u32),
            _ => ch,
        };
    }
    let (bold, italic) = match style.sty {
        Some("p") => (false, false),
        Some("b") => (true, false),
        Some("bi") => (true, true),
        _ => (false, true),
    };
    let latin = |upper: u32, lower: u32| match ch {
        'A'..='Z' => at(upper, c - 'A' as u32),
        'a'..='z' => at(lower, c - 'a' as u32),
        _ => ch,
    };
    match (bold, italic) {
        (false, false) => ch,
        (true, false) => match ch {
            '0'..='9' => at(0x1D7CE, c - '0' as u32),
            _ => latin(0x1D400, 0x1D41A),
        },
        (b, true) => match ch {
            'h' if !b => 'ℎ',
            // Grec : Word met aussi les majuscules en italique.
            'Α'..='Ω' => at(if b { 0x1D71C } else { 0x1D6E2 }, c - 'Α' as u32),
            'α'..='ω' => at(if b { 0x1D736 } else { 0x1D6FC }, c - 'α' as u32),
            '∂' => at(if b { 0x1D74F } else { 0x1D715 }, 0),
            'ϵ' => at(if b { 0x1D750 } else { 0x1D716 }, 0),
            'ϑ' => at(if b { 0x1D751 } else { 0x1D717 }, 0),
            'ϕ' => at(if b { 0x1D753 } else { 0x1D719 }, 0),
            _ => latin(
                if b { 0x1D468 } else { 0x1D434 },
                if b { 0x1D482 } else { 0x1D44E },
            ),
        },
    }
}
