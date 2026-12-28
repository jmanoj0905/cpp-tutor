//! Which cells have a chars chip: a string, and a list of nothing but strings.
use engine::model::{Cell, CellRange, VisualMemory};

const STRING: &str = "string";
const SEQUENCES: &[&str] = &[
    "vector",
    "deque",
    "list",
    "forward_list",
    "array",
    "set",
    "multiset",
    "unordered_set",
    "unordered_multiset",
    "stack",
    "queue",
    "priority_queue",
];

fn text(mem: &VisualMemory, s: engine::model::Str) -> &str {
    mem.cells.get(s)
}
fn is_string(mem: &VisualMemory, c: &Cell) -> bool {
    c.container_kind.is_some_and(|k| text(mem, k) == STRING)
}
fn children(c: &Cell) -> CellRange {
    c.children.filter(|r| r.len > 0).unwrap_or_default()
}
/// Keep the arena range in the frame. Only a click needs owned ids.
pub(crate) fn toggle_range(mem: &VisualMemory, index: u32) -> Option<CellRange> {
    let c = mem.cells.cell(index);
    if is_string(mem, c) {
        return Some(CellRange {
            start: index,
            len: 1,
        });
    }
    let kind = c.container_kind.map(|k| text(mem, k))?;
    let kids = children(c);
    (SEQUENCES.contains(&kind)
        && kids.len > 0
        && mem.cells.cells(kids).iter().all(|c| is_string(mem, c)))
    .then_some(kids)
}

/// Cell ids controlled by the toggle on the indexed cell (a string itself,
/// or every member of a homogeneous sequence of strings).
pub fn toggle_ids(mem: &VisualMemory, index: u32) -> Vec<String> {
    mem.cells
        .cells(toggle_range(mem, index).unwrap_or_default())
        .iter()
        .map(|c| text(mem, c.id).to_owned())
        .collect()
}
