use crate::analysis::dp::{
    count_subscripts, keyed_read, self_ref_before_write, statement_at_exec_line, DpWrite,
    TrackedTable,
};
use crate::model::{Cell, Kind, VisualMemory};
use crate::session::Session;
use std::collections::{HashMap, HashSet};
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyedTrack {
    pub base: TrackedTable,
    pub key_order: Vec<String>,
}
pub fn project_pairs(cell: &Cell, mem: &VisualMemory) -> HashMap<String, String> {
    ordered_pairs(cell, mem).into_iter().collect()
}
fn ordered_pairs(cell: &Cell, mem: &VisualMemory) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Some(kids) = cell.children else {
        return out;
    };
    for pair in mem.cells.cells(kids) {
        if pair
            .container_kind
            .is_none_or(|k| mem.cells.get(k) != "pair")
        {
            continue;
        }
        let Some(r) = pair.children else { continue };
        let vals = mem.cells.cells(r);
        if vals.len() >= 2 {
            out.push((
                mem.cells.get(vals[0].display_value).to_owned(),
                mem.cells.get(vals[1].display_value).to_owned(),
            ));
        }
    }
    out
}
pub fn collect_keyed_writes(
    s: &Session,
    lines: &[String],
    statements: &[String],
) -> HashMap<String, KeyedTrack> {
    let mut tracked = HashMap::new();
    let (mut last, mut seen) = (HashMap::<String, String>::new(), HashSet::new());
    let mut arena = crate::model::CellArena::default();
    let mut watch = super::delta::Watch::default();
    for step in 0..s.rows() {
        if watch.read_changes(s, step, &mut HashMap::new()) {
            continue;
        }
        let mem = s.model_at(step, &mut arena);
        watch.refresh(&mem, None);
        let mut cells = Vec::new();
        for root in roots(&mem) {
            find_maps(root, &mem, &mut cells)
        }
        for (id, name, values) in cells {
            let was_seen = seen.contains(&id);
            seen.insert(id.clone());
            let mut changed = Vec::new();
            for (k, v) in values {
                let composite = format!("{id}::{k}");
                let prev = last.insert(composite, v.clone());
                if (prev.is_some() || was_seen) && prev.as_deref() != Some(&v) {
                    changed.push((k, v));
                }
            }
            if changed.is_empty() {
                continue;
            }
            let entry = tracked.entry(id.clone()).or_insert_with(|| KeyedTrack {
                base: TrackedTable {
                    cell_id: id.clone(),
                    name: name.clone(),
                    keyed: true,
                    ..Default::default()
                },
                key_order: vec![],
            });
            for (k, _) in changed {
                if !entry.key_order.contains(&k) {
                    entry.key_order.push(k.clone())
                }
                let key_i = entry.key_order.iter().position(|x| x == &k).unwrap();
                entry.base.writes.push(DpWrite {
                    step,
                    coord: vec![key_i as i64],
                });
            }
            entry.base.max_dims = vec![entry.key_order.len()];
            entry.base.write_steps.insert(step);
            let idx = step.saturating_sub(1);
            let line = s.row(idx).line;
            let text = statement_at_exec_line(lines, statements, line);
            let self_ref = count_subscripts(&text, &name) >= 2
                || self_ref_before_write(s, idx, lines, statements, &name, keyed_read);
            if self_ref {
                entry.base.self_ref_steps.insert(step);
            }
            let row = s.row(idx);
            entry.base.write_depths.insert(row.frames.len());
            if let Some(f) = row.frames.last() {
                entry.base.write_funcs.insert(f.name.to_string());
                if self_ref {
                    entry.base.self_ref_funcs.insert(f.name.to_string());
                }
            }
        }
        arena = mem.into_arena();
    }
    for track in tracked.values_mut() {
        track.base.key_order.clone_from(&track.key_order);
    }
    tracked
}
fn roots(m: &VisualMemory) -> Vec<u32> {
    let mut v = (m.globals.start..m.globals.start + m.globals.len).collect::<Vec<_>>();
    for f in &m.frames {
        v.extend(f.cells.start..f.cells.start + f.cells.len)
    }
    v.extend(m.heap.start..m.heap.start + m.heap.len);
    v
}
type MapSnapshot = (String, String, Vec<(String, String)>);
fn find_maps(id: u32, m: &VisualMemory, out: &mut Vec<MapSnapshot>) {
    let c = m.cells.cell(id);
    if c.container_kind
        .is_some_and(|k| matches!(m.cells.get(k), "map" | "unordered_map"))
    {
        out.push((
            m.cells.get(c.id).to_owned(),
            m.cells.get(c.name).to_owned(),
            ordered_pairs(c, m),
        ));
        return;
    }
    if c.kind == Kind::Container {
        if let Some(r) = c.children {
            for i in r.indices() {
                find_maps(i as u32, m, out)
            }
        }
    } else if let Some(r) = c.children {
        for i in r.indices() {
            find_maps(i as u32, m, out)
        }
    }
}
