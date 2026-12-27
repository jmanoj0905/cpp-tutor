use super::code::{Code, ControlReads};
use super::writes::add;
use crate::analysis::dp::{count_subscripts, keyed_read, DpWrite, TrackedTable};
use crate::analysis::Stop;
use crate::fxhash::FxHashMap;
use crate::model::{Cell, Kind, VisualMemory};
use crate::session::Session;
use crate::stream::{Change, ModelStream, SLOTS};
use std::collections::HashMap;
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
/// What was last compared under a map's id.
struct Compared {
    /// The slot, the row of its full decode, and which map there.
    from: (usize, usize, usize),
    values: FxHashMap<String, String>,
}
pub fn collect_keyed_writes(
    s: &Session,
    lines: &[String],
    statements: &[String],
) -> HashMap<String, KeyedTrack> {
    collect_keyed_writes_until(s, lines, statements, &Stop::default()).expect("nothing stops it")
}

/// [`collect_keyed_writes`], or `None` once stopped.
pub fn collect_keyed_writes_until(
    s: &Session,
    lines: &[String],
    statements: &[String],
    stop: &Stop,
) -> Option<HashMap<String, KeyedTrack>> {
    let code = Code::new(lines, statements);
    let mut control = ControlReads::new(&code, keyed_read);
    let mut twice: HashMap<(i32, String), bool> = HashMap::new();
    let mut tracked: HashMap<String, KeyedTrack> = HashMap::new();
    // First position of each key of each map.
    let mut positions: HashMap<String, FxHashMap<String, usize>> = HashMap::new();
    let mut last: HashMap<String, Compared> = HashMap::new();
    // A followed row changes no map: every byte of one counts as shape.
    let mut maps: [Vec<MapSnapshot>; SLOTS] = Default::default();
    let mut made = [0; SLOTS];
    let mut stream = ModelStream::new(s);
    let mut slot = None;
    for step in 0..s.rows() {
        let whole = stream.advance_until(step, stop)? == Change::Whole;
        let now = stream.slot();
        if whole {
            maps[now].clear();
            made[now] = step;
            let mem = stream.model();
            for root in roots(mem) {
                find_maps(root, mem, &mut maps[now])
            }
        } else if slot == Some(now) {
            continue;
        }
        slot = Some(now);
        // Two maps with one id: compare them all, in order.
        for (at, (id, name, values)) in maps[now].iter().enumerate() {
            let from = (now, made[now], at);
            let mut changed = Vec::new();
            match last.get_mut(id) {
                Some(old) if old.from == from => continue,
                Some(old) => {
                    old.from = from;
                    for (k, v) in values {
                        if old.values.get(k) != Some(v) {
                            old.values.insert(k.clone(), v.clone());
                            changed.push(k);
                        }
                    }
                }
                None => {
                    // A key shown twice changes as it is read.
                    let mut first = FxHashMap::default();
                    for (k, v) in values {
                        if first
                            .insert(k.clone(), v.clone())
                            .is_some_and(|old| old != *v)
                        {
                            changed.push(k);
                        }
                    }
                    let first = Compared {
                        from,
                        values: first,
                    };
                    last.insert(id.clone(), first);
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
            let positions = positions.entry(id.clone()).or_default();
            for k in changed {
                let key_i = match positions.get(k) {
                    Some(&i) => i,
                    None => {
                        let i = entry.key_order.len();
                        entry.key_order.push(k.clone());
                        positions.insert(k.clone(), i);
                        i
                    }
                };
                entry.base.writes.push(DpWrite {
                    step,
                    coord: vec![key_i as i64],
                });
            }
            entry.base.max_dims = vec![entry.key_order.len()];
            entry.base.write_steps.insert(step);
            let idx = step.saturating_sub(1);
            let row = s.row(idx);
            let self_ref = *twice
                .entry((row.line, name.clone()))
                .or_insert_with(|| count_subscripts(code.text(row.line), name) >= 2)
                || control.before_write(s, idx, name);
            if self_ref {
                entry.base.self_ref_steps.insert(step);
            }
            entry.base.write_depths.insert(row.frames.len());
            if let Some(f) = row.frames.last() {
                add(&mut entry.base.write_funcs, &f.name);
                if self_ref {
                    add(&mut entry.base.self_ref_funcs, &f.name);
                }
            }
        }
    }
    for track in tracked.values_mut() {
        track.base.key_order.clone_from(&track.key_order);
    }
    Some(tracked)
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
