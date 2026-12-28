//! Chronological evidence for overlays. Scrubbing backwards never has to
//! replay an execution prefix and never reveals a future visit.
use super::{containers, containers::addr, read_matrix, GCell, GraphKind, GraphScene};
use crate::{
    analysis::{shapes::ShapeModel, Stop},
    fxhash::FxHashSet,
    model::{Cell, CellArena, CellRange, Kind, VisualMemory},
    stream::{Change, ModelStream, SLOTS},
    Session,
};
use smallvec::SmallVec;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::Hash;

type Grid = Vec<Vec<String>>;
/// Rows and columns.
type Size = (usize, usize);
/// First visits in order, each written once.
struct Visits<K> {
    seen: FxHashSet<K>,
    first: Vec<(usize, String)>,
}
impl<K> Default for Visits<K> {
    fn default() -> Self {
        Self {
            seen: FxHashSet::default(),
            first: Vec::new(),
        }
    }
}
impl<K: Eq + Hash> Visits<K> {
    fn record(&mut self, step: usize, key: K, id: impl FnOnce() -> String) {
        if self.seen.insert(key) {
            self.first.push((step, id()));
        }
    }
    /// The visits made by `step`.
    fn at(&self, step: usize) -> &[(usize, String)] {
        &self.first[..self.first.partition_point(|(i, _)| *i <= step)]
    }
}
#[derive(Default)]
pub struct History {
    pointers: Visits<String>,
    flat: HashMap<usize, Visits<u32>>,
    grids: HashMap<Size, Visits<(u32, u32)>>,
    baseline: HashMap<Size, Grid>,
    distances: HashMap<usize, Vec<(usize, String)>>,
    content: bool,
}
/// The whole history in a comparable form, for tests.
#[doc(hidden)]
#[derive(Debug, PartialEq)]
pub struct HistoryFacts {
    pub pointers: Vec<(usize, String)>,
    pub flat: BTreeMap<usize, Vec<(usize, String)>>,
    pub grids: BTreeMap<Size, Vec<(usize, String)>>,
    pub baseline: BTreeMap<Size, Grid>,
    pub distances: BTreeMap<usize, Vec<(usize, String)>>,
    pub content: bool,
}
fn visited_name(name: &str) -> bool {
    let name = name.to_lowercase();
    name.contains("vis") || name.contains("seen")
}
fn dist_name(name: &str) -> bool {
    let name = name.to_lowercase();
    name.contains("dist") || name.contains("effort")
}
const INFINITE: &str = "2147483647";
fn visited(c: &GCell) -> bool {
    visited_name(&c.name)
}
fn flat(c: &GCell) -> bool {
    !c.children.is_empty() && c.children.iter().all(|x| x.kind == Kind::Scalar)
}
fn truthy(v: &str) -> bool {
    v == "true" || v.parse::<i64>().is_ok_and(|n| n != 0)
}
fn visit_list(c: &GCell) -> Vec<String> {
    c.children
        .iter()
        .enumerate()
        .filter(|(_, x)| truthy(&x.value))
        .map(|(i, _)| i.to_string())
        .collect()
}
fn grid_size(m: &Grid) -> Size {
    (m.len(), m.first().map_or(0, Vec::len))
}
fn grid_values(cs: &[GCell], size: Size) -> Option<Grid> {
    cs.iter()
        .filter_map(read_matrix)
        .find(|m| grid_size(m) == size)
}
fn changed(m: &Grid, old: &Grid) -> Vec<String> {
    let mut out = vec![];
    for (r, row) in m.iter().enumerate() {
        for c in 0..grid_size(m).1 {
            if row.get(c) != old[r].get(c) {
                out.push(format!("{r},{c}"));
            }
        }
    }
    out
}
fn grid_visited(cs: &[GCell], size: Size, m: &Grid, start: &Grid) -> Vec<String> {
    let mut ids = changed(m, start);
    for matrix in cs
        .iter()
        .filter(|c| visited(c))
        .filter_map(read_matrix)
        .filter(|rows| grid_size(rows) == size)
    {
        for (r, row) in matrix.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                if truthy(v) {
                    ids.push(format!("{r},{c}"));
                }
            }
        }
    }
    ids
}
fn fingers(m: &VisualMemory, cs: &[GCell]) -> Vec<(String, String, String)> {
    let hidden: HashSet<_> = cs
        .iter()
        .flat_map(|c| c.children.iter().map(|k| k.id.as_str()))
        .collect();
    m.links
        .iter()
        .filter_map(|l| {
            let id = m.cells.get(l.from_id);
            (!id.starts_with("heap-") && !hidden.contains(id)).then(|| {
                (
                    id.to_owned(),
                    m.cells.get(l.from_name).to_owned(),
                    addr(m, l.target_address),
                )
            })
        })
        .collect()
}
/// The nodes the running function works on: where the pointers of the
/// innermost call that has any lead. One that only holds an end (`head`,
/// `root`) counts in a call that is recursing, which moves it.
fn at_work(
    m: &VisualMemory,
    links: &[(String, String, String)],
    by_address: &HashMap<&String, &String>,
) -> Vec<String> {
    const ENDS: [&str; 10] = [
        "head", "tail", "root", "first", "last", "front", "rear", "top", "dummy", "start",
    ];
    let end = |name: &str| {
        let name = name.to_lowercase();
        ENDS.iter()
            .any(|e| name.starts_with(e) || name.ends_with(e))
    };
    // A cell's id has its frame's, less the punctuation of the signature.
    let plain = |id: &str| -> String {
        let kept = id.chars().filter(|c| c.is_alphanumeric() || *c == '_');
        kept.collect()
    };
    let sources: Vec<_> = links.iter().map(|l| plain(&l.0)).collect();
    for (i, f) in m.frames.iter().enumerate().rev() {
        let from = format!("stack{}", plain(m.cells.get(f.id)));
        let inside = |source: &str| {
            let rest = source.strip_prefix(&from);
            rest.is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_digit()))
        };
        let mut own = links
            .iter()
            .zip(&sources)
            .filter(|(l, from)| inside(from) && by_address.contains_key(&l.2))
            .map(|(l, _)| l)
            .peekable();
        if own.peek().is_none() {
            continue;
        }
        let name = m.cells.get(f.name);
        let again = m.frames[..i].iter().any(|g| m.cells.get(g.name) == name);
        let mut at: Vec<String> = vec![];
        for (_, _, address) in own.filter(|l| again || !end(&l.1)) {
            let id = by_address[address];
            if !at.contains(id) {
                at.push(id.clone())
            }
        }
        return at;
    }
    vec![]
}
fn dist(cs: &[GCell], n: usize) -> Option<&GCell> {
    let mut candidates = cs.iter().filter(|c| c.children.len() == n && flat(c));
    candidates
        .clone()
        .find(|c| dist_name(&c.name))
        .or_else(|| candidates.find(|c| c.children.iter().any(|x| x.value == INFINITE)))
}
impl History {
    pub fn build(s: &Session) -> Self {
        Self::build_until(s, &Stop::default()).expect("nothing stops it")
    }

    /// [`Self::build`], or `None` once stopped.
    pub fn build_until(s: &Session, stop: &Stop) -> Option<Self> {
        let mut h = Self::default();
        let matrices = super::has_graph_code(s.source());
        let mut stream = ModelStream::new(s);
        let mut plans: [Plan; SLOTS] = Default::default();
        let mut slot = None;
        for step in 0..s.rows() {
            let change = match stream.advance_until(step, stop)? {
                Change::Whole => None,
                // In index order, which is the order of a flat list.
                Change::Values(touched) => Some(SmallVec::<[u32; 32]>::from_slice(touched)),
            };
            let (m, now) = (stream.model(), stream.slot());
            let plan = &mut plans[now];
            let Some(touched) = change else {
                *plan = Plan::new(m, !h.content, matrices);
                h.whole(step, m, plan);
                slot = Some(now);
                continue;
            };
            let values = h.values(step, m, plan, &touched);
            if slot != Some(now) || values {
                h.locate_distances(step, m, plan);
            }
            slot = Some(now);
        }
        Some(h)
    }

    #[doc(hidden)]
    pub fn facts(&self) -> HistoryFacts {
        HistoryFacts {
            pointers: self.pointers.first.clone(),
            flat: self
                .flat
                .iter()
                .map(|(k, v)| (*k, v.first.clone()))
                .collect(),
            grids: self
                .grids
                .iter()
                .map(|(k, v)| (*k, v.first.clone()))
                .collect(),
            baseline: self.baseline.clone().into_iter().collect(),
            distances: self.distances.clone().into_iter().collect(),
            content: self.content,
        }
    }

    /// Whether some step shows a graph, a grid or a heap
    /// ([`super::has_graph_content`]) other than linked nodes.
    pub fn content(&self) -> bool {
        self.content
    }

    /// Everything a newly decoded model shows.
    fn whole(&mut self, step: usize, m: &VisualMemory, plan: &Plan) {
        for at in &plan.pointers {
            self.pointers.record(step, at.clone(), || at.clone());
        }
        for f in &plan.flats {
            if let Some(v) = f.visited {
                let visits = self.flat.entry(f.n).or_default();
                for (i, c) in m.cells.cells(v).iter().enumerate() {
                    if truthy(m.cells.get(c.display_value)) {
                        visits.record(step, i as u32, || i.to_string());
                    }
                }
            }
        }
        for g in &plan.grids {
            let rows = || {
                let rows = m.cells.cells(g.rows).iter();
                rows.map(|r| m.cells.cells(r.children.unwrap_or_default()))
            };
            let text = |c: &Cell| m.cells.get(c.display_value).to_owned();
            let baseline = self
                .baseline
                .entry(g.size)
                .or_insert_with(|| rows().map(|r| r.iter().map(text).collect()).collect());
            let visits = self.grids.entry(g.size).or_default();
            for (r, row) in rows().enumerate() {
                for c in 0..g.size.1 {
                    let now = row.get(c).map(|x| m.cells.get(x.display_value));
                    if now != baseline[r].get(c).map(String::as_str) {
                        visits.record(step, (r as u32, c as u32), || format!("{r},{c}"));
                    }
                }
            }
            for v in &g.visited {
                for (r, row) in m.cells.cells(*v).iter().enumerate() {
                    let row = m.cells.cells(row.children.unwrap_or_default());
                    for (c, x) in row.iter().enumerate() {
                        if truthy(m.cells.get(x.display_value)) {
                            visits.record(step, (r as u32, c as u32), || format!("{r},{c}"));
                        }
                    }
                }
            }
        }
        self.content |= plan.content;
        self.locate_distances(step, m, plan);
    }

    /// The same for a model in which only `touched` can differ from what
    /// its slot already told; whether a distance list may have moved.
    fn values(&mut self, step: usize, m: &VisualMemory, plan: &mut Plan, touched: &[u32]) -> bool {
        let mut distances = false;
        // By grid, visited grids after the grid itself, then by position.
        let mut cells: SmallVec<[(usize, usize, u32, u32); 32]> = SmallVec::new();
        for &cell in touched {
            let value = m.cells.get(m.cells.cell(cell).display_value);
            let to = plan.roles.partition_point(|r| r.0 <= cell);
            let Some(start) = to.checked_sub(1).map(|k| plan.roles[k].0) else {
                continue;
            };
            let at = cell - start;
            let runs = plan.roles[..to].iter().rev();
            for (_, len, role) in runs.take_while(|r| r.0 == start) {
                if at >= *len {
                    continue;
                }
                match *role {
                    Role::Visited(n) => {
                        if truthy(value) {
                            let visits = self.flat.entry(n).or_default();
                            visits.record(step, at, || at.to_string());
                        }
                    }
                    Role::Distance { flat, list } => {
                        let l = &mut plan.flats[flat].distances[list];
                        distances |= if value == INFINITE {
                            l.infinite.insert(cell)
                        } else {
                            l.infinite.remove(&cell)
                        };
                    }
                    Role::Grid { grid, layer, row } => cells.push((grid, layer, row, at)),
                    Role::Content { wanted, nonneg } => {
                        let bad = &mut plan.wanted[wanted];
                        if fits(value, nonneg) {
                            self.content |= bad.remove(&cell) && bad.is_empty();
                        } else {
                            bad.insert(cell);
                        }
                    }
                }
            }
        }
        cells.sort_unstable();
        for (grid, layer, r, c) in cells {
            let g = &plan.grids[grid];
            let rows = if layer == 0 {
                g.rows
            } else {
                g.visited[layer - 1]
            };
            let row = m.cells.cells(rows)[r as usize].children.unwrap_or_default();
            let value = m.cells.get(m.cells.cells(row)[c as usize].display_value);
            let hit = if layer > 0 {
                truthy(value)
            } else {
                (c as usize) < g.size.1
                    && self.baseline.get(&g.size).is_some_and(|b| {
                        b[r as usize].get(c as usize).map(String::as_str) != Some(value)
                    })
            };
            if hit {
                let visits = self.grids.entry(g.size).or_default();
                visits.record(step, (r, c), || format!("{r},{c}"));
            }
        }
        distances
    }

    /// Notes where the distance list of each length is, when it moved.
    fn locate_distances(&mut self, step: usize, m: &VisualMemory, plan: &Plan) {
        for f in &plan.flats {
            let mut lists = f.distances.iter();
            let found = lists.find(|l| l.named || !l.infinite.is_empty());
            if let Some(a) = found.and_then(|l| m.cells.cell(l.cell).address) {
                let a = addr(m, a);
                let log = self.distances.entry(f.n).or_default();
                if log.last().is_none_or(|(_, v)| *v != a) {
                    log.push((step, a));
                }
            }
        }
    }

    pub(super) fn bind(
        &self,
        s: &Session,
        step: usize,
        m: &VisualMemory,
        g: &mut GraphScene,
        shapes: &[ShapeModel],
    ) {
        let cs = containers(m);
        let grid = g.kind == GraphKind::Grid;
        let n = g.implicit_node_count.unwrap_or(g.nodes.len());
        let ids: HashSet<_> = g.nodes.iter().map(|n| n.id.as_str()).collect();
        let queues = cs.iter().filter(|c| {
            !c.placeholders
                && c.container_kind
                    .as_ref()
                    .is_some_and(|k| k.contains("queue") || k.contains("stack"))
        });
        let o = &mut g.overlays;
        if !shapes.is_empty() {
            let by_address: HashMap<_, _> = shapes
                .iter()
                .flat_map(|t| &t.nodes)
                .filter(|v| ids.contains(v.id.as_str()))
                .map(|v| (&v.address, &v.id))
                .collect();
            let mut links = fingers(m, &cs);
            let prefixes: Vec<_> = m
                .frames
                .iter()
                .rev()
                .map(|f| format!("stack-{}-", m.cells.get(f.id)))
                .collect();
            links.sort_by_key(|(src, _, _)| {
                prefixes
                    .iter()
                    .position(|p| src.starts_with(p))
                    .unwrap_or(usize::MAX)
            });
            for (_, name, a) in links {
                let Some(&id) = by_address.get(&a) else {
                    continue;
                };
                if let Some((_, names)) = o.fingers.iter_mut().find(|(i, _)| i == id) {
                    if !names.contains(&name) {
                        names.push(name);
                    }
                } else {
                    o.fingers.push((id.clone(), vec![name]));
                    o.current.push(id.clone());
                }
            }
            for pair in o.current.windows(2) {
                if let Some(e) = g.edges.iter_mut().find(|e| {
                    (e.from == pair[0] && e.to == pair[1]) || (e.from == pair[1] && e.to == pair[0])
                }) {
                    e.on_path = true;
                }
            }
            if !s.as_site() {
                o.current = at_work(m, &fingers(m, &cs), &by_address)
            }
            for (_, a) in self.pointers.at(step) {
                if let Some(&id) = by_address.get(a) {
                    o.visited.push(id.clone());
                    o.order.push((id.clone(), o.order.len() + 1));
                }
            }
            for el in queues.flat_map(|q| &q.children) {
                if let Some(&id) = el.target.as_ref().and_then(|a| by_address.get(a)) {
                    o.frontier.push(id.clone());
                }
            }
        } else if g.kind != GraphKind::Tree {
            for f in m.frames.iter().rev() {
                let mut ints = m.cells.cells(f.cells).iter().filter(|c| {
                    c.kind == Kind::Scalar && m.cells.get(c.display_value).parse::<i64>().is_ok()
                });
                let id = if grid {
                    let mut coords = ints.filter(|c| {
                        matches!(
                            m.cells.get(c.name).to_lowercase().as_str(),
                            "i" | "j" | "r" | "c" | "row" | "col" | "x" | "y"
                        )
                    });
                    coords.next().zip(coords.next()).map(|(a, b)| {
                        format!(
                            "{},{}",
                            m.cells.get(a.display_value),
                            m.cells.get(b.display_value)
                        )
                    })
                } else {
                    ints.clone()
                        .find(|c| {
                            matches!(
                                m.cells.get(c.name).to_lowercase().as_str(),
                                "node" | "curr" | "cur" | "n" | "u" | "v" | "src" | "start"
                            )
                        })
                        .or_else(|| ints.next())
                        .map(|c| m.cells.get(c.display_value).to_owned())
                };
                if let Some(id) = id.filter(|id| {
                    ids.contains(id.as_str())
                        || g.implicit_node_count
                            .is_some_and(|n| id.parse::<usize>().is_ok_and(|x| x < n))
                }) {
                    o.current.push(id);
                }
            }
            let visits = if let Some(size) = g.rows.zip(g.cols) {
                if let Some(matrix) = grid_values(&cs, size) {
                    if let Some(start) = self.baseline.get(&size) {
                        o.visited = grid_visited(&cs, size, &matrix, start);
                    }
                    if step > 0 {
                        let prev = s.model_at(step - 1, &mut Default::default());
                        if let Some(old) = grid_values(&containers(&prev), size) {
                            o.flashed = changed(&matrix, &old);
                        }
                    }
                }
                self.grids.get(&size).map(|v| v.at(step))
            } else {
                if let Some(v) = cs
                    .iter()
                    .find(|c| visited(c) && c.children.len() == n && flat(c))
                {
                    o.visited = visit_list(v);
                }
                let distance = dist(&cs, n).or_else(|| {
                    self.distances
                        .get(&n)?
                        .iter()
                        .rev()
                        .filter(|(t, _)| *t < step)
                        .find_map(|(_, a)| {
                            cs.iter().find(|c| {
                                c.address.as_ref() == Some(a) && flat(c) && c.children.len() == n
                            })
                        })
                });
                if let Some(d) = distance {
                    g.dist_name = Some(d.name.clone()).filter(|n| !n.is_empty());
                    g.dist = d
                        .children
                        .iter()
                        .enumerate()
                        .map(|(i, c)| {
                            (
                                i.to_string(),
                                if c.value == INFINITE {
                                    "∞".into()
                                } else {
                                    c.value.clone()
                                },
                            )
                        })
                        .collect();
                }
                self.flat.get(&n).map(|v| v.at(step))
            };
            if let Some(v) = visits {
                o.order = v
                    .iter()
                    .enumerate()
                    .map(|(i, (_, id))| (id.clone(), i + 1))
                    .collect();
            }
            for q in queues {
                for el in &q.children {
                    if el.children.len() == 2
                        && flat(el)
                        && el.children.iter().all(|c| c.value.parse::<i64>().is_ok())
                    {
                        o.frontier.push(if grid {
                            format!("{},{}", el.children[0].value, el.children[1].value)
                        } else {
                            el.children[1].value.clone()
                        });
                    } else if !grid && el.kind == Kind::Scalar && el.value.parse::<i64>().is_ok() {
                        o.frontier.push(el.value.clone());
                    }
                }
                if !o.frontier.is_empty() {
                    break;
                }
            }
        }
        for set in [
            &mut o.visited,
            &mut o.frontier,
            &mut o.detached,
            &mut o.flashed,
        ] {
            set.sort();
            set.dedup();
        }
    }
}

/// What a run of sibling cells is to the history.
#[derive(Clone, Copy)]
enum Role {
    /// The visited list for graphs of this many nodes.
    Visited(usize),
    /// Holds the infinite distances that tell a distance list by.
    Distance { flat: usize, list: usize },
    /// A row of a grid (layer 0) or of its `layer`-th visited grid.
    Grid { grid: usize, layer: usize, row: u32 },
    /// Numbers that would complete a grid or an edge list.
    Content { wanted: usize, nonneg: bool },
}
struct Flat {
    n: usize,
    visited: Option<CellRange>,
    /// Candidates for the distance list, in order.
    distances: Vec<Distances>,
}
struct Distances {
    cell: u32,
    /// Its name settles it.
    named: bool,
    /// Otherwise an infinite distance does: the cells that hold one.
    infinite: FxHashSet<u32>,
}
struct GridPlan {
    size: Size,
    rows: CellRange,
    visited: Vec<CellRange>,
}
/// Where a model keeps what the history follows. It depends on the shape of
/// the model only, so it holds until the next full decode.
#[derive(Default)]
struct Plan {
    pointers: Vec<String>,
    flats: Vec<Flat>,
    grids: Vec<GridPlan>,
    /// First cell and length of each run of siblings that matters, by cell.
    roles: Vec<(u32, u32, Role)>,
    /// Per possible grid or edge list, the cells that still keep it from
    /// being one.
    wanted: Vec<FxHashSet<u32>>,
    content: bool,
}
fn fits(value: &str, nonneg: bool) -> bool {
    value.parse::<i64>().is_ok_and(|n| !nonneg || n >= 0)
}

impl Plan {
    fn new(m: &VisualMemory, content: bool, matrices: bool) -> Plan {
        let a = &m.cells;
        let mut p = Plan::default();
        // Arrays and containers under globals and frames, outermost first.
        let mut cs: Vec<u32> = Vec::new();
        fn walk(a: &CellArena, r: CellRange, out: &mut Vec<u32>) {
            for i in r.indices() {
                let c = a.cell(i as u32);
                if matches!(c.kind, Kind::Array | Kind::Container) {
                    out.push(i as u32);
                }
                if let Some(kids) = c.children {
                    walk(a, kids, out);
                }
            }
        }
        walk(a, m.globals, &mut cs);
        for f in &m.frames {
            walk(a, f.cells, &mut cs);
        }
        let kids = |i: u32| a.cell(i).children.unwrap_or_default();
        let name = |i: u32| a.get(a.cell(i).name);

        let mut fingers: HashMap<&str, bool> = m
            .links
            .iter()
            .map(|l| a.get(l.from_id))
            .filter(|id| !id.starts_with("heap-"))
            .map(|id| (id, true))
            .collect();
        if !fingers.is_empty() {
            for c in cs.iter().flat_map(|&i| a.cells(kids(i))) {
                if let Some(free) = fingers.get_mut(a.get(c.id)) {
                    *free = false;
                }
            }
            p.pointers = m
                .links
                .iter()
                .filter(|l| fingers.get(a.get(l.from_id)) == Some(&true))
                .map(|l| addr(m, l.target_address))
                .collect();
        }

        let scalars = |r: CellRange| a.cells(r).iter().all(|c| c.kind == Kind::Scalar);
        let mut by_len: HashMap<usize, usize> = HashMap::new();
        for &i in &cs {
            let r = kids(i);
            if r.len == 0 || !scalars(r) {
                continue;
            }
            let n = r.len as usize;
            let k = *by_len.entry(n).or_insert_with(|| {
                p.flats.push(Flat {
                    n,
                    visited: None,
                    distances: Vec::new(),
                });
                p.flats.len() - 1
            });
            let f = &mut p.flats[k];
            if f.visited.is_none() && visited_name(name(i)) {
                f.visited = Some(r);
                p.roles.push((r.start, r.len, Role::Visited(n)));
            }
            if f.distances.first().is_some_and(|l| l.named) {
                continue;
            }
            let named = dist_name(name(i));
            let mut infinite = FxHashSet::default();
            if named {
                // The first one so named, whatever the others hold.
                f.distances.clear();
            } else {
                let shown = |i: &usize| a.get(a.cell(*i as u32).display_value);
                let found = r.indices().filter(|i| shown(i) == INFINITE);
                infinite.extend(found.map(|i| i as u32));
                let list = f.distances.len();
                p.roles
                    .push((r.start, r.len, Role::Distance { flat: k, list }));
            }
            f.distances.push(Distances {
                cell: i,
                named,
                infinite,
            });
        }
        // Roles of lists that a name put aside.
        let flats = &p.flats;
        p.roles.retain(|r| match r.2 {
            Role::Distance { flat, .. } => !flats[flat].distances[0].named,
            _ => true,
        });

        let matrix: Vec<(u32, CellRange, Size)> = cs
            .iter()
            .filter_map(|&i| {
                let rows = kids(i);
                let row = |c: &Cell| {
                    matches!(c.kind, Kind::Container | Kind::Array)
                        && !matches!(c.container_kind.map(|k| a.get(k)), Some("pair" | "tuple"))
                        && scalars(c.children.unwrap_or_default())
                };
                let ok = rows.len > 0 && a.cells(rows).iter().all(row);
                ok.then(|| {
                    let cols = a.cell(rows.start).children.unwrap_or_default().len;
                    (i, rows, (rows.len as usize, cols as usize))
                })
            })
            .collect();
        for &(_, rows, size) in &matrix {
            if p.grids.iter().any(|g| g.size == size) {
                continue;
            }
            let grid = p.grids.len();
            let visited: Vec<CellRange> = matrix
                .iter()
                .filter(|(i, _, s)| *s == size && visited_name(name(*i)))
                .map(|x| x.1)
                .collect();
            for (layer, r) in std::iter::once(&rows).chain(&visited).enumerate() {
                for (row, c) in a.cells(*r).iter().enumerate() {
                    let r = c.children.unwrap_or_default();
                    let row = row as u32;
                    p.roles
                        .push((r.start, r.len, Role::Grid { grid, layer, row }));
                }
            }
            p.grids.push(GridPlan {
                size,
                rows,
                visited,
            });
        }
        if content {
            p.content = cs.iter().any(|&i| {
                a.cell(i)
                    .container_kind
                    .is_some_and(|k| a.get(k).eq_ignore_ascii_case("priority_queue"))
                    && super::read_heap(&containers::convert(m, a.cell(i))).is_some()
            });
            if matrices && !p.content {
                p.look_for_content(m, &cs, &matrix);
            }
        }
        p.roles.retain(|r| r.1 > 0);
        p.roles.sort_by_key(|r| r.0);
        p
    }

    /// The grids and edge lists that are ones already, or will be once some
    /// cells hold fitting numbers.
    fn look_for_content(
        &mut self,
        m: &VisualMemory,
        cs: &[u32],
        matrix: &[(u32, CellRange, Size)],
    ) {
        let a = &m.cells;
        let rows_of = |r: CellRange| -> Vec<CellRange> {
            let rows = a.cells(r).iter();
            rows.map(|c| c.children.unwrap_or_default()).collect()
        };
        for &(i, rows, size) in matrix {
            let c = a.cell(i);
            let chars = [c.ty, c.element_type]
                .into_iter()
                .flatten()
                .any(|t| a.get(t).to_lowercase().contains("char"));
            let rows = rows_of(rows);
            if chars && size.1 > 0 && rows.iter().all(|r| r.len as usize == size.1) {
                self.content = true;
            } else {
                self.want(a, &rows, false);
            }
        }
        for &i in cs {
            if let Some(rows) = super::detect::edge_rows(m, a.cell(i)) {
                self.want(a, &rows, true);
            }
        }
    }

    fn want(&mut self, a: &CellArena, runs: &[CellRange], nonneg: bool) {
        let mut bad = FxHashSet::default();
        for r in runs {
            for i in r.indices() {
                if !fits(a.get(a.cell(i as u32).display_value), nonneg) {
                    bad.insert(i as u32);
                }
            }
        }
        if bad.is_empty() {
            self.content = true;
            return;
        }
        let wanted = self.wanted.len();
        self.wanted.push(bad);
        let role = Role::Content { wanted, nonneg };
        self.roles
            .extend(runs.iter().map(|r| (r.start, r.len, role)));
    }
}
