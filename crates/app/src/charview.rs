//! Presentational re-labeling for string cells, matching `viz/charView.ts`.
use engine::model::{Cell, CellRange, VisualMemory};
use std::collections::HashSet;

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

/// Toggle the cell or sequence whose stable id is `id`.
pub fn toggle(mem: &VisualMemory, id: &str, on: &mut HashSet<String>) {
    let index = mem
        .cells
        .all_cells()
        .iter()
        .position(|c| text(mem, c.id) == id)
        .map(|i| i as u32);
    let Some(index) = index else {
        return;
    };
    let ids = toggle_ids(mem, index);
    if ids.is_empty() {
        return;
    }
    let turn_off = ids.iter().all(|key| on.contains(key));
    for key in ids {
        if turn_off {
            on.remove(&key);
        } else {
            on.insert(key);
        }
    }
}

/// Apply the requested ids to the model. The underlying logical children and
/// their stable ids remain unchanged; only string presentation fields flip.
pub fn apply(mem: &mut VisualMemory, on: &HashSet<String>) {
    if on.is_empty() {
        return;
    }
    // Process the headers before changing any child kind. This is a
    // presentation copy made anew from the session on each change.
    for index in 0..mem.cells.len() as u32 {
        let c = *mem.cells.cell(index);
        if is_string(mem, &c) || c.container_kind.is_none() {
            continue;
        }
        let Some(range) = toggle_range(mem, index) else {
            continue;
        };
        if mem
            .cells
            .cells(range)
            .iter()
            .all(|c| on.contains(text(mem, c.id)))
        {
            let mark = mem.cells.mark();
            mem.cells.push_copy(c.container_kind.unwrap());
            mem.cells
                .push_fmt(format_args!("<vector<char>> · {}", range.len));
            let value = mem.cells.since(mark);
            mem.cells.cell_mut(index).display_value = value;
        }
    }
    for index in 0..mem.cells.len() as u32 {
        let c = *mem.cells.cell(index);
        if is_string(mem, &c) && on.contains(text(mem, c.id)) {
            let kind = mem.cells.str("vector");
            let element = mem.cells.str("char");
            let value = mem
                .cells
                .fmt(format_args!("vector<char> · {}", children(&c).len));
            let cell = mem.cells.cell_mut(index);
            cell.container_kind = Some(kind);
            cell.element_type = Some(element);
            cell.display_value = value;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use engine::model::{Kind, Source};
    fn string_mem() -> VisualMemory {
        let mut m = VisualMemory::default();
        let r = m.cells.alloc(3);
        let id = m.cells.str("stack-s");
        let name = m.cells.str("s");
        let value = m.cells.str("\"cat\"");
        let kind = m.cells.str("string");
        let elem = m.cells.str("char");
        let c = m.cells.cell_mut(r.start);
        c.id = id;
        c.name = name;
        c.display_value = value;
        c.container_kind = Some(kind);
        c.element_type = Some(elem);
        c.kind = Kind::Container;
        c.children = Some(CellRange {
            start: r.start + 1,
            len: 2,
        });
        for (i, ch) in ["c", "a"].iter().enumerate() {
            let id = m.cells.str(&format!("stack-s-{i}"));
            let n = m.cells.str(&format!("[{i}]"));
            let v = m.cells.str(ch);
            let c = m.cells.cell_mut(r.start + 1 + i as u32);
            c.id = id;
            c.name = n;
            c.display_value = v;
            c.kind = Kind::Scalar;
            c.source = Source::Stack;
        }
        m.globals = CellRange {
            start: r.start,
            len: 1,
        };
        m
    }
    #[test]
    fn string_header_flips_without_changing_children() {
        let mut m = string_mem();
        let on = HashSet::from(["stack-s".to_owned()]);
        apply(&mut m, &on);
        assert_eq!(
            m.cells.get(m.cells.cell(0).display_value),
            "vector<char> · 2"
        );
        assert_eq!(m.cells.get(m.cells.cell(1).id), "stack-s-0");
    }
    #[test]
    fn string_toggle_ids_include_the_string_only() {
        let m = string_mem();
        assert_eq!(toggle_ids(&m, 0), vec!["stack-s"]);
        assert!(toggle_ids(&m, 1).is_empty());
    }
    #[test]
    fn toggle_turns_a_string_on_and_off() {
        let m = string_mem();
        let mut on = HashSet::new();
        toggle(&m, "stack-s", &mut on);
        assert!(on.contains("stack-s"));
        toggle(&m, "stack-s", &mut on);
        assert!(on.is_empty());
    }
    #[test]
    fn char_view_is_idempotent() {
        let mut m = string_mem();
        let on = HashSet::from(["stack-s".to_owned()]);
        apply(&mut m, &on);
        let once = m.cells.get(m.cells.cell(0).display_value).to_owned();
        apply(&mut m, &on);
        assert_eq!(m.cells.get(m.cells.cell(0).display_value), once);
    }
}
