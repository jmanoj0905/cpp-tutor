//! Frozen full-decode scan used only by `analysis_oracle`.
use engine::{
    analysis::graph::{
        containers::{roots, GCell},
        has_graph_code, has_graph_content, read_matrix, HistoryFacts,
    },
    model::{Addr, Kind, VisualMemory},
    Session,
};
use std::collections::{HashMap, HashSet};

fn addr(m: &VisualMemory, a: Addr) -> String {
    match a {
        Addr::Num(n) => format!("0x{n:X}"),
        Addr::Text(s) => m.cells.get(s).to_owned(),
    }
}
fn containers(m: &VisualMemory) -> Vec<GCell> {
    fn walk(c: &GCell, o: &mut Vec<GCell>) {
        if matches!(c.kind, Kind::Array | Kind::Container) {
            o.push(c.clone());
        }
        for k in &c.children {
            walk(k, o);
        }
    }
    let mut out = Vec::new();
    for c in roots(m) {
        walk(&c, &mut out)
    }
    out
}
type Grid = Vec<Vec<String>>;
type Size = (usize, usize);
#[derive(Default)]
struct Visits {
    seen: HashSet<String>,
    first: Vec<(usize, String)>,
}
impl Visits {
    fn record(&mut self, step: usize, ids: impl IntoIterator<Item = String>) {
        for id in ids {
            if self.seen.insert(id.clone()) {
                self.first.push((step, id));
            }
        }
    }
}
#[derive(Default)]
struct History {
    pointers: Visits,
    flat: HashMap<usize, Visits>,
    grids: HashMap<Size, Visits>,
    baseline: HashMap<Size, Grid>,
    distances: HashMap<usize, Vec<(usize, String)>>,
}
fn visited(c: &GCell) -> bool {
    let name = c.name.to_lowercase();
    name.contains("vis") || name.contains("seen")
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

fn dist(cs: &[GCell], n: usize) -> Option<&GCell> {
    let mut candidates = cs.iter().filter(|c| c.children.len() == n && flat(c));
    candidates
        .clone()
        .find(|c| {
            let name = c.name.to_lowercase();
            name.contains("dist") || name.contains("effort")
        })
        .or_else(|| candidates.find(|c| c.children.iter().any(|x| x.value == "2147483647")))
}
impl History {
    pub fn build(s: &Session) -> Self {
        let mut h = Self::default();
        let mut arena = Default::default();
        for step in 0..s.rows() {
            let m = s.model_at(step, &mut arena);
            let cs = containers(&m);
            h.pointers
                .record(step, fingers(&m, &cs).into_iter().map(|(_, _, a)| a));
            let mut sizes = HashSet::new();
            for c in cs.iter().filter(|c| flat(c)) {
                let n = c.children.len();
                if !sizes.insert(n) {
                    continue;
                }
                if let Some(v) = cs
                    .iter()
                    .find(|v| v.children.len() == n && visited(v) && flat(v))
                {
                    h.flat.entry(n).or_default().record(step, visit_list(v));
                }
                if let Some(a) = dist(&cs, n).and_then(|v| v.address.as_ref()) {
                    let log = h.distances.entry(n).or_default();
                    if log.last().is_none_or(|(_, v)| v != a) {
                        log.push((step, a.clone()));
                    }
                }
            }
            let mut grids = HashSet::new();
            for matrix in cs.iter().filter_map(read_matrix) {
                let size = grid_size(&matrix);
                if !grids.insert(size) {
                    continue;
                }
                let baseline = h.baseline.entry(size).or_insert_with(|| matrix.clone());
                h.grids
                    .entry(size)
                    .or_default()
                    .record(step, grid_visited(&cs, size, &matrix, baseline));
            }
            arena = m.into_arena();
        }
        h
    }
}

pub fn facts(s: &Session) -> HistoryFacts {
    let h = History::build(s);
    let matrices = has_graph_code(s.source());
    let mut arena = Default::default();
    HistoryFacts {
        pointers: h.pointers.first,
        flat: h.flat.into_iter().map(|(k, v)| (k, v.first)).collect(),
        grids: h.grids.into_iter().map(|(k, v)| (k, v.first)).collect(),
        baseline: h.baseline.into_iter().collect(),
        distances: h.distances.into_iter().collect(),
        content: (0..s.rows()).any(|i| {
            let m = s.model_at(i, &mut arena);
            let hit = has_graph_content(&m, matrices);
            arena = m.into_arena();
            hit
        }),
    }
}
