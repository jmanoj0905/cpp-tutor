//! Graph and grid scene recognition, a Rust port of `viz/graph/graphModel.ts`.
pub mod containers;
pub mod detect;
mod model;
mod overlays;
mod subject;
use crate::model::{Kind, VisualMemory};
use crate::session::Session;
use containers::{all_cells, roots, GCell};
pub use detect::*;
pub use model::{GraphEdge, GraphKind, GraphNode, GraphOverlays, GraphScene};
pub use overlays::History;
#[doc(hidden)]
pub use overlays::HistoryFacts;
use std::collections::HashSet;
pub use subject::Subject;

fn node(id: impl Into<String>, label: impl Into<String>) -> GraphNode {
    GraphNode {
        id: id.into(),
        label: label.into(),
        row: None,
        col: None,
        terminal: false,
    }
}
fn edge(from: impl Into<String>, to: impl Into<String>, directed: bool) -> GraphEdge {
    GraphEdge {
        from: from.into(),
        to: to.into(),
        directed,
        dangling: None,
        weight: None,
        slot: None,
        on_path: false,
        cycle_back: false,
        label: None,
        role: Default::default(),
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
fn graph_nodes(n: usize) -> Vec<GraphNode> {
    (0..n).map(|i| node(i.to_string(), i.to_string())).collect()
}
fn weighted_scene(rows: Vec<Vec<(i64, i64)>>) -> GraphScene {
    let n = rows.len();
    let mut g = GraphScene::empty(GraphKind::Adjlist);
    g.nodes = graph_nodes(n);
    for (i, row) in rows.into_iter().enumerate() {
        for (to, w) in row {
            let mut e = edge(i.to_string(), to.to_string(), true);
            e.weight = Some(w);
            e.dangling = Some(to < 0 || to as usize >= n);
            g.edges.push(e)
        }
    }
    g
}
fn int_matrix_scene(m: &[Vec<String>], as_grid: bool, name: &str) -> GraphScene {
    if as_grid {
        let mut g = GraphScene::empty(GraphKind::Grid);
        g.rows = Some(m.len());
        g.cols = m.first().map_or(Some(0), |r| Some(r.len()));
        for (r, row) in m.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                g.nodes.push(GraphNode {
                    id: format!("{r},{c}"),
                    label: v.clone(),
                    row: Some(r),
                    col: Some(c),
                    terminal: false,
                })
            }
        }
        return g;
    }
    let n = m.len();
    let mut g = GraphScene::empty(if is_adjacency_matrix(m) {
        GraphKind::Matrix
    } else {
        GraphKind::Adjlist
    });
    g.nodes = graph_nodes(n);
    if g.kind == GraphKind::Matrix {
        let binary = m.iter().flatten().all(|x| x == "0" || x == "1");
        let mut seen = HashSet::new();
        for i in 0..n {
            for j in 0..n {
                if m[i][j] == "0" {
                    continue;
                }
                let directed = m.get(j).and_then(|r| r.get(i)) != Some(&m[i][j]);
                let key = if directed {
                    format!("{i}>{j}")
                } else {
                    format!("{}-{}", i.min(j), i.max(j))
                };
                if !seen.insert(key) {
                    continue;
                }
                let mut e = edge(i.to_string(), j.to_string(), directed);
                if !binary {
                    e.weight = m[i][j].parse().ok()
                }
                g.edges.push(e)
            }
        }
    } else {
        for (i, row) in m.iter().enumerate() {
            for v in row {
                if let Ok(to) = v.parse::<i64>() {
                    let mut e = edge(i.to_string(), to.to_string(), true);
                    e.dangling = Some(to < 0 || to as usize >= n);
                    g.edges.push(e)
                }
            }
        }
    }
    let _ = name;
    g
}
fn edge_scene(es: Vec<(i64, i64, Option<i64>)>, m: &VisualMemory, limit: usize) -> GraphScene {
    let max = es.iter().flat_map(|(u, v, _)| [*u, *v]).max().unwrap_or(0);
    let named = all_cells(m)
        .into_iter()
        .filter(|c| {
            c.kind == Kind::Scalar
                && ["n", "v", "numNodes", "nodes", "vertices"]
                    .iter()
                    .any(|x| c.name.eq_ignore_ascii_case(x))
                && c.value.parse::<i64>().is_ok()
        })
        .filter_map(|c| c.value.parse::<i64>().ok())
        .max();
    let count = named
        .filter(|x| *x > max)
        .unwrap_or(max.saturating_add(1))
        .max(0) as usize;
    let mut g = GraphScene::empty(GraphKind::Adjlist);
    for (u, v, w) in es {
        let mut e = edge(u.to_string(), v.to_string(), true);
        e.weight = w;
        e.dangling = Some(u < 0 || v < 0 || u as usize >= count || v as usize >= count);
        g.edges.push(e)
    }
    if count > limit {
        g.implicit_node_count = Some(count)
    } else {
        g.nodes = graph_nodes(count)
    }
    g
}
pub fn read_heap(c: &GCell) -> Option<Vec<String>> {
    if c.container_kind.as_deref()?.to_lowercase() != "priority_queue"
        || c.placeholders
        || c.children.is_empty()
    {
        return None;
    }
    let mut labels = Vec::new();
    for e in &c.children {
        if e.kind == Kind::Scalar && e.value.parse::<i64>().is_ok() {
            labels.push(e.value.clone())
        } else if e.children.len() == 2
            && e.children
                .iter()
                .all(|x| x.kind == Kind::Scalar && x.value.parse::<i64>().is_ok())
        {
            labels.push(format!(
                "{{{},{}}}",
                e.children[0].value, e.children[1].value
            ))
        } else {
            return None;
        }
    }
    Some(labels)
}
fn heap_scene(c: &GCell) -> Option<GraphScene> {
    Some(tree_scene(read_heap(c)?))
}
/// An array as a binary tree: `i` is over `2 * i + 1` and `2 * i + 2`.
fn tree_scene(labels: Vec<String>) -> GraphScene {
    let mut g = GraphScene::empty(GraphKind::Tree);
    g.nodes = labels
        .iter()
        .enumerate()
        .map(|(i, l)| node(i.to_string(), l))
        .collect();
    for i in 1..labels.len() {
        g.edges
            .push(edge(((i - 1) / 2).to_string(), i.to_string(), false))
    }
    g
}
fn pointer_scene(shapes: &[super::shapes::ShapeModel]) -> Option<GraphScene> {
    for kind in [
        super::shapes::ShapeKind::Tree,
        super::shapes::ShapeKind::List,
        super::shapes::ShapeKind::Trie,
    ] {
        let xs: Vec<_> = shapes
            .iter()
            .filter(|s| s.kind == kind && !s.nodes.is_empty())
            .collect();
        if xs.is_empty() {
            continue;
        }
        let mut g = GraphScene::empty(match kind {
            super::shapes::ShapeKind::Tree => GraphKind::Tree,
            super::shapes::ShapeKind::List => GraphKind::List,
            super::shapes::ShapeKind::Trie => GraphKind::Trie,
        });
        for s in xs {
            for n in &s.nodes {
                let mut x = node(&n.id, &n.label);
                x.terminal = n.terminal;
                g.nodes.push(x)
            }
            g.overlays.detached.extend(s.detached.clone());
            if kind == super::shapes::ShapeKind::List {
                g.lines.extend(s.groups.iter().cloned())
            }
            for x in &s.edges {
                let mut e = edge(&x.from_id, &x.to_id, true);
                if kind == super::shapes::ShapeKind::Tree {
                    e.slot = Some(x.slot)
                }
                e.cycle_back = x.cycle_back;
                e.label = x.label.clone();
                e.role = x.role;
                g.edges.push(e)
            }
        }
        return Some(g);
    }
    None
}

pub fn has_graph_content(m: &VisualMemory, matrices: bool) -> bool {
    for c in containers(m) {
        if matrices && read_edge_list(&c).is_some() {
            return true;
        }
        if matrices {
            if let Some(x) = read_matrix(&c) {
                if x.iter().all(|r| r.iter().all(|v| v.parse::<i64>().is_ok()))
                    || is_char_matrix(&c)
                        && !x[0].is_empty()
                        && x.iter().all(|row| row.len() == x[0].len())
                {
                    return true;
                }
            }
        }
        if read_heap(&c).is_some() {
            return true;
        }
    }
    false
}

pub fn build_graph_scene(
    m: &VisualMemory,
    source: &str,
    view_as: &str,
    max_expanded_nodes: usize,
) -> Option<GraphScene> {
    let view_grid = view_as == "grid";
    let view_graph = view_as == "graph";
    let cs = containers(m);
    if !view_grid {
        for c in &cs {
            if let Some(w) = read_weighted_adj_list(c) {
                if w.iter().any(|r| !r.is_empty()) {
                    return Some(weighted_scene(w));
                }
            }
        }
        for c in &cs {
            if let Some(es) = read_edge_list(c) {
                return Some(edge_scene(es, m, max_expanded_nodes));
            }
        }
    }
    for c in &cs {
        let Some(mat) = read_matrix(c) else { continue };
        if mat.is_empty() {
            continue;
        }
        let all_int = mat
            .iter()
            .all(|r| r.iter().all(|x| x.parse::<i64>().is_ok()));
        if !all_int && !is_char_matrix(c) {
            continue;
        }
        let rectangular = !mat[0].is_empty() && mat.iter().all(|r| r.len() == mat[0].len());
        let binary_square = is_binary_square(&mat);
        let name = &c.name;
        let pair_queue = cs.iter().any(|x| {
            x.container_kind.as_deref().is_some_and(|k| {
                !k.contains("priority_queue") && (k.contains("queue") || k.contains("stack"))
            }) && x.children.iter().any(|e| e.children.len() == 2)
        });
        let looks_grid = pair_queue
            || !binary_square
                && (["grid", "board", "maze", "image", "matrix"]
                    .iter()
                    .any(|w| name.to_lowercase().contains(w))
                    || rectangular
                        && mat.len() != mat[0].len()
                        && mat
                            .iter()
                            .flatten()
                            .all(|v| v.parse::<i64>().is_ok_and(|x| (0..=2).contains(&x))));
        if view_grid {
            return Some(int_matrix_scene(&mat, true, name));
        }
        if view_graph && all_int {
            return Some(int_matrix_scene(&mat, false, name));
        }
        if is_char_matrix(c) && rectangular {
            return Some(int_matrix_scene(&mat, true, name));
        }
        if all_int {
            return Some(int_matrix_scene(&mat, looks_grid, name));
        }
    }
    if !view_grid {
        for c in &cs {
            if let Some(mut g) = heap_scene(c) {
                if max_expanded_nodes == 0 {
                    g.nodes.clear()
                }
                return Some(g);
            }
        }
    }
    let _ = source;
    None
}

/// Puts what [`subject`] found over what the history guessed from names.
fn settle(g: &mut GraphScene) {
    if let Some(at) = g.at.take() {
        g.overlays.current = at
    }
    if let Some((name, values)) = g.degrees.take().filter(|_| g.dist.is_empty()) {
        g.dist_name = Some(name);
        g.dist = values
            .into_iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v))
            .collect()
    }
    if let Some(done) = g.finished.take() {
        g.overlays.order = done.iter().cloned().zip(1..).collect();
        if g.overlays.visited.is_empty() {
            g.overlays.visited = done
        }
    }
}

/// Rows of neighbours.
fn list_scene(rows: &[Vec<String>]) -> GraphScene {
    let mut g = GraphScene::empty(GraphKind::Adjlist);
    g.nodes = graph_nodes(rows.len());
    for (i, row) in rows.iter().enumerate() {
        for to in row {
            let mut e = edge(i.to_string(), to.clone(), true);
            e.dangling = Some(!to.parse::<usize>().is_ok_and(|t| t < rows.len()));
            g.edges.push(e)
        }
    }
    g
}

/// Pointer structures take priority over array-family detectors.
pub fn graph_at(s: &Session, step: usize) -> Option<GraphScene> {
    graph_as(s, step, "auto")
}
pub fn graph_as(s: &Session, step: usize, mode: &str) -> Option<GraphScene> {
    // The kind that `auto` has chosen is the same picture by its own name.
    if !s.as_site() && mode != "auto" {
        let chosen = graph_as(s, step, "auto");
        if let Some(g) = chosen.filter(|g| (g.kind == GraphKind::Grid) == (mode == "grid")) {
            return Some(g);
        }
    }
    let mem = s.model_at(step, &mut Default::default());
    if !s.as_site() && mode == "auto" {
        let linked = || {
            let shapes = super::shapes::shapes_in(&mem, s.shape_info(), step);
            Some((pointer_scene(&shapes)?, shapes))
        };
        let (mut g, shapes) = subject::scene_at(s, step, linked)?;
        s.graph_history().bind(s, step, &mem, &mut g, &shapes);
        settle(&mut g);
        return Some(g);
    }
    let shapes = if mode == "grid" {
        vec![]
    } else {
        super::shapes::shapes_in(&mem, s.shape_info(), step)
    };
    let mut scene =
        pointer_scene(&shapes).or_else(|| build_graph_scene(&mem, s.source(), mode, 100_000))?;
    s.graph_history().bind(s, step, &mem, &mut scene, &shapes);
    Some(scene)
}
