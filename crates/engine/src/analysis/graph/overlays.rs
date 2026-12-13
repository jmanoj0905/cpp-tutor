//! Chronological evidence for overlays. Scrubbing backwards never has to
//! replay an execution prefix and never reveals a future visit.
use super::{containers, containers::addr, read_matrix, GCell, GraphKind, GraphScene};
use crate::{
    analysis::shapes::ShapeModel,
    model::{Kind, VisualMemory},
    Session,
};
use std::collections::{HashMap, HashSet};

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
    fn at(&self, step: usize) -> impl Iterator<Item = &String> {
        self.first
            .iter()
            .take_while(move |(i, _)| *i <= step)
            .map(|(_, id)| id)
    }
}
#[derive(Default)]
pub struct History {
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
            for a in self.pointers.at(step) {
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
                self.grids.get(&size)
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
                    g.dist = d
                        .children
                        .iter()
                        .enumerate()
                        .map(|(i, c)| {
                            (
                                i.to_string(),
                                if c.value == "2147483647" {
                                    "∞".into()
                                } else {
                                    c.value.clone()
                                },
                            )
                        })
                        .collect();
                }
                self.flat.get(&n)
            };
            if let Some(v) = visits {
                o.order = v
                    .at(step)
                    .enumerate()
                    .map(|(i, id)| (id.clone(), i + 1))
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
