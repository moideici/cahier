//! Saisie au fil de la frappe : correction automatique, puis construction à l'espace ou à
//! l'opérateur, comme dans Word.

use cahier_core::{MathNode, MathPos, MathStep, NodeKind, Seq};

use crate::parse::{OPERATORS, negate, parse_tokens};
use crate::structure;
use crate::tables::{autocorrect, extensions, replacement};
use crate::token::{Marks, Tok, chr, flag, flatten, unflatten};

/// Après ces signes, un opérateur est un signe de l'argument (`x^-1`) : on ne construit pas.
const PENDING: &str = "^_/⁄∕¦√∛∜&@▒⒞┬┴#\\([{⟨〖├-+−±∓";

/// Applique à la séquence du curseur ce que Word fait après la frappe de `typed`.
pub(crate) fn after_insert(root: &mut Seq, at: &MathPos, typed: &str) -> Option<MathPos> {
    let mut chars = typed.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    match c {
        '\n' => return structure::enter(root, at),
        '\t' => {
            let mut p = at.clone();
            let seq = p.seq_mut(root)?;
            let from = p.offset.checked_sub(1)?;
            seq.remove(from, p.offset);
            p.offset = from;
            return Some(structure::tab(root, &p, false).unwrap_or(p));
        }
        '&' | '@' => {
            if let Some(p) = structure::grow(root, at, c) {
                return Some(p);
            }
        }
        _ => {}
    }

    let mut t = flatten(at.seq(root)?);
    let mut caret = at.offset;
    if caret == 0 || caret > t.len() {
        return None;
    }
    // Entre guillemets, tout reste tel quel.
    let quotes = t[..caret].iter().filter(|x| x.ch() == Some('"')).count();
    if quotes % 2 == 1 {
        return None;
    }

    let mut changed = shed_marks(&mut t, caret - 1);
    let mut trigger = Some(c);
    // `||u||` : deux barres font le signe de la norme.
    if c == '|' && caret >= 2 && t[caret - 2].ch() == Some('|') {
        let opens = caret == 2
            || t[caret - 3]
                .ch()
                .is_some_and(|p| p == ' ' || OPERATORS.contains(p) || "([{^_/".contains(p));
        if opens || t[..caret - 2].iter().any(|x| x.ch() == Some('‖')) {
            let marks = marks_of(&t[caret - 2]);
            t.splice(caret - 2..caret, [Tok::C('‖', marks)]);
            caret -= 1;
            changed = true;
        }
    }
    // L'antislash du nom suivant délimite aussi : `\sqrt\Delta`.
    if !c.is_alphanumeric() {
        if let Some((start, value)) = named(&t, caret) {
            let marks = marks_of(&t[start]);
            // L'espace qui déclenche le remplacement est absorbée.
            let end = if c == ' ' { caret } else { caret - 1 };
            let new: Vec<Tok> = value.chars().map(|c| chr(c, marks.clone())).collect();
            let n = new.len();
            t.splice(start..end, new);
            caret = start + n + usize::from(c != ' ');
            changed = true;
            if c == ' ' {
                // Un opérateur ainsi obtenu construit ce qui le précède.
                trigger = value.chars().next().filter(|v| is_operator(*v) && n == 1);
            }
        } else if let Some((len, value)) =
            punctuation_name(&t, caret).or_else(|| braced_name(&t, caret))
        {
            let marks = marks_of(&t[caret - len]);
            let new: Vec<Tok> = value.chars().map(|c| chr(c, marks.clone())).collect();
            let n = new.len();
            t.splice(caret - len..caret, new);
            caret = caret - len + n;
            changed = true;
            trigger = None;
        }
    }
    if let Some((len, value)) = symbol(&t, caret) {
        let marks = marks_of(&t[caret - len]);
        t.splice(caret - len..caret, [Tok::C(value, marks)]);
        caret = caret - len + 1;
        trigger = Some(value);
        changed = true;
    }
    if let Some(i) = caret.checked_sub(1)
        && let Some(neg) = negate(&mut t, i)
    {
        caret -= 1;
        trigger = Some(neg);
        changed = true;
    }

    // Une relation, ou la parenthèse fermante d'un groupe ouvert dehors, quitte l'argument.
    let mut at = at.clone();
    if let Some(c) = trigger {
        while let Some((parent, outer, pos)) = escape(root, &at, &t, caret, c) {
            *at.seq_mut(root)? = unflatten(t);
            (at, t, caret) = (parent, outer, pos);
            changed = true;
        }
        *at.seq_mut(root)? = unflatten(t.iter().cloned());
    }
    let at = &at;

    if let Some(c) = trigger.filter(|c| *c == ' ' || is_operator(*c))
        && let Some(done) = build(&mut t, caret, c, at, root)
    {
        return Some(done);
    }
    if !changed {
        return None;
    }
    *at.seq_mut(root)? = unflatten(t);
    Some(MathPos {
        path: at.path.clone(),
        offset: caret,
    })
}

/// Le caractère tapé ne continue ni le `ℝ`, ni le texte normal, ni la barre littérale qui le
/// précèdent (`cahier-core` lui en donne les marques).
fn shed_marks(t: &mut [Tok], i: usize) -> bool {
    let inside_normal = matches!(t.get(i + 1), Some(Tok::C(_, m)) if flag(m, "nor"));
    let Some(Tok::C(_, m)) = t.get_mut(i) else {
        return false;
    };
    let before = m.len();
    m.remove("scr");
    m.remove("lit");
    if !inside_normal {
        m.remove("nor");
    }
    if m.get("sty").and_then(|v| v.as_str()) == Some("p") {
        m.remove("sty");
    }
    m.len() != before
}

const RELATIONS: &str = "=<>≤≥≠≈≡≅∼≃≪≫→⇒⇔↦∈∉⊂";

/// Le signe tapé à `caret - 1` sort-il de l'argument ? Rend la séquence parente, son contenu et le
/// nouveau curseur ; l'argument quitté reste construit, dans `root`.
fn escape(
    root: &mut Seq,
    at: &MathPos,
    t: &[Tok],
    caret: usize,
    c: char,
) -> Option<(MathPos, Vec<Tok>, usize)> {
    let step = *at.path.last()?;
    let closer = ")]}⟩⌋⌉".contains(c);
    let i = caret.checked_sub(1)?;
    if !(closer || RELATIONS.contains(c)) || t[i].ch() != Some(c) || region_start(t, i) != 0 {
        return None;
    }
    let parent = MathPos {
        path: at.path[..at.path.len() - 1].to_vec(),
        offset: step.at + 1,
    };
    let seq = parent.seq(root)?;
    let exits = matches!(
        (seq.node_at(step.at)?.kind, step.arg),
        (NodeKind::Func, 1) | (NodeKind::Nary, 2) | (NodeKind::Radical, 1)
    );
    let mut outer = flatten(seq);
    if !exits || (closer && region_start(&outer, step.at) == 0) {
        return None;
    }
    let mut kept = parse_tokens(&t[..i], false);
    kept.extend_from_slice(&t[caret..]);
    *at.seq_mut(root)? = unflatten(kept);
    outer = flatten(parent.seq(root)?);
    outer.insert(step.at + 1, t[i].clone());
    *parent.seq_mut(root)? = unflatten(outer.iter().cloned());
    Some((parent, outer, step.at + 2))
}

fn is_operator(c: char) -> bool {
    c != '∣' && c != '│' && (OPERATORS.contains(c) || c == ')')
}

fn marks_of(t: &Tok) -> Marks {
    match t {
        Tok::C(_, m) => m.clone(),
        _ => Marks::new(),
    }
}

/// `\nom` juste avant le délimiteur tapé.
fn named(t: &[Tok], caret: usize) -> Option<(usize, &'static str)> {
    let end = caret.checked_sub(1)?;
    let mut start = end;
    while start > 0 && t[start - 1].ch().is_some_and(char::is_alphanumeric) {
        start -= 1;
    }
    if start == end || start == 0 || t[start - 1].ch() != Some('\\') {
        return None;
    }
    start -= 1;
    let name: String = t[start..end].iter().filter_map(Tok::ch).collect();
    // `\mathscr{` commence un nom plus long : on attend l'accolade fermante.
    if t[end].ch() == Some('{') {
        let longer = format!("{name}{{");
        if autocorrect().keys().any(|k| k.starts_with(&longer)) {
            return None;
        }
    }
    replacement(&name).map(|v| (start, v))
}

/// `\{`, `\}`, `\'`… : remplacés dès que tapés.
fn punctuation_name(t: &[Tok], caret: usize) -> Option<(usize, &'static str)> {
    let from = caret.checked_sub(2)?;
    let name: String = t[from..caret].iter().filter_map(Tok::ch).collect();
    let mut c = name.chars();
    let (a, b) = (c.next()?, c.next()?);
    if a != '\\' || b.is_alphanumeric() || b == ' ' {
        return None;
    }
    replacement(&name).map(|v| (2, v))
}

/// `\mathbb{R}`, `\mathscr{F}` : remplacés à l'accolade fermante.
fn braced_name(t: &[Tok], caret: usize) -> Option<(usize, &'static str)> {
    if t.get(caret.checked_sub(1)?)?.ch() != Some('}') {
        return None;
    }
    let from = t[..caret].iter().rposition(|x| x.ch() == Some('\\'))?;
    let name: String = t[from..caret].iter().filter_map(Tok::ch).collect();
    (name.chars().count() == caret - from)
        .then(|| replacement(&name))
        .flatten()
        .map(|v| (caret - from, v))
}

/// `->`, `<=`, `+-`… : les entrées sans antislash.
fn symbol(t: &[Tok], caret: usize) -> Option<(usize, char)> {
    debug_assert!(extensions().iter().all(|(n, _)| n.starts_with('\\')));
    (2..=3).rev().find_map(|len| {
        let from = caret.checked_sub(len)?;
        let s: String = t[from..caret].iter().filter_map(Tok::ch).collect();
        if s.chars().count() != len || s.starts_with('\\') {
            return None;
        }
        let v = autocorrect().get(&s)?;
        v.chars().next().map(|c| (len, c))
    })
}

/// Début de ce qui peut se construire : après le dernier ouvrant resté ouvert.
fn region_start(t: &[Tok], end: usize) -> usize {
    let mut depth = 0usize;
    for i in (0..end).rev() {
        match t[i].ch() {
            Some(')' | ']' | '}' | '⟩' | '〉' | '⌋' | '⌉' | '〗' | '┤') => depth += 1,
            Some('(' | '[' | '{' | '⟨' | '〈' | '⌊' | '⌈' | '〖' | '├') => {
                if depth == 0 {
                    return i + 1;
                }
                depth -= 1;
            }
            Some('&' | '@') if depth == 0 => return i + 1,
            _ => {}
        }
    }
    0
}

/// Construit ce qui précède le signe tapé à `caret - 1`. Rend le curseur si l'équation change.
fn build(t: &mut Vec<Tok>, caret: usize, c: char, at: &MathPos, root: &mut Seq) -> Option<MathPos> {
    let space = c == ' ';
    let end = caret - 1;
    let start = region_start(t, end);
    if !space {
        let before = end.checked_sub(1).and_then(|i| t[i].ch());
        if end <= start || before.is_some_and(|p| PENDING.contains(p)) {
            return None;
        }
        // `3,5` : la virgule d'un nombre ne construit rien.
        if c == ',' && before.is_some_and(|p| p.is_ascii_digit()) || matches!(c, '.' | ')') {
            return None;
        }
    }
    let region = t[start..end].to_vec();
    let parsed = parse_tokens(&region, space);
    if parsed == region {
        return space.then(|| leave(t, caret, at, root)).flatten();
    }
    // Une structure vide de la frappe en attente reçoit le curseur.
    let slot = space.then(|| empty_slot(&parsed, &region)).flatten();
    let after = start + parsed.len();
    let mut out: Vec<Tok> = t[..start].to_vec();
    out.extend(parsed);
    out.extend_from_slice(&t[if space { caret } else { end }..]);
    *at.seq_mut(root)? = unflatten(out);
    let mut p = MathPos {
        path: at.path.clone(),
        offset: after + usize::from(!space),
    };
    if let Some((i, steps)) = slot {
        let mut steps = steps.into_iter();
        let first: MathStep = steps.next()?;
        p.path.push(MathStep {
            at: start + i,
            arg: first.arg,
        });
        p.path.extend(steps);
        p.offset = 0;
    }
    Some(p)
}

/// Première case vide d'une structure qui vient d'être construite : index dans `parsed`, chemin.
fn empty_slot(parsed: &[Tok], before: &[Tok]) -> Option<(usize, Vec<MathStep>)> {
    parsed.iter().enumerate().find_map(|(i, x)| match x {
        Tok::N(n) if !before.contains(x) => first_empty(n, i).map(|p| (i, p)),
        _ => None,
    })
}

pub(crate) fn first_empty(n: &MathNode, at: usize) -> Option<Vec<MathStep>> {
    // La base vide d'un préscript ou d'un indice n'attend rien.
    (0..n.args.len())
        .filter(|&a| n.arg_visible(a))
        .find_map(|a| {
            let step = MathStep { at, arg: a };
            if n.args[a].is_empty() {
                return Some(vec![step]);
            }
            for (o, tok) in flatten(&n.args[a]).into_iter().enumerate() {
                if let Tok::N(m) = &tok
                    && let Some(mut p) = first_empty(m, o)
                {
                    p.insert(0, step);
                    return Some(p);
                }
            }
            None
        })
}

/// Espace sans rien à construire, à la fin de l'argument d'une fonction, d'un grand opérateur ou
/// d'une racine : on en sort.
fn leave(t: &mut Vec<Tok>, caret: usize, at: &MathPos, root: &mut Seq) -> Option<MathPos> {
    let step = *at.path.last()?;
    if caret != t.len() || matches!(&t[caret - 1], Tok::C(_, m) if flag(m, "nor")) {
        return None;
    }
    let parent = MathPos {
        path: at.path[..at.path.len() - 1].to_vec(),
        offset: step.at + 1,
    };
    let kind = parent.seq(root)?.node_at(step.at)?.kind;
    let exits = matches!(
        (kind, step.arg),
        (NodeKind::Func, 1) | (NodeKind::Nary, 2) | (NodeKind::Radical, 1)
    );
    if !exits {
        return None;
    }
    t.truncate(caret - 1);
    let empty = t.is_empty();
    *at.seq_mut(root)? = unflatten(t.drain(..));
    Some(if empty {
        MathPos {
            path: at.path.clone(),
            offset: 0,
        }
    } else {
        parent
    })
}
