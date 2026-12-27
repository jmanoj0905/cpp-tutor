use super::containers::GCell;
use crate::model::{Cell, CellRange, Kind, VisualMemory};
use std::collections::HashSet;

const GRAPH: &[&str] = &[
    "adj",
    "adjacency",
    "adjlist",
    "graph",
    "graphs",
    "digraph",
    "edge",
    "edges",
    "edgelist",
    "indegree",
    "outdegree",
    "degree",
    "topo",
    "topological",
    "topsort",
    "neighbor",
    "neighbors",
    "neighbour",
    "neighbours",
    "nbr",
    "nbrs",
    "vertex",
    "vertices",
];
const GRID: &[&str] = &[
    "grid", "board", "maze", "island", "islands", "rooms", "image",
];
const GROUPS: [&[&str]; 4] = [
    &["queue", "deque", "pq", "frontier"],
    &["visited", "visit", "vis", "seen", "explored"],
    &[
        "dirs",
        "dir",
        "direction",
        "directions",
        "dx",
        "dy",
        "dr",
        "dc",
        "delta",
        "deltas",
        "moves",
    ],
    &[
        "bfs",
        "dfs",
        "flood",
        "floodfill",
        "traversal",
        "traverse",
        "relax",
    ],
];
fn split_ident(s: &str, out: &mut HashSet<String>) {
    let chars: Vec<char> = s.chars().collect();
    let mut start = 0;
    for i in 1..chars.len() {
        let boundary = chars[i] == '_'
            || chars[i - 1].is_ascii_lowercase() && chars[i].is_ascii_uppercase()
            || chars[i - 1].is_ascii_uppercase()
                && chars[i].is_ascii_uppercase()
                && i + 1 < chars.len()
                && chars[i + 1].is_ascii_lowercase();
        if boundary {
            if start < i {
                out.insert(chars[start..i].iter().collect::<String>().to_lowercase());
            }
            start = i + usize::from(chars[i] == '_');
        }
    }
    if start < chars.len() {
        out.insert(chars[start..].iter().collect::<String>().to_lowercase());
    }
}
pub(super) fn code_words(src: &str) -> HashSet<String> {
    let mut clean = String::with_capacity(src.len());
    let b = src.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if i + 1 < b.len() && b[i] == b'/' && b[i + 1] == b'/' {
            while i < b.len() && b[i] != b'\n' {
                i += 1
            }
            clean.push(' ');
            continue;
        }
        if i + 1 < b.len() && b[i] == b'/' && b[i + 1] == b'*' {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1
            }
            i = (i + 2).min(b.len());
            clean.push(' ');
            continue;
        }
        if b[i] == b'"' || b[i] == b'\'' {
            let q = b[i];
            i += 1;
            while i < b.len() {
                if b[i] == b'\\' {
                    i = (i + 2).min(b.len());
                    continue;
                }
                if b[i] == q {
                    i += 1;
                    break;
                }
                i += 1
            }
            clean.push(' ');
            continue;
        }
        clean.push(b[i] as char);
        i += 1;
    }
    let mut words = HashSet::new();
    let cs: Vec<char> = clean.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if cs[i].is_ascii_alphabetic() || cs[i] == '_' {
            let st = i;
            i += 1;
            while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                i += 1
            }
            split_ident(&cs[st..i].iter().collect::<String>(), &mut words)
        } else {
            i += 1
        }
    }
    words
}
/// Whether they are about a grid: by its name, or by the steps between its
/// cells.
pub(super) fn has_grid_code(words: &HashSet<String>) -> bool {
    let has = |list: &[&str]| list.iter().any(|w| words.contains(*w));
    has(GRID) || has(GROUPS[2])
}
pub fn has_graph_code(src: &str) -> bool {
    let w = code_words(src);
    if GRAPH.iter().any(|x| w.contains(*x)) {
        return true;
    }
    let n = GROUPS
        .iter()
        .filter(|g| g.iter().any(|x| w.contains(*x)))
        .count();
    n >= 2 || n >= 1 && GRID.iter().any(|x| w.contains(*x))
}

pub fn is_char_matrix(c: &GCell) -> bool {
    [&c.ty, &c.element_type]
        .into_iter()
        .flatten()
        .any(|s| s.to_lowercase().contains("char"))
}
pub fn is_binary_square(rows: &[Vec<String>]) -> bool {
    !rows.is_empty()
        && rows.len() == rows[0].len()
        && rows
            .iter()
            .all(|r| r.len() == rows.len() && r.iter().all(|v| v == "0" || v == "1"))
}
pub fn is_adjacency_matrix(rows: &[Vec<String>]) -> bool {
    !rows.is_empty()
        && rows.len() == rows[0].len()
        && rows
            .iter()
            .all(|r| r.len() == rows.len() && r.iter().all(|v| v.parse::<i64>().is_ok()))
        && (is_binary_square(rows)
            || rows.iter().enumerate().all(|(i, r)| r[i] == "0")
            || rows
                .iter()
                .flatten()
                .any(|x| x.parse::<usize>().is_ok_and(|i| i >= rows.len())))
}
pub fn read_matrix(c: &GCell) -> Option<Vec<Vec<String>>> {
    if !matches!(c.kind, Kind::Container | Kind::Array) || c.children.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for row in &c.children {
        if !matches!(row.kind, Kind::Container | Kind::Array)
            || matches!(row.container_kind.as_deref(), Some("pair" | "tuple"))
            || row.children.iter().any(|x| x.kind != Kind::Scalar)
        {
            return None;
        }
        out.push(row.children.iter().map(|x| x.value.clone()).collect())
    }
    Some(out)
}
pub fn read_weighted_adj_list(c: &GCell) -> Option<Vec<Vec<(i64, i64)>>> {
    if !matches!(c.kind, Kind::Container | Kind::Array) || c.children.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for row in &c.children {
        if !matches!(row.kind, Kind::Container | Kind::Array) {
            return None;
        }
        let mut v = Vec::new();
        for pair in &row.children {
            if pair.children.len() != 2
                || pair
                    .children
                    .iter()
                    .any(|x| x.kind != Kind::Scalar || x.value.parse::<i64>().is_err())
            {
                return None;
            }
            v.push((
                pair.children[0].value.parse().ok()?,
                pair.children[1].value.parse().ok()?,
            ))
        }
        out.push(v)
    }
    Some(out)
}
pub fn read_edge_list(c: &GCell) -> Option<Vec<(i64, i64, Option<i64>)>> {
    if !matches!(c.kind, Kind::Container | Kind::Array) || c.children.is_empty() {
        return None;
    }
    let outer = c.container_kind.as_deref().unwrap_or("").to_lowercase();
    if !outer.is_empty() && !matches!(outer.as_str(), "vector" | "array") {
        return None;
    }
    let mut out = Vec::new();
    for row in &c.children {
        let kind = row.container_kind.as_deref().unwrap_or("");
        let int = |c: &GCell| {
            if c.kind == Kind::Scalar {
                c.value.parse::<i64>().ok()
            } else {
                None
            }
        };
        let (u, v, w) = match row.children.as_slice() {
            [w, p]
                if kind == "pair"
                    && p.container_kind.as_deref() == Some("pair")
                    && p.children.len() == 2 =>
            {
                (int(&p.children[0])?, int(&p.children[1])?, Some(int(w)?))
            }
            [u, v] => (int(u)?, int(v)?, None),
            [u, v, w] => (int(u)?, int(v)?, Some(int(w)?)),
            _ => return None,
        };
        if u < 0 || v < 0 {
            return None;
        }
        out.push((u, v, w));
    }
    edge_list_name(
        &c.name,
        c.children.iter().map(|r| r.container_kind.as_deref()),
    )
    .then_some(out)
}
/// Whether a list of pairs or triples is meant as edges, by its name and its
/// rows' kinds.
fn edge_list_name<'a>(name: &str, mut rows: impl Iterator<Item = Option<&'a str>>) -> bool {
    let name = name.to_lowercase();
    let plain = rows.any(|r| !matches!(r, Some("pair" | "tuple" | "array")));
    let edge = name == "e"
        || ["edge", "times", "prerequisites"]
            .iter()
            .any(|w| name.contains(w));
    let movement = ["dir", "delta", "move", "offset", "step"]
        .iter()
        .any(|w| name.contains(w));
    !(plain && !edge || !plain && movement)
}
/// The runs of numbers that make `c` an edge list ([`read_edge_list`]) once
/// all of them are integers from 0 up. `None` when it cannot be one.
pub(super) fn edge_rows(m: &VisualMemory, c: &Cell) -> Option<Vec<CellRange>> {
    let a = &m.cells;
    let kind = |c: &Cell| c.container_kind.map(|k| a.get(k));
    let kids = |c: &Cell| c.children.unwrap_or_default();
    let rows = a.cells(kids(c));
    if !matches!(c.kind, Kind::Container | Kind::Array) || rows.is_empty() {
        return None;
    }
    if !matches!(
        kind(c).unwrap_or("").to_lowercase().as_str(),
        "" | "vector" | "array"
    ) || !edge_list_name(a.get(c.name), rows.iter().map(kind))
    {
        return None;
    }
    let numbers = |r: CellRange| a.cells(r).iter().all(|c| c.kind == Kind::Scalar);
    let mut out = Vec::new();
    for row in rows {
        let r = kids(row);
        match a.cells(r) {
            [_, p] if kind(row) == Some("pair") && kind(p) == Some("pair") && kids(p).len == 2 => {
                out.push(CellRange {
                    start: r.start,
                    len: 1,
                });
                out.push(kids(p));
            }
            [_, _] | [_, _, _] => out.push(r),
            _ => return None,
        }
    }
    out.iter().all(|r| numbers(*r)).then_some(out)
}
