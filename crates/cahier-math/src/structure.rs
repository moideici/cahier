//! Gestes propres aux structures : Entrée, Tab, `&`, `@` et la déconstruction au Retour arrière.

use cahier_core::{MathNode, MathPos, MathStep, NodeKind, Seq};

use crate::token::{Tok, flatten, unflatten};

/// Le nœud qui contient la position, à la profondeur `depth` du chemin.
fn node_above<'a>(root: &'a Seq, p: &MathPos, depth: usize) -> Option<&'a MathNode> {
    let parent = MathPos {
        path: p.path[..depth].to_vec(),
        offset: 0,
    };
    parent.seq(root)?.node_at(p.path.get(depth)?.at)
}

fn node_above_mut<'a>(root: &'a mut Seq, p: &MathPos, depth: usize) -> Option<&'a mut MathNode> {
    let parent = MathPos {
        path: p.path[..depth].to_vec(),
        offset: 0,
    };
    let at = p.path.get(depth)?.at;
    parent.seq_mut(root)?.node_at_mut(at)
}

/// La matrice ou le système le plus proche.
fn table_depth(root: &Seq, p: &MathPos) -> Option<usize> {
    (0..p.path.len()).rev().find(|&d| {
        node_above(root, p, d)
            .is_some_and(|n| matches!(n.kind, NodeKind::Matrix | NodeKind::EqArray))
    })
}

fn in_arg(path: &[MathStep], depth: usize, arg: usize, offset: usize) -> MathPos {
    let mut path = path[..=depth].to_vec();
    path[depth].arg = arg;
    MathPos { path, offset }
}

/// Entrée : une ligne de plus dans un système ou une matrice. `None` : hors de tout tableau.
pub(crate) fn enter(root: &mut Seq, p: &MathPos) -> Option<MathPos> {
    let d = table_depth(root, p)?;
    let arg = p.path[d].arg;
    // Dans un système, ce qui suit le curseur passe à la ligne.
    let direct = d + 1 == p.path.len();
    let n = node_above_mut(root, p, d)?;
    let new = if n.kind == NodeKind::EqArray {
        let tail = if direct {
            let len = n.args[arg].len();
            Seq(n.args[arg].remove(p.offset, len))
        } else {
            Seq::default()
        };
        n.args.insert(arg + 1, tail);
        arg + 1
    } else {
        let cols = n.cols.max(1);
        let row = arg / cols;
        let at = (row + 1) * cols;
        n.args.splice(at..at, vec![Seq::default(); cols]);
        at + arg % cols
    };
    Some(in_arg(&p.path, d, new, 0))
}

/// `&` et `@` tapés dans une matrice ou un système déjà construit.
pub(crate) fn grow(root: &mut Seq, p: &MathPos, c: char) -> Option<MathPos> {
    let d = p.path.len().checked_sub(1)?;
    let kind = node_above(root, p, d)?.kind;
    // Dans un système, `&` reste un point d'alignement.
    if !(kind == NodeKind::Matrix || (kind == NodeKind::EqArray && c == '@')) {
        return None;
    }
    let arg = p.path[d].arg;
    let from = p.offset.checked_sub(1)?;
    p.seq_mut(root)?.remove(from, p.offset);
    let mut at = p.clone();
    at.offset = from;
    if c == '@' {
        return enter(root, &at).map(|mut q| {
            // `@` ouvre la ligne à sa première case.
            if let Some(n) = node_above(root, &q, d)
                && n.kind == NodeKind::Matrix
            {
                q.path[d].arg -= q.path[d].arg % n.cols.max(1);
            }
            q
        });
    }
    let n = node_above_mut(root, p, d)?;
    let cols = n.cols.max(1);
    let (row, col) = (arg / cols, arg % cols);
    let rows = n.args.len() / cols;
    // La colonne suivante existe déjà et attend : on y va.
    if col + 1 < cols && n.args[arg + 1].is_empty() {
        return Some(in_arg(&at.path, d, arg + 1, 0));
    }
    for r in (0..rows).rev() {
        n.args.insert(r * cols + col + 1, Seq::default());
    }
    n.cols = cols + 1;
    Some(in_arg(&at.path, d, row * (cols + 1) + col + 1, 0))
}

/// Tab : case suivante d'une matrice ou d'un système (une ligne de plus à la fin), sinon argument
/// suivant de la structure, puis sortie. Maj+Tab remonte.
pub(crate) fn tab(root: &mut Seq, p: &MathPos, back: bool) -> Option<MathPos> {
    let d = table_depth(root, p).or_else(|| p.path.len().checked_sub(1))?;
    let arg = p.path[d].arg;
    let n = node_above(root, p, d)?;
    let table = matches!(n.kind, NodeKind::Matrix | NodeKind::EqArray);
    let next = if back {
        (0..arg).rev().find(|&a| n.arg_visible(a))
    } else {
        (arg + 1..n.args.len()).find(|&a| n.arg_visible(a))
    };
    if let Some(a) = next {
        let len = n.args[a].len();
        return Some(in_arg(&p.path, d, a, len));
    }
    if table && !back {
        let cols = n.cols.max(1);
        let count = n.args.len();
        let n = node_above_mut(root, p, d)?;
        n.args.extend(vec![Seq::default(); cols]);
        return Some(in_arg(&p.path, d, count, 0));
    }
    let at = p.path[d].at;
    Some(MathPos {
        path: p.path[..d].to_vec(),
        offset: at + usize::from(!back),
    })
}

/// Retour arrière au début d'un argument, ou Suppr à la fin : la structure se défait quand
/// l'argument est vide. `None` : le comportement de `cahier-core` convient.
pub(crate) fn deconstruct(root: &mut Seq, p: &MathPos, forward: bool) -> Option<MathPos> {
    let d = p.path.len().checked_sub(1)?;
    let arg = p.path[d].arg;
    let here = p.seq(root)?;
    if p.offset != if forward { here.len() } else { 0 } {
        return None;
    }
    let empty = here.is_empty();
    let n = node_above(root, p, d)?.clone();
    if n.args.iter().all(Seq::is_empty) {
        return None;
    }
    use NodeKind::*;
    if !empty {
        // Deux lignes d'un système se rejoignent.
        if n.kind == EqArray {
            let (a, b) = if forward {
                (arg, arg + 1)
            } else {
                (arg.checked_sub(1)?, arg)
            };
            if b >= n.args.len() {
                return None;
            }
            let len = n.args[a].len();
            let node = node_above_mut(root, p, d)?;
            let tail = node.args.remove(b);
            node.args[a].insert(len, tail.0);
            return Some(in_arg(&p.path, d, a, len));
        }
        // Sinon le curseur passe à l'argument voisin.
        let next = if forward {
            (arg + 1..n.args.len()).find(|&a| n.arg_visible(a))
        } else {
            (0..arg).rev().find(|&a| n.arg_visible(a))
        }?;
        let offset = if forward { 0 } else { n.args[next].len() };
        return Some(in_arg(&p.path, d, next, offset));
    }
    match (n.kind, arg) {
        (Fraction, _) => unwrap(root, p, d, &n.args[1 - arg]),
        (Sup | Sub, _) => unwrap(root, p, d, &n.args[1 - arg]),
        (Func, 1) => unwrap(root, p, d, &n.args[0]),
        (SubSup, 1 | 2) => {
            let node = node_above_mut(root, p, d)?;
            node.kind = if arg == 1 { Sup } else { Sub };
            node.args.remove(arg);
            let len = node.args[0].len();
            Some(in_arg(&p.path, d, 0, len))
        }
        (Nary, 0 | 1) => {
            let node = node_above_mut(root, p, d)?;
            let key = if arg == 0 { "subHide" } else { "supHide" };
            node.props.insert(key.into(), true.into());
            Some(in_arg(&p.path, d, 2, 0))
        }
        (Radical, 0) => {
            let node = node_above_mut(root, p, d)?;
            node.props.insert("degHide".into(), true.into());
            Some(in_arg(&p.path, d, 1, 0))
        }
        (EqArray, _) if n.args.len() > 1 => {
            let node = node_above_mut(root, p, d)?;
            node.args.remove(arg);
            let a = arg.saturating_sub(1);
            let len = node.args[a].len();
            Some(in_arg(&p.path, d, a, len))
        }
        (Delimiter, _) if n.args.len() > 1 => {
            let node = node_above_mut(root, p, d)?;
            node.args.remove(arg);
            let a = arg.saturating_sub(1);
            let len = node.args[a].len();
            Some(in_arg(&p.path, d, a, len))
        }
        (Matrix, _) => {
            let cols = n.cols.max(1);
            let rows = n.args.len() / cols;
            let (row, col) = (arg / cols, arg % cols);
            let node = node_above_mut(root, p, d)?;
            let row_empty = (0..cols).all(|c| node.args[row * cols + c].is_empty());
            let col_empty = (0..rows).all(|r| node.args[r * cols + col].is_empty());
            let a = if row_empty && rows > 1 {
                node.args.drain(row * cols..(row + 1) * cols);
                (row * cols + col).saturating_sub(cols)
            } else if col_empty && cols > 1 {
                for r in (0..rows).rev() {
                    node.args.remove(r * cols + col);
                }
                node.cols = cols - 1;
                row * (cols - 1) + col.saturating_sub(1)
            } else {
                arg.checked_sub(1)?
            };
            let len = node.args[a].len();
            Some(in_arg(&p.path, d, a, len))
        }
        _ => None,
    }
}

/// Remplace la structure par ce qui lui reste.
fn unwrap(root: &mut Seq, p: &MathPos, d: usize, rest: &Seq) -> Option<MathPos> {
    let at = p.path[d].at;
    let mut parent = MathPos {
        path: p.path[..d].to_vec(),
        offset: at,
    };
    let seq = parent.seq_mut(root)?;
    let mut t: Vec<Tok> = flatten(seq);
    let kept = flatten(rest);
    parent.offset = at + kept.len();
    t.splice(at..at + 1, kept);
    *seq = unflatten(t);
    Some(parent)
}
