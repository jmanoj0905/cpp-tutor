//! Watch logical table slots until their storage or scope changes. A structural
//! change rebuilds the address index, but never resets the logical value log.
use super::Coord;
use crate::{
    memory::Access,
    model::{Addr, Cell, Kind, VisualMemory},
    Session,
};
use std::collections::{HashMap, HashSet};

type Leaves = HashMap<String, (String, Coord, String)>;
#[derive(Default)]
pub(super) struct Watch {
    structural: HashSet<u64>,
    slots: HashMap<u64, Vec<Slot>>,
    uncertain: bool,
}
struct Slot {
    address: u64,
    id: String,
    table: String,
    coord: Coord,
}

impl Watch {
    pub(super) fn refresh(&mut self, m: &VisualMemory, leaves: Option<&Leaves>) {
        self.structural.clear();
        self.slots.clear();
        self.uncertain = false;
        for range in [m.globals, m.heap]
            .into_iter()
            .chain(m.frames.iter().map(|f| f.cells))
        {
            for cell in m.cells.cells(range) {
                self.visit(m, cell, leaves, false);
            }
        }
    }
    fn visit(&mut self, m: &VisualMemory, c: &Cell, leaves: Option<&Leaves>, inside_map: bool) {
        let kind = c.container_kind.map(|k| m.cells.get(k));
        let map = inside_map || matches!(kind, Some("map" | "unordered_map"));
        let id = m.cells.get(c.id);
        let leaf = leaves.and_then(|ls| ls.get(id));
        let is_pointer =
            c.kind == Kind::Reference || c.ty.is_some_and(|t| m.cells.get(t) == "pointer");
        // Observe container headers (size, root, buckets, capacity), pointer
        // targets, and keyed payloads. Reallocation/free always invalidates
        // this plan, even if the allocator reuses an address.
        if map || is_pointer || leaf.is_some() || c.kind == Kind::Container {
            if let Some(Addr::Num(address)) = c.address {
                let line = address & !63;
                if let Some((table, coord, _)) = leaf.filter(|_| {
                    !map && c.kind == Kind::Scalar
                        && c.ty.is_some_and(|t| m.cells.get(t) == "int")
                        && address - line <= 60
                }) {
                    self.slots.entry(line).or_default().push(Slot {
                        address,
                        id: id.into(),
                        table: table.clone(),
                        coord: coord.clone(),
                    });
                } else {
                    self.structural.insert(line);
                    let bytes = if c.kind == Kind::Container { 128 } else { 16 };
                    for offset in (64..=bytes + 63).step_by(64) {
                        if line.saturating_add(offset) < address.saturating_add(bytes) {
                            self.structural.insert(line.saturating_add(offset));
                        }
                    }
                }
            } else if leaf.is_some() || map || c.kind == Kind::Container {
                self.uncertain = true;
            }
        }
        if let Some(range) = c.children {
            for x in m.cells.cells(range) {
                self.visit(m, x, leaves, map);
            }
        }
    }
    /// False requests the full decoder, e.g. for shape changes, uninitialized
    /// byte patterns, and non-integer slot types that require type formatting.
    pub(super) fn read_changes(&self, s: &Session, step: usize, out: &mut Leaves) -> bool {
        if step == 0 || self.uncertain || !s.same_scope(step) {
            return false;
        }
        let a = s.row(step - 1).raw as usize;
        let b = s.row(step).raw as usize;
        let trace = s.trace();
        if trace.allocations_between(a, b).next().is_some() {
            return false;
        }
        let mut dirty = HashSet::new();
        for raw in a + 1..=b {
            for line in trace.dirty_lines(raw) {
                if self.structural.contains(line) {
                    return false;
                }
                if self.slots.contains_key(line) {
                    dirty.insert(*line);
                }
            }
        }
        if dirty.is_empty() {
            return true;
        }
        let mem = trace.seek(b);
        for line in dirty {
            for slot in &self.slots[&line] {
                let mut bytes = [0; 4];
                if mem.read(slot.address, &mut bytes) != Access::Ok {
                    return false;
                }
                out.insert(
                    slot.id.clone(),
                    (
                        slot.table.clone(),
                        slot.coord.clone(),
                        i32::from_le_bytes(bytes).to_string(),
                    ),
                );
            }
        }
        true
    }
}
