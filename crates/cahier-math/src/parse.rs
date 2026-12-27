//! UnicodeMath (format linéaire de Word) vers l'arbre OMML.
//!
//! Le même analyseur sert à convertir un texte entier et à construire au fil de la frappe : les
//! structures déjà construites sont des opérandes comme les autres.

use cahier_core::{MathNode, NodeKind, Seq};

use crate::tables::functions;
use crate::token::{Marks, Tok, chr, flag, flatten, unflatten};

/// Grands opérateurs : suivis de bornes et d'un opérande.
const NARY: &str = "∑∏∐∫∬∭∮∯∰⋃⋂⋁⋀⨀⨁⨂⨄";
/// Signes qui séparent deux opérandes.
pub(crate) const OPERATORS: &str =
    "+-−±∓×÷⋅∘∗*=<>≤≥≠≈≡≢∼≃≄≁≉≮≯≰≱≪≫∝∈∉∋∌⊂⊃⊄⊅⊆⊇⊈⊉∪∩∖∧∨⊕⊗→←↔⇒⇐⇔↦↗↘≔∷∥⊥∣│,;:.∀∃∄¬";
/// Signes de construction du format linéaire.
const BUILD: &str = "&@#/⁄∕¦⒞^_▒\u{2061}\u{2062}┬┴";
/// Ouvrants des structures et des décorations.
const STRUCT: &str = "√∛∜⒭■█Ⓒ⒨⒱⒩ⓢⓈ¯▁▱⏞⏟▭□⟡⬍";
const LIMIT_NAMES: [&str; 8] = ["lim", "max", "min", "sup", "inf", "det", "gcd", "Pr"];

pub(crate) fn is_combining(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36F}' | '\u{20D0}'..='\u{20FF}')
}

fn is_prime(c: char) -> bool {
    matches!(c, '\'' | '′' | '″' | '‴')
}

fn superscript(c: char) -> Option<char> {
    "⁰¹²³⁴⁵⁶⁷⁸⁹"
        .chars()
        .position(|x| x == c)
        .and_then(|i| char::from_digit(i as u32, 10))
}

fn subscript(c: char) -> Option<char> {
    "₀₁₂₃₄₅₆₇₈₉"
        .chars()
        .position(|x| x == c)
        .and_then(|i| char::from_digit(i as u32, 10))
}

fn closer_of(c: char) -> bool {
    ")]}⟩\u{232a}\u{3009}⌋⌉〗┤".contains(c)
}
fn opener(c: char) -> bool {
    "([{⟨\u{2329}\u{3008}⌊⌈〖".contains(c)
}

/// Appariement des délimiteurs : `m[i]` est l'autre bout du délimiteur à la position `i`.
fn matching(t: &[Tok]) -> Vec<Option<usize>> {
    let mut m = vec![None; t.len()];
    // Intervalles à la française : `[0;1[`, `]-∞;0]` restent du texte, comme dans Word.
    let mut literal = vec![false; t.len()];
    let squares: Vec<usize> = (0..t.len())
        .filter(|&i| matches!(t[i].ch(), Some('[' | ']')))
        .collect();
    let mut k = 0;
    while k + 1 < squares.len() {
        let (a, b) = (squares[k], squares[k + 1]);
        let interval = (a..b).any(|i| t[i].ch() == Some(';'));
        if interval && (t[a].ch(), t[b].ch()) != (Some('['), Some(']')) {
            literal[a] = true;
            literal[b] = true;
            k += 2;
        } else {
            k += 1;
        }
    }
    // `├…┤` : Word garde ces formes en texte (oracle M052, M099, M100).
    let has_open_box = t.iter().any(|x| x.ch() == Some('├'));
    let mut stack: Vec<(usize, char)> = Vec::new();
    for i in 0..t.len() {
        let Some(c) = t[i].ch() else { continue };
        if literal[i] {
            continue;
        }
        if c == '|' || c == '‖' {
            let after_operand = i > 0 && ends_operand(&t[i - 1]);
            match stack.last() {
                Some(&(j, top)) if top == c && after_operand => {
                    m[i] = Some(j);
                    m[j] = Some(i);
                    stack.pop();
                }
                _ if !after_operand || c == '‖' => stack.push((i, c)),
                // `2|x|` : une barre après un nombre ouvre si une autre la ferme plus loin.
                _ if t[i + 1..].iter().any(|x| x.ch() == Some(c)) => stack.push((i, c)),
                _ => {}
            }
        } else if opener(c) {
            stack.push((i, c));
        } else if closer_of(c) {
            if c == '┤' && has_open_box {
                continue;
            }
            // Une barre restée ouverte à l'intérieur n'est que du texte.
            let found = stack.iter().rposition(|&(_, o)| {
                if c == '〗' {
                    o == '〖'
                } else {
                    opener(o) && o != '〖'
                }
            });
            if let Some(p) = found {
                if stack[p + 1..].iter().any(|&(_, o)| o == '〖') {
                    continue;
                }
                // Word garde `〖 〗` autour d'un intervalle à la française.
                if c == '〗' && literal[stack[p].0..i].contains(&true) {
                    stack.truncate(p);
                    continue;
                }
                let (j, _) = stack[p];
                stack.truncate(p);
                m[i] = Some(j);
                m[j] = Some(i);
            }
        }
    }
    m
}

fn ends_operand(t: &Tok) -> bool {
    match t.ch() {
        None => true,
        Some(c) => {
            !(c == ' ' || OPERATORS.contains(c) || BUILD.contains(c) || opener(c) || c == '|')
                && !NARY.contains(c)
        }
    }
}

#[derive(Default)]
struct Factor {
    items: Vec<Tok>,
    /// Contenu d'un groupe entre parenthèses : retiré quand il devient un argument.
    group: Option<Vec<Tok>>,
    built: bool,
}

impl Factor {
    fn plain(items: Vec<Tok>) -> Factor {
        Factor {
            items,
            group: None,
            built: false,
        }
    }
    fn node(n: MathNode) -> Factor {
        Factor {
            items: vec![Tok::N(n)],
            group: None,
            built: true,
        }
    }
    fn stripped(self) -> Seq {
        unflatten(self.group.unwrap_or(self.items))
    }
}

fn node(kind: NodeKind, args: Vec<Seq>) -> MathNode {
    let mut n = MathNode::new(kind);
    n.args = args;
    n
}

/// `d(f{noBar})`, tel que `⒞` le construit.
fn is_binomial(s: &Seq) -> bool {
    matches!(flatten(s).as_slice(), [Tok::N(d)] if d.kind == NodeKind::Delimiter
        && d.props.is_empty()
        && d.args.len() == 1
        && matches!(flatten(&d.args[0]).as_slice(), [Tok::N(f)] if f.kind == NodeKind::Fraction
            && f.props.get("type").and_then(|v| v.as_str()) == Some("noBar")))
}

pub(crate) struct Parser<'a> {
    t: &'a [Tok],
    m: Vec<Option<usize>>,
    /// L'espace vient d'être tapée : une structure inachevée se construit avec des cases vides.
    space_end: bool,
}

impl<'a> Parser<'a> {
    pub fn new(t: &'a [Tok], space_end: bool) -> Parser<'a> {
        Parser {
            t,
            m: matching(t),
            space_end,
        }
    }

    pub fn run(&self) -> Vec<Tok> {
        let out = self.range(0, self.t.len());
        // `#(1)` : numéro d'équation.
        if out.iter().any(|x| x.ch() == Some('#')) {
            let mut n = node(NodeKind::EqArray, vec![unflatten(out)]);
            n.props.insert("maxDist".into(), 1.into());
            return vec![Tok::N(n)];
        }
        out
    }

    fn at(&self, i: usize, end: usize) -> Option<char> {
        (i < end).then(|| self.t[i].ch()).flatten()
    }

    fn starts_operand(&self, i: usize, end: usize) -> bool {
        if i >= end {
            return false;
        }
        let Some(c) = self.t[i].ch() else {
            return true;
        };
        if c == ' ' || OPERATORS.contains(c) && !matches!(c, '∣' | '│') {
            return false;
        }
        if BUILD.contains(c) || matches!(c, '∣' | '│') {
            return false;
        }
        if opener(c) || c == '|' || c == '‖' {
            // `‖` seul reste un caractère, les autres ouvrants sans fermant un séparateur.
            return self.m[i].is_some_and(|j| j > i && j < end) || c == '‖';
        }
        if closer_of(c) {
            return false;
        }
        true
    }

    fn range(&self, from: usize, end: usize) -> Vec<Tok> {
        let mut out = Vec::new();
        let mut i = from;
        while i < end {
            let fraction_start = self.space_end && matches!(self.at(i, end), Some('/' | '¦'));
            if self.starts_operand(i, end) || fraction_start {
                let (f, j) = self.fraction(i, end);
                if j > i {
                    out.extend(f.items);
                    i = j;
                    continue;
                }
            }
            // `U+2062` sépare deux opérandes sans rien montrer.
            let separator = self.at(i, end) == Some('▒') && matches!(out.last(), Some(Tok::N(_)));
            if self.at(i, end) != Some('\u{2062}') && !separator {
                out.push(self.t[i].clone());
            }
            i += 1;
        }
        out
    }

    /// `a/b/c` associe à gauche.
    fn fraction(&self, i: usize, end: usize) -> (Factor, usize) {
        let (mut num, mut j) = if self.starts_operand(i, end) {
            self.operand(i, end)
        } else {
            (Factor::default(), i)
        };
        while let Some(op @ ('/' | '⁄' | '∕' | '¦' | '⒞')) = self.at(j, end) {
            let (den, k) = match self.signed(j + 1, end, false) {
                Some((f, k)) => (f.stripped(), k),
                None if self.space_end => (Seq::default(), j + 1),
                None => break,
            };
            let mut n = node(NodeKind::Fraction, vec![num.stripped(), den]);
            let kind = match op {
                '⁄' => Some("skw"),
                '∕' => Some("lin"),
                '¦' | '⒞' => Some("noBar"),
                _ => None,
            };
            if let Some(kind) = kind {
                n.props.insert("type".into(), kind.into());
            }
            num = Factor::node(n);
            if op == '⒞' {
                let d = node(NodeKind::Delimiter, vec![unflatten(num.items)]);
                num = Factor::node(d);
            }
            j = k;
            if self.at(j, end) == Some(' ') {
                j += 1;
            }
        }
        (num, j)
    }

    /// Argument qui peut commencer par un signe : `x^-1`.
    fn signed(&self, i: usize, end: usize, script: bool) -> Option<(Factor, usize)> {
        if let Some('-' | '−' | '+' | '±' | '∓') = self.at(i, end) {
            let sign = self.t[i].clone();
            let (f, j) = if self.starts_operand(i + 1, end) {
                if script {
                    self.scripted(i + 1, end, true, false)
                } else {
                    self.operand(i + 1, end)
                }
            } else {
                (Factor::default(), i + 1)
            };
            let mut items = vec![sign];
            items.extend(f.group.unwrap_or(f.items));
            return Some((Factor::plain(items), j));
        }
        if !self.starts_operand(i, end) {
            // `^+` , `^*` : un signe seul en exposant (`ℝ^*`).
            return None;
        }
        Some(if script {
            self.scripted(i, end, true, false)
        } else {
            self.operand(i, end)
        })
    }

    /// Facteurs juxtaposés : `ab/cd` est `(ab)/(cd)`.
    fn operand(&self, i: usize, end: usize) -> (Factor, usize) {
        let mut out = Factor::default();
        let mut j = i;
        let mut count = 0;
        while self.starts_operand(j, end) {
            let (f, k) = self.scripted(j, end, true, true);
            if k <= j {
                break;
            }
            out.built |= f.built;
            out.group = if count == 0 { f.group } else { None };
            out.items.extend(f.items);
            j = k;
            count += 1;
        }
        // L'espace qui a fermé une structure disparaît.
        if out.built && self.at(j, end) == Some(' ') {
            j += 1;
        }
        (out, j)
    }

    fn scripted(&self, i: usize, end: usize, sup_ok: bool, sub_ok: bool) -> (Factor, usize) {
        let (mut f, j) = self.primary(i, end);
        // Comme Word : `mc^2` élève `c`, `12^2` élève `12`.
        let script = matches!(self.at(j, end), Some('^' | '_'))
            && (self.at(j, end) == Some('^') && sup_ok || self.at(j, end) == Some('_') && sub_ok);
        let mut head = Vec::new();
        if script && !f.built && f.items.len() > 1 && self.at(i, end) != Some('\\') {
            let number =
                |t: &Tok| matches!(t.ch(), Some(c) if c.is_ascii_digit() || c == ',' || c == '.');
            let mut from = f.items.len() - 1;
            while number(&f.items[from]) && from > 0 && number(&f.items[from - 1]) {
                from -= 1;
            }
            head = f.items.drain(..from).collect();
        }
        let (mut f, j) = self.postfix(f, j, end, sup_ok, sub_ok, false);
        if !head.is_empty() {
            head.append(&mut f.items);
            f.items = head;
            f.group = None;
        }
        (f, j)
    }

    /// Argument d'indice ou d'exposant, parenthèses retirées.
    fn script(&self, i: usize, end: usize, sup: bool) -> Option<(Seq, usize)> {
        if let Some('-' | '−' | '+' | '±' | '∓' | '*' | '∗') = self.at(i, end) {
            let mut items = vec![self.t[i].clone()];
            let mut j = i + 1;
            if self.starts_operand(j, end) {
                let (f, k) = self.scripted(j, end, sup, !sup);
                items.extend(f.group.unwrap_or(f.items));
                j = k;
            }
            return Some((unflatten(items), j));
        }
        if self.starts_operand(i, end) {
            // Un exposant peut porter un exposant (`a^b^c`), jamais l'indice de sa base.
            let (f, j) = self.scripted(i, end, sup, !sup);
            return Some((f.stripped(), j));
        }
        self.space_end.then(|| (Seq::default(), i))
    }

    fn postfix(
        &self,
        mut f: Factor,
        mut j: usize,
        end: usize,
        sup_ok: bool,
        sub_ok: bool,
        limits: bool,
    ) -> (Factor, usize) {
        while let Some(c) = self.at(j, end) {
            if is_combining(c) {
                // L'accent porte sur le groupe entre parenthèses, sinon sur le dernier caractère.
                let (mut head, base) = match f.group.take() {
                    Some(inner) if f.items.len() == 1 => (Vec::new(), inner),
                    _ => {
                        let last = f.items.pop().into_iter().collect();
                        (std::mem::take(&mut f.items), last)
                    }
                };
                let mut n = node(NodeKind::Accent, vec![unflatten(base)]);
                if c != '\u{302}' {
                    n.props.insert("chr".into(), c.to_string().into());
                }
                head.push(Tok::N(n));
                f.items = head;
                f.built = true;
                j += 1;
            } else if is_prime(c) {
                let mut primes = Vec::new();
                while let Some(p) = self.at(j, end).filter(|c| is_prime(*c)) {
                    primes.push(chr(p, Marks::new()));
                    j += 1;
                }
                let base = unflatten(std::mem::take(&mut f.items));
                f = Factor::node(node(NodeKind::Sup, vec![base, unflatten(primes)]));
            } else if let Some(d) = superscript(c) {
                let base = unflatten(std::mem::take(&mut f.items));
                let d = Seq::text(&d.to_string());
                f = Factor::node(node(NodeKind::Sup, vec![base, d]));
                j += 1;
            } else if let Some(d) = subscript(c) {
                let base = unflatten(std::mem::take(&mut f.items));
                let d = Seq::text(&d.to_string());
                f = Factor::node(node(NodeKind::Sub, vec![base, d]));
                j += 1;
            } else if c == '┬' || c == '┴' {
                let Some((lim, k)) = self.script(j + 1, end, c == '┴') else {
                    break;
                };
                let kind = if c == '┬' {
                    NodeKind::LimLow
                } else {
                    NodeKind::LimUpp
                };
                let base = unflatten(std::mem::take(&mut f.items));
                f = Factor::node(node(kind, vec![base, lim]));
                j = k;
            } else if (c == '^' && sup_ok) || (c == '_' && sub_ok) {
                let sup_first = c == '^';
                let Some((a, k)) = self.script(j + 1, end, sup_first) else {
                    break;
                };
                j = k;
                let group_char = matches!(f.items.as_slice(), [Tok::N(n)]
                    if n.kind == NodeKind::GroupChr
                        && (n.props.get("pos").is_some()) == sup_first);
                let other = if sup_first { '_' } else { '^' };
                let second = (self.at(j, end) == Some(other))
                    .then(|| self.script(j + 1, end, !sup_first))
                    .flatten();
                let base = unflatten(std::mem::take(&mut f.items));
                f = Factor::node(match second {
                    Some((b, k)) => {
                        j = k;
                        let (sub, sup) = if sup_first { (b, a) } else { (a, b) };
                        node(NodeKind::SubSup, vec![base, sub, sup])
                    }
                    // Accolade : l'indice ou l'exposant se place dessous ou dessus.
                    None if group_char && sup_first => node(NodeKind::LimUpp, vec![base, a]),
                    None if group_char || (limits && !sup_first) => {
                        node(NodeKind::LimLow, vec![base, a])
                    }
                    None if sup_first => node(NodeKind::Sup, vec![base, a]),
                    None => node(NodeKind::Sub, vec![base, a]),
                });
            } else {
                break;
            }
        }
        (f, j)
    }

    fn primary(&self, i: usize, end: usize) -> (Factor, usize) {
        let tok = &self.t[i];
        let c = match tok {
            Tok::C(c, m) if flag(m, "nor") => {
                // Le texte normal est un seul bloc.
                let mut j = i + 1;
                while j < end && matches!(&self.t[j], Tok::C(_, n) if n == m) {
                    j += 1;
                }
                let _ = c;
                return (Factor::plain(self.t[i..j].to_vec()), j);
            }
            _ => match tok.ch() {
                Some(c) => c,
                None => return (Factor::plain(vec![tok.clone()]), i + 1),
            },
        };
        if c == '"' {
            if let Some(k) = (i + 1..end).find(|&k| self.t[k].ch() == Some('"')) {
                let mut marks = Marks::new();
                marks.insert("nor".into(), true.into());
                let text = self.t[i + 1..k]
                    .iter()
                    .filter_map(|x| match x {
                        Tok::C(c, _) => Some(Tok::C(*c, marks.clone())),
                        _ => None,
                    })
                    .collect();
                let mut f = Factor::plain(text);
                f.built = true;
                return (f, k + 1);
            }
            return (Factor::plain(vec![tok.clone()]), i + 1);
        }
        if c == '\\' && self.at(i + 1, end) == Some('/') {
            let mut marks = Marks::new();
            marks.insert("lit".into(), true.into());
            let mut f = Factor::plain(vec![Tok::C('/', marks)]);
            f.built = true;
            return (f, i + 2);
        }
        if let Some(k) = self.m[i].filter(|&k| k > i && k < end) {
            return (self.delimited(i, k), k + 1);
        }
        if STRUCT.contains(c)
            && let Some(x) = self.structure(c, i, end)
        {
            return x;
        }
        if NARY.contains(c)
            && let Some(x) = self.nary(c, i, end)
        {
            return x;
        }
        self.word(i, end)
    }

    fn delimited(&self, i: usize, k: usize) -> Factor {
        let open = self.t[i].ch().unwrap_or('(');
        let close = self.t[k].ch().unwrap_or(')');
        if open == '〖' {
            let inner = self.range(i + 1, k);
            let built = inner.iter().any(|x| matches!(x, Tok::N(_)));
            return Factor {
                group: Some(inner.clone()),
                items: inner,
                built,
            };
        }
        // `(_2^4)He` : indice et exposant placés avant la base.
        if open == '(' && matches!(self.at(i + 1, k), Some('_' | '^')) {
            let mut j = i + 1;
            let (mut sub, mut sup) = (Seq::default(), Seq::default());
            while let Some(c @ ('_' | '^')) = self.at(j, k) {
                let Some((a, n)) = self.script(j + 1, k, c == '^') else {
                    break;
                };
                if c == '_' {
                    sub = a;
                } else {
                    sup = a;
                }
                j = n;
            }
            if j == k {
                // La base suit : elle est prise par `prescripts`, faute de quoi elle reste vide.
                let n = node(NodeKind::Pre, vec![sub, sup, Seq::default()]);
                return Factor::node(n);
            }
        }
        let mut parts = Vec::new();
        let mut separator = None;
        let mut start = i + 1;
        let mut p = i + 1;
        while p < k {
            match self.t[p].ch() {
                Some(c @ ('│' | '∣')) if open != '|' => {
                    parts.push(unflatten(self.range(start, p)));
                    separator = Some(c);
                    start = p + 1;
                }
                _ => {
                    if let Some(q) = self.m[p].filter(|&q| q > p) {
                        p = q;
                    }
                }
            }
            p += 1;
        }
        parts.push(unflatten(self.range(start, k)));
        // `(n\choose k)` : une seule paire de parenthèses autour du coefficient.
        if open == '(' && close == ')' && parts.len() == 1 && is_binomial(&parts[0]) {
            let items = flatten(&parts[0]);
            return Factor {
                group: None,
                items,
                built: true,
            };
        }
        let group = (open == '(' && close == ')' && parts.len() == 1).then(|| flatten(&parts[0]));
        let mut n = node(NodeKind::Delimiter, parts);
        let open = match open {
            '\u{2329}' | '\u{3008}' => '⟨',
            c => c,
        };
        let close = match close {
            '\u{232a}' | '\u{3009}' => "⟩".to_string(),
            '┤' => String::new(),
            c => c.to_string(),
        };
        if open != '(' {
            n.props.insert("begChr".into(), open.to_string().into());
        }
        if close != ")" {
            n.props.insert("endChr".into(), close.into());
        }
        if separator == Some('∣') {
            n.props.insert("sepChr".into(), "∣".into());
        }
        Factor {
            group,
            items: vec![Tok::N(n)],
            built: true,
        }
    }

    /// Lignes (`@`) et cases (`&`) d'un groupe.
    fn cells(&self, open: usize, close: usize, columns: bool) -> Vec<Vec<Seq>> {
        let mut rows = vec![Vec::new()];
        let mut start = open + 1;
        let mut p = open + 1;
        while p < close {
            let c = self.t[p].ch();
            if c == Some('@') || (columns && c == Some('&')) {
                let cell = unflatten(self.range(start, p));
                if let Some(r) = rows.last_mut() {
                    r.push(cell);
                }
                if c == Some('@') {
                    rows.push(Vec::new());
                }
                start = p + 1;
            } else if let Some(q) = self.m[p].filter(|&q| q > p) {
                p = q;
            }
            p += 1;
        }
        let cell = unflatten(self.range(start, close));
        if let Some(r) = rows.last_mut() {
            r.push(cell);
        }
        rows
    }

    fn structure(&self, c: char, i: usize, end: usize) -> Option<(Factor, usize)> {
        let group = (self.at(i + 1, end) == Some('('))
            .then(|| self.m[i + 1])
            .flatten()
            .filter(|&k| k < end);
        match c {
            '√' | '∛' | '∜' | '⒭' => {
                let mut degree = match c {
                    '∛' => Some(Seq::text("3")),
                    '∜' => Some(Seq::text("4")),
                    _ => None,
                };
                let mut body = None;
                let mut j = i + 1;
                // `√(3&x)` : le degré avant `&`.
                if let Some(k) = group {
                    let amp = (i + 2..k).find(|&p| self.t[p].ch() == Some('&'));
                    if let Some(a) = amp {
                        degree = Some(unflatten(self.range(i + 2, a)));
                        body = Some(unflatten(self.range(a + 1, k)));
                        j = k + 1;
                    }
                }
                if body.is_none() {
                    if self.starts_operand(j, end) {
                        let (f, k) = self.scripted(j, end, true, true);
                        body = Some(f.stripped());
                        j = k;
                    } else if self.space_end && j >= end {
                        body = Some(Seq::default());
                    }
                }
                let hidden = degree.is_none();
                let mut n = node(NodeKind::Radical, vec![degree.unwrap_or_default(), body?]);
                if hidden {
                    n.props.insert("degHide".into(), true.into());
                }
                Some((Factor::node(n), j))
            }
            '■' | '⒨' | '⒱' | '⒩' | 'ⓢ' | 'Ⓢ' => {
                let k = group?;
                let rows = self.cells(i + 1, k, true);
                let cols = rows.iter().map(Vec::len).max().unwrap_or(1);
                let mut args = Vec::new();
                for mut r in rows {
                    r.resize(cols, Seq::default());
                    args.append(&mut r);
                }
                let mut n = node(NodeKind::Matrix, args);
                n.cols = cols;
                let fences = match c {
                    '⒨' => Some(("(", ")")),
                    '⒱' => Some(("|", "|")),
                    '⒩' => Some(("‖", "‖")),
                    'ⓢ' => Some(("[", "]")),
                    'Ⓢ' => Some(("{", "}")),
                    _ => None,
                };
                let f = match fences {
                    Some((a, b)) => {
                        let mut d = node(NodeKind::Delimiter, vec![unflatten([Tok::N(n)])]);
                        if a != "(" {
                            d.props.insert("begChr".into(), a.into());
                            d.props.insert("endChr".into(), b.into());
                        }
                        Factor::node(d)
                    }
                    None => Factor::node(n),
                };
                Some((f, k + 1))
            }
            '█' | 'Ⓒ' => {
                let k = group?;
                let lines = self.cells(i + 1, k, false).into_iter().flatten().collect();
                let n = node(NodeKind::EqArray, lines);
                let f = if c == 'Ⓒ' {
                    let mut d = node(NodeKind::Delimiter, vec![unflatten([Tok::N(n)])]);
                    d.props.insert("begChr".into(), "{".into());
                    d.props.insert("endChr".into(), "".into());
                    Factor::node(d)
                } else {
                    Factor::node(n)
                };
                Some((f, k + 1))
            }
            _ => {
                let (body, j) = if self.starts_operand(i + 1, end) {
                    let (f, j) = self.primary(i + 1, end);
                    // `¯x^2` : la barre ne couvre que ce qui la suit immédiatement.
                    (f.stripped(), j)
                } else if self.space_end && i + 1 >= end {
                    (Seq::default(), i + 1)
                } else {
                    return None;
                };
                let kind = match c {
                    '¯' | '▁' | '▱' => NodeKind::Bar,
                    '⏞' | '⏟' => NodeKind::GroupChr,
                    '▭' => NodeKind::BorderBox,
                    '□' => NodeKind::Boxed,
                    _ => NodeKind::Phantom,
                };
                let mut n = node(kind, vec![body]);
                let p = &mut n.props;
                match c {
                    '¯' => {
                        p.insert("pos".into(), "top".into());
                    }
                    '⏞' => {
                        p.insert("chr".into(), "⏞".into());
                        p.insert("pos".into(), "top".into());
                        p.insert("vertJc".into(), "bot".into());
                    }
                    '□' => {
                        p.insert("noBreak".into(), false.into());
                    }
                    '⟡' => {
                        p.insert("show".into(), false.into());
                    }
                    '⬍' => {
                        p.insert("zeroAsc".into(), true.into());
                        p.insert("zeroDesc".into(), true.into());
                    }
                    _ => {}
                }
                Some((Factor::node(n), j))
            }
        }
    }

    fn nary(&self, c: char, i: usize, end: usize) -> Option<(Factor, usize)> {
        let mut j = i + 1;
        // `∑1` force les bornes dessus-dessous, `∫0` sur le côté.
        let loc = match self.at(j, end) {
            Some('1') => Some("undOvr"),
            Some('0') => Some("subSup"),
            _ => None,
        }
        .filter(|_| matches!(self.at(j + 1, end), None | Some('_' | '^' | '▒' | ' ')));
        if loc.is_some() {
            j += 1;
        }
        let (mut sub, mut sup) = (None, None);
        while let Some(s @ ('_' | '^')) = self.at(j, end) {
            let Some((a, k)) = self.script(j + 1, end, s == '^') else {
                break;
            };
            if s == '_' {
                sub = Some(a);
            } else {
                sup = Some(a);
            }
            j = k;
        }
        let mut k = j;
        if matches!(self.at(k, end), Some(' ' | '▒')) {
            k += 1;
        }
        let mut body = Vec::new();
        if self.starts_operand(k, end) {
            loop {
                let (f, n) = self.fraction(k, end);
                if n <= k {
                    break;
                }
                body.extend(f.items);
                k = n;
                // `x^2 ⅆx` : la différentielle reste sous le signe.
                if self.at(k, end) == Some(' ') && self.at(k + 1, end) == Some('ⅆ') {
                    k += 1;
                }
                if self.at(k, end) != Some('ⅆ') {
                    break;
                }
            }
        } else if self.space_end && k >= end {
        } else if sub.is_none() && sup.is_none() {
            return None;
        } else {
            k = j;
        }
        let (no_sub, no_sup) = (sub.is_none(), sup.is_none());
        let mut n = node(
            NodeKind::Nary,
            vec![
                sub.unwrap_or_default(),
                sup.unwrap_or_default(),
                unflatten(body),
            ],
        );
        if c != '∫' {
            n.props.insert("chr".into(), c.to_string().into());
        }
        if let Some(loc) = loc {
            n.props.insert("limLoc".into(), loc.into());
        }
        if no_sub {
            n.props.insert("subHide".into(), true.into());
        }
        if no_sup {
            n.props.insert("supHide".into(), true.into());
        }
        Some((Factor::node(n), k))
    }

    /// Suite de lettres et de chiffres, nom de fonction compris.
    fn word(&self, i: usize, end: usize) -> (Factor, usize) {
        let wordy = |j: usize| -> bool {
            let Some(c) = self.at(j, end) else {
                return false;
            };
            if matches!(c, '.' | ',') {
                let digit = |k: usize| self.at(k, end).is_some_and(|c| c.is_ascii_digit());
                return j > i && digit(j - 1) && digit(j + 1);
            }
            if c == ' ' || OPERATORS.contains(c) || BUILD.contains(c) || STRUCT.contains(c) {
                return false;
            }
            if opener(c) || closer_of(c) || matches!(c, '|' | '‖' | '"') || NARY.contains(c) {
                return false;
            }
            !(is_combining(c) || is_prime(c) || superscript(c).is_some() || subscript(c).is_some())
        };
        let mut j = i + 1;
        while wordy(j) {
            if self.at(j, end) == Some('\\') && self.at(j + 1, end) == Some('/') {
                break;
            }
            j += 1;
        }
        let text: String = (i..j).filter_map(|k| self.t[k].ch()).collect();
        // `2sin x` : le nombre, puis la fonction.
        let letters = text.trim_start_matches(|c: char| c.is_ascii_digit() || c == ',' || c == '.');
        let skip = text.chars().count() - letters.chars().count();
        let known = functions().iter().any(|f| f == letters);
        if known && skip > 0 {
            return (Factor::plain(self.t[i..i + skip].to_vec()), i + skip);
        }
        let applied = self.at(j, end) == Some('\u{2061}') && text.starts_with(char::is_alphabetic);
        if (known || applied)
            && let Some(x) = self.function(&text, i, j, end)
        {
            return x;
        }
        (Factor::plain(self.t[i..j].to_vec()), j)
    }

    fn function(&self, name: &str, i: usize, j: usize, end: usize) -> Option<(Factor, usize)> {
        let mut marks = Marks::new();
        marks.insert("sty".into(), "p".into());
        let upright = (i..j)
            .filter_map(|k| self.t[k].ch())
            .map(|c| Tok::C(c, marks.clone()))
            .collect();
        let limits = LIMIT_NAMES.contains(&name);
        let (mut f, mut k) = self.postfix(Factor::plain(upright), j, end, true, true, limits);
        let applied = self.at(k, end) == Some('\u{2061}');
        let spaced = self.at(k, end) == Some(' ');
        if applied || spaced {
            k += 1;
        }
        let body = if self.starts_operand(k, end) {
            let (arg, n) = self.operand(k, end);
            k = n;
            unflatten(arg.items)
        } else if applied || (self.space_end && k >= end) {
            Seq::default()
        } else {
            return None;
        };
        let fname = unflatten(std::mem::take(&mut f.items));
        Some((Factor::node(node(NodeKind::Func, vec![fname, body])), k))
    }
}

/// Attache la base qui suit à un préscript vide (`(_2^4)He`).
fn attach_prescript_bases(t: Vec<Tok>) -> Vec<Tok> {
    let mut out: Vec<Tok> = Vec::with_capacity(t.len());
    for tok in t {
        if let Some(Tok::N(n)) = out.last_mut()
            && n.kind == NodeKind::Pre
            && matches!(&tok, Tok::C(c, _) if c.is_alphabetic())
        {
            let mut base = flatten(&n.args[2]);
            base.push(tok);
            n.args[2] = unflatten(base);
            continue;
        }
        out.push(tok);
    }
    out
}

/// Négation par `/` : `/=` donne `≠`.
pub(crate) const NEGATIONS: [(char, char); 17] = [
    ('=', '≠'),
    ('<', '≮'),
    ('>', '≯'),
    ('∈', '∉'),
    ('∋', '∌'),
    ('≤', '≰'),
    ('≥', '≱'),
    ('≡', '≢'),
    ('∼', '≁'),
    ('≃', '≄'),
    ('≅', '≇'),
    ('≈', '≉'),
    ('⊂', '⊄'),
    ('⊃', '⊅'),
    ('⊆', '⊈'),
    ('⊇', '⊉'),
    ('∃', '∄'),
];

/// Remplace `/` suivi d'une relation, à la position `i` de la relation.
pub(crate) fn negate(t: &mut Vec<Tok>, i: usize) -> Option<char> {
    let r = t.get(i)?.ch()?;
    let &(_, neg) = NEGATIONS.iter().find(|n| n.0 == r)?;
    if i == 0 || t[i - 1].ch() != Some('/') {
        return None;
    }
    let Tok::C(_, marks) = &t[i] else { return None };
    let marks = marks.clone();
    t.splice(i - 1..=i, [Tok::C(neg, marks)]);
    Some(neg)
}

pub(crate) fn parse_tokens(t: &[Tok], space_end: bool) -> Vec<Tok> {
    let mut t = t.to_vec();
    let mut i = 1;
    while i < t.len() {
        if negate(&mut t, i).is_none() {
            i += 1;
        }
    }
    attach_prescript_bases(Parser::new(&t, space_end).run())
}

/// Texte linéaire vers arbre, comme « Professionnel » dans Word : la correction automatique n'est
/// pas appliquée.
pub fn parse_linear(linear: &str) -> Seq {
    let t = flatten(&Seq::text(&linear.replace(['\n', '\r'], " ")));
    unflatten(parse_tokens(&t, false))
}

/// Construit tout ce qui est encore linéaire dans une équation.
pub(crate) fn build_up(seq: &mut Seq) {
    let mut t = flatten(seq);
    for tok in &mut t {
        if let Tok::N(n) = tok {
            let skip = usize::from(n.kind == NodeKind::Func);
            for a in n.args.iter_mut().skip(skip) {
                build_up(a);
            }
        }
    }
    *seq = unflatten(parse_tokens(&t, false));
}
