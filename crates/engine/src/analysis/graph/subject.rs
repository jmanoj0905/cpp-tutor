//! What the Graph tab is about, chosen once for a run, and its picture.
//!
//! The site chose again at every step, so the tab went from a graph to its
//! `visited` table and back. Here a program has one subject. Before it
//! exists there is nothing to show.
use super::{
    containers::{addr, convert},
    detect::*,
    edge, edge_scene, heap_scene, int_matrix_scene, node, read_heap, weighted_scene, GCell,
    GraphKind, GraphScene,
};
use crate::analysis::{
    indices::{marks, Marks},
    shapes::{ShapeKind, ShapeModel, ShapeNode},
    Stop,
};
use crate::model::{Cell, CellArena, Kind, PointerState, VisualMemory};
use crate::Session;
use std::collections::{HashMap, HashSet};

/// How a variable is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Read {
    Weighted,
    /// Rows of neighbours.
    Lists,
    /// A row and a column for each node.
    Adjacency,
    Edges,
    Grid,
    Heap,
    /// An array that the program walks as a binary tree.
    ArrayHeap,
}
impl Read {
    /// Those that can be the same graph: a list of edges, and what the
    /// program makes of it.
    fn graph(self) -> bool {
        self < Read::Grid
    }
}

#[derive(Debug, Clone, Default)]
pub enum Subject {
    #[default]
    None,
    /// The confirmed lists, trees and tries.
    Linked,
    /// Objects of a type that hold any number of pointers to each other.
    Objects(String),
    /// Variables, best first; the first that is there is shown.
    Variables(Vec<Variable>),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variable {
    name: String,
    read: Read,
}

/// Steps looked at to choose, spread over the run.
const SAMPLES: usize = 48;
/// The innermost callers whose place in the graph is shown.
const CALLERS: usize = 32;
const MOST_NODES: usize = 100_000;

fn has_word(name: &str, words: &[&str]) -> bool {
    let name = name.to_lowercase();
    words.iter().any(|w| name.contains(w))
}
fn grid_name(name: &str) -> bool {
    has_word(
        name,
        &[
            "grid", "board", "maze", "image", "mat", "island", "obstacle", "room", "height",
            "land", "field", "cells",
        ],
    )
}
fn graph_name(name: &str) -> bool {
    has_word(name, &["adj", "graph", "connect", "neighb", "nbr"]) || name == "g"
}
/// What a program works out, not what it works on.
fn side_name(name: &str) -> bool {
    has_word(
        name,
        &[
            "vis", "seen", "dist", "dp", "memo", "res", "ans", "out", "parent", "path", "effort",
            "cost", "prev", "temp", "tmp", "test", "count", "cheapest", "best", "dir", "move",
            "delta", "tab", "cache", "subset", "perm", "comb",
        ],
    )
}

fn containers(m: &VisualMemory) -> Vec<GCell> {
    fn walk(m: &VisualMemory, c: &Cell, out: &mut Vec<GCell>) {
        if matches!(c.kind, Kind::Array | Kind::Container) {
            out.push(convert(m, c))
        }
        for k in m.cells.cells(c.children.unwrap_or_default()) {
            walk(m, k, out)
        }
    }
    let mut out = Vec::new();
    let frames = m.frames.iter().map(|f| f.cells);
    for r in std::iter::once(m.globals).chain(frames) {
        for c in m.cells.cells(r) {
            walk(m, c, &mut out)
        }
    }
    out
}

/// What the samples say about one variable.
#[derive(Default)]
struct Seen {
    first: usize,
    weighted: usize,
    /// A row of pairs that is no edge, or a table of them.
    not_weighted: bool,
    edges: usize,
    heap: usize,
    /// Walked from `i` to `2 * i + 1`.
    walked: bool,
    numbers: usize,
    matrix: usize,
    jagged: bool,
    chars: bool,
    /// Every row held numbers of nodes only.
    not_nodes: bool,
    not_adjacency: bool,
}
impl Seen {
    fn look(&mut self, c: &GCell) {
        if let Some(w) = read_weighted_adj_list(c).filter(|w| w.iter().any(|r| !r.is_empty())) {
            self.weighted += 1;
            let n = w.len() as i64;
            self.not_weighted |= w.iter().flatten().any(|x| !(0..n).contains(&x.0));
        }
        self.edges += usize::from(read_edge_list(c).is_some());
        self.heap += usize::from(read_heap(c).is_some());
        self.numbers += usize::from(array_heap(c).is_some());
        let Some(m) = read_matrix(c).filter(|m| m.iter().any(|r| !r.is_empty())) else {
            return;
        };
        self.chars |= is_char_matrix(c);
        let number = |v: &String| v.parse::<i64>().ok();
        if !self.chars && m.iter().flatten().any(|v| number(v).is_none()) {
            return;
        }
        self.matrix += 1;
        self.jagged |= m.iter().any(|r| r.len() != m[0].len());
        let n = m.len() as i64;
        let of_node = |v: &String| number(v).is_some_and(|v| (0..n).contains(&v));
        self.not_nodes |= !m.iter().flatten().all(of_node);
        self.not_adjacency |= !is_adjacency_matrix(&m);
    }
    /// How to read it, and how good a subject it makes (0 is best).
    fn read(&self, name: &str, code: &Code) -> Option<(usize, Read)> {
        let side = 10 * usize::from(side_name(name) && !graph_name(name) && !grid_name(name));
        let rank = |rank, read| Some((rank + side, read));
        if self.weighted > 0 && !self.not_weighted && (code.graph || code.queue) {
            return rank(0, Read::Weighted);
        }
        if self.edges > 0 && (code.graph || code.queue) {
            return rank(2, Read::Edges);
        }
        if self.walked && self.numbers > 0 {
            return Some((1, Read::ArrayHeap));
        }
        if self.matrix > 0 {
            if self.chars {
                return (!self.jagged && (code.graph || code.grid))
                    .then_some((3 + side, Read::Grid));
            }
            if !(code.graph || code.grid && grid_name(name)) {
                return None;
            }
            let nodes = !self.not_nodes;
            if graph_name(name) || self.jagged {
                return match (self.jagged || self.not_adjacency, nodes) {
                    (false, _) => rank(1, Read::Adjacency),
                    (true, true) => rank(1, Read::Lists),
                    (true, false) => None,
                };
            }
            let grid = grid_name(name) || code.grid || self.not_adjacency;
            return match grid {
                true if grid_name(name) => rank(3, Read::Grid),
                true => rank(4, Read::Grid),
                false => rank(3, Read::Adjacency),
            };
        }
        (self.heap > 0).then_some((5, Read::Heap))
    }
}
/// What the program's words say.
struct Code {
    graph: bool,
    grid: bool,
    queue: bool,
}

fn samples(s: &Session) -> impl Iterator<Item = usize> {
    let n = s.rows();
    let k = SAMPLES.min(n);
    (0..k).map(move |i| if k < 2 { 0 } else { i * (n - 1) / (k - 1) })
}
fn page(s: &Session, step: usize, arena: &mut CellArena) -> VisualMemory {
    let top = s.row(step).frames.len() - 1;
    s.memory_page(step, top.saturating_sub(CALLERS)..top, &[], arena)
}

impl Subject {
    pub fn is_none(&self) -> bool {
        matches!(self, Subject::None)
    }

    pub(crate) fn of(s: &Session) -> Subject {
        Self::of_until(s, &Stop::default()).expect("nothing stops it")
    }

    /// `None`: stopped.
    pub(crate) fn of_until(s: &Session, stop: &Stop) -> Option<Subject> {
        let linked = s.shape_info().confirmed.values();
        if linked.count() > 0 {
            return Some(Subject::Linked);
        }
        let words = code_words(s.source());
        let code = Code {
            graph: has_graph_code(s.source()),
            grid: has_grid_code(&words),
            queue: ["queue", "deque", "stack"]
                .iter()
                .any(|w| words.contains(*w)),
        };
        let mut seen: HashMap<String, Seen> = HashMap::new();
        let mut arena = CellArena::default();
        for (k, step) in samples(s).enumerate() {
            if stop.is_set() {
                return None;
            }
            let m = page(s, step, &mut arena);
            if let Some(t) = objects(&m).into_iter().map(|o| o.ty).min() {
                return Some(Subject::Objects(t));
            }
            for c in containers(&m) {
                if c.name.is_empty() || c.name.starts_with('[') || c.placeholders {
                    continue;
                }
                let of = seen.entry(c.name.clone()).or_insert_with(|| Seen {
                    first: k,
                    ..Seen::default()
                });
                of.look(&c)
            }
            let line = s.row(step).line;
            if s.indices().walks_heap(line) {
                for x in marks(s.indices(), line, &m, m.frames.len() - 1) {
                    let name = m.cells.get(m.cells.cell(x.array).name);
                    if let Some(of) = seen.get_mut(name) {
                        of.walked = true
                    }
                }
            }
            arena = m.into_arena();
        }
        let mut found: Vec<_> = seen
            .into_iter()
            .filter_map(|(name, x)| Some((x.read(&name, &code)?, x.first, name)))
            .collect();
        found.sort();
        let Some(best) = found.first().map(|f| f.0) else {
            return Some(Subject::None);
        };
        let same = |&(rank, read): &(usize, Read)| {
            (rank, read) == best || read.graph() && best.1.graph() && rank < 10
        };
        let of = found.into_iter().filter(|f| same(&f.0));
        Some(Subject::Variables(
            of.map(|((_, read), _, name)| Variable { name, read })
                .collect(),
        ))
    }
}

/// An object with pointers to others of its type.
struct Object {
    cell: u32,
    ty: String,
    address: String,
    label: String,
    /// The address each pointer holds, and its key in a map.
    to: Vec<(String, Option<String>)>,
    /// They are its children, by the name of the member.
    parent: bool,
}
fn plain(t: &str) -> &str {
    let t = t.trim();
    t.strip_prefix("struct ")
        .or_else(|| t.strip_prefix("class "))
        .unwrap_or(t)
        .trim()
}
fn objects(m: &VisualMemory) -> Vec<Object> {
    let a = &m.cells;
    let mut out = Vec::new();
    for top in m.heap.indices() {
        let mut i = top as u32;
        let c = a.cell(i);
        if let Some(r) = c.children.filter(|r| c.kind == Kind::Array && r.len == 1) {
            i = r.start
        }
        let c = a.cell(i);
        let (Kind::Struct, Some(at), Some(ty)) = (c.kind, c.address, c.ty) else {
            continue;
        };
        let own = plain(a.get(ty));
        let mut o = Object {
            cell: i,
            ty: own.to_owned(),
            address: addr(m, at),
            label: String::new(),
            to: Vec::new(),
            parent: false,
        };
        let mut holds = false;
        for member in a.cells(c.children.unwrap_or_default()) {
            let name = a.get(member.name);
            if member.kind == Kind::Scalar && o.label.is_empty() {
                o.label = a.get(member.display_value).to_owned()
            }
            if !matches!(member.kind, Kind::Container | Kind::Array) {
                continue;
            }
            // The member's type names the type of what it holds, also while
            // it is empty.
            let ty = |t: Option<crate::model::Str>| t.is_some_and(|t| points_to(a.get(t), own));
            if !ty(member.element_type) && !ty(member.ty) {
                continue;
            }
            holds = true;
            o.parent |= has_word(name, &["child", "kid", "next", "branch", "sub"]);
            for e in a.cells(member.children.unwrap_or_default()) {
                let kids = a.cells(e.children.unwrap_or_default());
                let (key, p) = match kids {
                    [k, p] => (Some(a.get(k.display_value).to_owned()), p),
                    _ => (None, e),
                };
                if let Some(t) = p.target_address {
                    if p.pointer != PointerState::Null {
                        o.to.push((addr(m, t), key))
                    }
                }
            }
        }
        if holds {
            out.push(o)
        }
    }
    out
}
/// Whether a type's text has `own *` in it, as a whole name.
fn points_to(text: &str, own: &str) -> bool {
    let name = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(own).any(|(i, _)| {
        !text[..i].ends_with(name) && text[i + own.len()..].trim_start().starts_with('*')
    })
}

fn object_scene(m: &VisualMemory, ty: &str) -> Option<(GraphScene, Vec<ShapeModel>)> {
    let all: Vec<_> = objects(m).into_iter().filter(|o| o.ty == ty).collect();
    if all.is_empty() {
        return None;
    }
    let id = |o: &Object| m.cells.get(m.cells.cell(o.cell).id).to_owned();
    let at: HashMap<&str, String> = all.iter().map(|o| (o.address.as_str(), id(o))).collect();
    let tree = all.iter().any(|o| o.parent);
    let mut g = GraphScene::empty(if tree {
        GraphKind::Tree
    } else {
        GraphKind::Adjlist
    });
    let pairs: HashSet<(&str, &str)> = all
        .iter()
        .flat_map(|o| o.to.iter().map(|t| (o.address.as_str(), t.0.as_str())))
        .collect();
    for o in &all {
        g.nodes.push(node(id(o), o.label.clone()));
        for (to, key) in &o.to {
            let Some(end) = at.get(to.as_str()) else {
                continue;
            };
            // Two that know each other share one line.
            let both = !tree && o.address != *to && pairs.contains(&(to, o.address.as_str()));
            if both && *to < o.address {
                continue;
            }
            let mut e = edge(id(o), end.clone(), !both);
            e.label = key.clone();
            g.edges.push(e)
        }
    }
    let model = ShapeModel {
        kind: ShapeKind::Tree,
        type_name: ty.to_owned(),
        nodes: all
            .iter()
            .map(|o| ShapeNode {
                id: id(o),
                address: o.address.clone(),
                label: o.label.clone(),
                payload_ids: vec![],
                terminal: false,
            })
            .collect(),
        edges: vec![],
        groups: vec![],
        detached: vec![],
    };
    Some((g, vec![model]))
}

fn array_heap(c: &GCell) -> Option<Vec<String>> {
    let kind = c.container_kind.as_deref().unwrap_or("");
    let number = |x: &GCell| x.kind == Kind::Scalar && x.value.parse::<i64>().is_ok();
    (matches!(kind, "" | "vector" | "array" | "deque") && c.children.iter().all(number))
        .then(|| c.children.iter().map(|x| x.value.clone()).collect())
        .filter(|v: &Vec<String>| !v.is_empty())
}

fn read_variable(c: &GCell, read: Read, m: &VisualMemory) -> Option<GraphScene> {
    match read {
        Read::Weighted => read_weighted_adj_list(c)
            .filter(|w| w.iter().any(|r| !r.is_empty()))
            .map(weighted_scene),
        Read::Edges => read_edge_list(c).map(|e| edge_scene(e, m, MOST_NODES)),
        Read::Heap => heap_scene(c),
        Read::ArrayHeap => array_heap(c).map(super::tree_scene),
        Read::Grid | Read::Adjacency | Read::Lists => {
            let rows = read_matrix(c).filter(|r| !r.is_empty())?;
            let square = is_adjacency_matrix(&rows);
            let wide = rows.iter().all(|r| r.len() == rows[0].len()) && !rows[0].is_empty();
            match read {
                Read::Grid => wide.then(|| int_matrix_scene(&rows, true, &c.name)),
                Read::Adjacency => square.then(|| int_matrix_scene(&rows, false, &c.name)),
                _ => Some(super::list_scene(&rows)),
            }
        }
    }
}

/// The picture of the run's subject at a step, with what points into it.
pub(super) fn scene_at(
    s: &Session,
    step: usize,
    linked: impl FnOnce() -> Option<(GraphScene, Vec<ShapeModel>)>,
) -> Option<(GraphScene, Vec<ShapeModel>)> {
    match s.graph_subject() {
        Subject::None => None,
        Subject::Linked => linked(),
        Subject::Objects(t) => object_scene(&page(s, step, &mut CellArena::default()), t),
        Subject::Variables(vars) => {
            let m = page(s, step, &mut CellArena::default());
            let cs = containers(&m);
            vars.iter().find_map(|v| {
                // The innermost of that name.
                let of = cs
                    .iter()
                    .rev()
                    .filter(|c| c.name == v.name && !c.placeholders);
                let mut g = of
                    .clone()
                    .find_map(|c| read_variable(c, v.read, &m).map(|g| (g, c.address.clone())))?;
                follow(s, step, &m, &cs, &mut g.0, g.1.as_deref());
                Some((g.0, vec![]))
            })
        }
    }
}

/// Marks where the running functions are in the graph.
fn follow(
    s: &Session,
    step: usize,
    m: &VisualMemory,
    cs: &[GCell],
    g: &mut GraphScene,
    subject: Option<&str>,
) {
    let row = s.row(step);
    let per_frame: Vec<Vec<Marks>> = (0..m.frames.len())
        .rev()
        .map(|f| {
            let line = row.frames[m.depths[f] as usize].line;
            marks(s.indices(), line, m, f)
        })
        .collect();
    let place = |x: &Marks| m.cells.cell(x.array).address.map(|a| addr(m, a));
    let is_subject = |x: &Marks| place(x).as_deref() == subject;
    if let Some(size) = g.rows.zip(g.cols) {
        let sized = |x: &Marks| {
            let r = m.cells.cell(x.array).children.unwrap_or_default();
            let of = |i: u32| m.cells.cell(i).children.map_or(0, |r| r.len);
            r.len as usize == size.0 && r.len > 0 && of(r.start) as usize == size.1
        };
        // The innermost function that is at a cell: of the grid itself, or
        // of another table of its size.
        let cell = per_frame.iter().find_map(|ms| {
            let at = |of: &dyn Fn(&Marks) -> bool| ms.iter().find(|x| of(x))?.cell;
            at(&|x| is_subject(x) && x.cell.is_some())
                .or_else(|| at(&|x| sized(x) && x.cell.is_some()))
        });
        g.at = Some(cell.map(|(r, c)| format!("{r},{c}")).into_iter().collect());
        return;
    }
    if g.kind == GraphKind::Tree {
        // An array walked as a tree: its nodes are its places.
        let own = per_frame
            .first()
            .and_then(|ms| ms.iter().find(|x| is_subject(x)));
        g.at = own.map(|x| x.first.iter().map(|v| v.1.to_string()).collect());
        return;
    }
    let n = g.implicit_node_count.unwrap_or(g.nodes.len());
    // Variables that index the graph or a list with an entry per node.
    let listed = |x: &Marks| {
        let c = m.cells.cell(x.array);
        c.children.is_some_and(|r| r.len as usize == n)
    };
    let mut at: Vec<String> = Vec::new();
    for (k, ms) in per_frame.iter().enumerate() {
        let mut own: Vec<(String, usize)> = Vec::new();
        let first = ms.iter().filter(|x| is_subject(x));
        for x in first.chain(ms.iter().filter(|x| !is_subject(x) && listed(x))) {
            for v in &x.first {
                if !own.iter().any(|o| o.0 == v.0) {
                    own.push(v.clone())
                }
            }
        }
        if k == 0 {
            // The edge between two of them is the one being looked at.
            let on = g.edges.iter().position(|e| {
                let ends = |a: &str, b: &str| {
                    let has = |x: &str| own.iter().position(|o| o.1.to_string() == x);
                    matches!((has(a), has(b)), (Some(i), Some(j)) if i != j)
                };
                ends(&e.from, &e.to)
            });
            if let Some(e) = on {
                g.edges[e].on_path = true;
                at.extend([g.edges[e].from.clone(), g.edges[e].to.clone()]);
            } else {
                at.extend(own.first().map(|o| o.1.to_string()));
            }
        } else {
            at.extend(own.first().map(|o| o.1.to_string()));
        }
    }
    g.at = Some(at);
    if g.dist.is_empty() {
        let numbers = |c: &&GCell| {
            c.children.len() == n && c.children.iter().all(|x| x.value.parse::<i64>().is_ok())
        };
        let degree = |c: &&GCell| has_word(&c.name, &["degree", "indeg"]);
        if let Some(d) = cs.iter().rev().filter(degree).find(numbers) {
            g.degrees = Some((
                d.name.clone(),
                d.children.iter().map(|x| x.value.clone()).collect(),
            ))
        }
    }
    // The order that a topological sort has written so far.
    let done = |c: &&GCell| has_word(&c.name, &["res", "ans", "order", "topo", "sorted"]);
    let nodes = |c: &GCell| -> Option<Vec<String>> {
        let v: Vec<_> = c.children.iter().map(|x| x.value.clone()).collect();
        let valid = |x: &String| x.parse::<usize>().is_ok_and(|i| i < n);
        let mut once = HashSet::new();
        (c.kind != Kind::Struct && !v.is_empty() && v.iter().all(|x| valid(x) && once.insert(x)))
            .then_some(v)
    };
    if has_word(s.source(), &["topo", "indegree", "kahn"]) {
        g.finished = cs.iter().rev().filter(done).find_map(nodes);
    }
}
