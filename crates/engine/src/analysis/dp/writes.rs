use crate::analysis::dp::{count_subscripts, is_assignment_lhs, statement_at_exec_line, Coord};
use crate::model::{Cell, Kind, VisualMemory};
use crate::session::Session;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpWrite {
    pub step: usize,
    pub coord: Coord,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrackedTable {
    pub cell_id: String,
    pub name: String,
    pub max_dims: Vec<usize>,
    pub writes: Vec<DpWrite>,
    pub write_steps: HashSet<usize>,
    pub self_ref_steps: HashSet<usize>,
    pub write_depths: HashSet<usize>,
    pub write_funcs: HashSet<String>,
    pub self_ref_funcs: HashSet<String>,
    pub keyed: bool,
    pub key_order: Vec<String>,
}
pub type ReadMatcher = fn(&str, &str) -> bool;
pub fn subscript_read(text: &str, name: &str) -> bool {
    count_subscripts(text, name) > 0
}
pub fn keyed_read(text: &str, name: &str) -> bool {
    subscript_read(text, name)
        || ["count", "find"].iter().any(|method| {
            text.contains(&format!("{name}.{method}( "))
                || text.contains(&format!("{name}.{method}("))
        })
}

pub fn collect_writes(
    s: &Session,
    lines: &[String],
    statements: &[String],
) -> HashMap<String, TrackedTable> {
    let mut tracked = HashMap::new();
    let mut last_value: HashMap<String, String> = HashMap::new();
    let mut arena = crate::model::CellArena::default();
    let mut watch = super::delta::Watch::default();
    let mut arrays = HashMap::new();
    for step in 0..s.rows() {
        let mut leaves = HashMap::new();
        if !watch.read_changes(s, step, &mut leaves) {
            let mem = s.model_at(step, &mut arena);
            arrays.clear();
            leaves.clear();
            for root in roots(&mem) {
                visit_array(root, &mem, &mut leaves, &mut arrays);
            }
            watch.refresh(&mem, Some(&leaves));
            arena = mem.into_arena();
        }
        if leaves.is_empty() {
            continue;
        }
        let mut written: HashMap<String, Vec<Coord>> = HashMap::new();
        for (id, (array_id, coord, value)) in leaves {
            let prev = last_value.insert(id, value.clone());
            if prev.as_deref().is_some_and(|v| v != value) && value != "<UNINITIALIZED>" {
                written.entry(array_id).or_default().push(coord);
            }
        }
        let mut written = written.into_iter().collect::<Vec<_>>();
        written.sort_by(|a, b| a.0.cmp(&b.0));
        for (array_id, mut coords) in written {
            coords.sort();
            let Some((name, dims)) = arrays.get(&array_id) else {
                continue;
            };
            let t = tracked
                .entry(array_id.clone())
                .or_insert_with(|| TrackedTable {
                    cell_id: array_id.clone(),
                    name: name.clone(),
                    ..Default::default()
                });
            t.max_dims = max_dims(&t.max_dims, dims);
            for coord in coords.iter() {
                t.writes.push(DpWrite {
                    step,
                    coord: coord.clone(),
                });
            }
            t.write_steps.insert(step);
            let write_idx = step.saturating_sub(1);
            let row = s.row(write_idx);
            let line = if step == 0 {
                row.line
            } else {
                s.row(step - 1).line
            };
            let text = statement_at_exec_line(lines, statements, line);
            let mut self_ref = count_subscripts(&text, name) >= 2;
            if !self_ref {
                self_ref =
                    self_ref_before_write(s, write_idx, lines, statements, name, subscript_read);
            }
            if self_ref {
                t.self_ref_steps.insert(step);
            }
            let prev = s.row(write_idx);
            t.write_depths.insert(prev.frames.len());
            if let Some(frame) = prev.frames.last() {
                t.write_funcs.insert(frame.name.clone());
                if self_ref {
                    t.self_ref_funcs.insert(frame.name.clone());
                }
            }
        }
    }
    tracked
}

pub fn self_ref_before_write(
    s: &Session,
    write_idx: usize,
    lines: &[String],
    statements: &[String],
    name: &str,
    matcher: ReadMatcher,
) -> bool {
    if write_idx < 1 {
        return false;
    }
    let Some(frame) = s.row(write_idx).frames.last() else {
        return false;
    };
    let id = frame.frame_id;
    for j in (0..write_idx).rev() {
        let row = s.row(j);
        if !row.frames.iter().any(|f| f.frame_id == id) {
            break;
        }
        let Some(top) = row.frames.last() else {
            continue;
        };
        if top.frame_id != id {
            continue;
        }
        let text = statement_at_exec_line(lines, statements, row.line);
        if !is_control_statement(&text) || is_assignment_lhs(&text, name) {
            continue;
        }
        if text.contains("return") {
            if returns_own_subscript(&text, name) {
                return true;
            } else {
                continue;
            }
        }
        if matcher(&text, name) {
            return true;
        }
    }
    false
}
pub fn is_control_statement(text: &str) -> bool {
    let t = text.trim_start();
    ["if", "while", "for", "return"]
        .iter()
        .any(|p| t.starts_with(p))
        || text.contains('?')
}
fn returns_own_subscript(text: &str, name: &str) -> bool {
    text.split_once("return")
        .is_some_and(|(_, tail)| tail.trim_start().starts_with(&format!("{name}[")))
}
fn max_dims(a: &[usize], b: &[usize]) -> Vec<usize> {
    (0..a.len().max(b.len()))
        .map(|i| {
            a.get(i)
                .copied()
                .unwrap_or(0)
                .max(b.get(i).copied().unwrap_or(0))
        })
        .collect()
}
fn roots(mem: &VisualMemory) -> Vec<u32> {
    let mut out = mem
        .cells
        .cells(mem.globals)
        .iter()
        .enumerate()
        .map(|(i, _)| mem.globals.start + i as u32)
        .collect::<Vec<_>>();
    for f in &mem.frames {
        out.extend((f.cells.start..f.cells.start + f.cells.len).into_iter())
    }
    out.extend(mem.heap.start..mem.heap.start + mem.heap.len);
    out
}
fn visit_array(
    id: u32,
    mem: &VisualMemory,
    leaves: &mut HashMap<String, (String, Coord, String)>,
    arrays: &mut HashMap<String, (String, Vec<usize>)>,
) {
    let c = mem.cells.cell(id);
    if is_array(c, &mem.cells) {
        if let Some(dims) = register_leaves(c, mem, leaves) {
            arrays.insert(
                mem.cells.get(c.id).to_owned(),
                (mem.cells.get(c.name).to_owned(), dims),
            );
        }
        return;
    }
    if let Some(kids) = c.children {
        for child in kids.indices() {
            visit_array(child as u32, mem, leaves, arrays)
        }
    }
}
fn is_array(c: &Cell, a: &crate::model::CellArena) -> bool {
    c.kind == Kind::Array || c.container_kind.is_some_and(|k| a.get(k) == "vector")
}
fn register_leaves(
    c: &Cell,
    mem: &VisualMemory,
    out: &mut HashMap<String, (String, Coord, String)>,
) -> Option<Vec<usize>> {
    let kids = c.children?;
    let xs = mem.cells.cells(kids);
    if xs.is_empty() {
        return None;
    }
    let id = mem.cells.get(c.id).to_owned();
    if xs.iter().all(|x| x.children.is_none_or(|r| r.len == 0)) {
        for (i, k) in xs.iter().enumerate() {
            out.insert(
                mem.cells.get(k.id).to_owned(),
                (
                    id.clone(),
                    vec![i as i64],
                    mem.cells.get(k.display_value).to_owned(),
                ),
            );
        }
        return Some(vec![xs.len()]);
    }
    if xs.iter().all(|x| {
        is_array(x, &mem.cells)
            && x.children.is_some_and(|r| {
                mem.cells
                    .cells(r)
                    .iter()
                    .all(|z| z.children.is_none_or(|r| r.len == 0))
            })
    }) {
        let mut cols = 0;
        for (i, row) in xs.iter().enumerate() {
            for (j, k) in mem.cells.cells(row.children.unwrap()).iter().enumerate() {
                out.insert(
                    mem.cells.get(k.id).to_owned(),
                    (
                        id.clone(),
                        vec![i as i64, j as i64],
                        mem.cells.get(k.display_value).to_owned(),
                    ),
                );
                cols = cols.max(j + 1);
            }
        }
        return Some(vec![xs.len(), cols]);
    }
    None
}
