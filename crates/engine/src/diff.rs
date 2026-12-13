//! Step-to-step changes in the visible memory tree.

use crate::decode::CellId;
use crate::model::{CellRange, VisualMemory};
use std::collections::{HashMap, HashSet};

/// Changed leaf values and composite headers whose summaries changed.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ChangedSet {
    pub cells: HashSet<CellId>,
    pub headers: HashSet<CellId>,
}

/// Find changed values by stable logical cell id.
///
/// Children own their changes: a changed leaf highlights that leaf only.
/// Composite cells with changed summaries are reported separately so a view
/// can tint just their header.
pub fn changed(prev: Option<&VisualMemory>, cur: &VisualMemory) -> ChangedSet {
    let Some(prev) = prev else {
        return ChangedSet::default();
    };

    let mut previous = HashMap::with_capacity(prev.cells.len());
    collect(prev, &mut previous);
    let mut out = ChangedSet::default();
    visit_memory(
        cur,
        |cell_id, stable_id, has_children, value| match previous.get(stable_id) {
            Some((old_children, old_value)) if *old_value != value => {
                if has_children || *old_children {
                    out.headers.insert(cell_id);
                } else {
                    out.cells.insert(cell_id);
                }
            }
            None if !has_children => {
                out.cells.insert(cell_id);
            }
            _ => {}
        },
    );
    out
}

fn collect<'a>(memory: &'a VisualMemory, out: &mut HashMap<&'a str, (bool, &'a str)>) {
    visit_memory(memory, |_, stable_id, has_children, value| {
        out.insert(stable_id, (has_children, value));
    });
}

fn visit_memory<'a>(
    memory: &'a VisualMemory,
    mut visit: impl FnMut(CellId, &'a str, bool, &'a str),
) {
    visit_range(memory, memory.globals, &mut visit);
    for frame in &memory.frames {
        visit_range(memory, frame.cells, &mut visit);
    }
    visit_range(memory, memory.heap, &mut visit);
}

fn visit_range<'a>(
    memory: &'a VisualMemory,
    range: CellRange,
    visit: &mut impl FnMut(CellId, &'a str, bool, &'a str),
) {
    for index in range.indices() {
        let cell = &memory.cells.all_cells()[index];
        let has_children = cell.children.is_some_and(|children| children.len > 0);
        visit(
            index as CellId,
            memory.cells.get(cell.id),
            has_children,
            memory.cells.get(cell.display_value),
        );
        if let Some(children) = cell.children {
            visit_range(memory, children, visit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CellRange, Kind};

    fn scalar(id: &str, value: &str) -> VisualMemory {
        let mut memory = VisualMemory::default();
        let range = memory.cells.alloc(1);
        let id = memory.cells.str(id);
        let value = memory.cells.str(value);
        memory.cells.cell_mut(range.start).id = id;
        memory.cells.cell_mut(range.start).display_value = value;
        memory.cells.cell_mut(range.start).kind = Kind::Scalar;
        memory.globals = range;
        memory
    }

    fn composite(summary: &str, value: &str) -> VisualMemory {
        let mut memory = VisualMemory::default();
        let range = memory.cells.alloc(2);
        let parent_id = memory.cells.str("vector-v");
        let parent_value = memory.cells.str(summary);
        let child_id = memory.cells.str("vector-v[0]");
        let child_value = memory.cells.str(value);
        memory.cells.cell_mut(range.start).id = parent_id;
        memory.cells.cell_mut(range.start).display_value = parent_value;
        memory.cells.cell_mut(range.start).children = Some(CellRange {
            start: range.start + 1,
            len: 1,
        });
        memory.cells.cell_mut(range.start).kind = Kind::Container;
        memory.cells.cell_mut(range.start + 1).id = child_id;
        memory.cells.cell_mut(range.start + 1).display_value = child_value;
        memory.globals = CellRange {
            start: range.start,
            len: 1,
        };
        memory
    }

    #[test]
    fn marks_a_changed_scalar_leaf() {
        let before = scalar("x", "1");
        let after = scalar("x", "2");
        let changes = changed(Some(&before), &after);
        assert!(changes.headers.is_empty());
        assert_eq!(changes.cells, HashSet::from([0]));
    }

    #[test]
    fn unchanged_values_are_not_marked() {
        let before = scalar("x", "1");
        let after = scalar("x", "1");
        assert_eq!(changed(Some(&before), &after), ChangedSet::default());
    }

    #[test]
    fn first_step_has_no_changes() {
        let after = scalar("x", "1");
        assert_eq!(changed(None, &after), ChangedSet::default());
    }

    #[test]
    fn newly_appeared_leaf_is_marked() {
        let before = VisualMemory::default();
        let after = scalar("x", "1");
        assert_eq!(changed(Some(&before), &after).cells, HashSet::from([0]));
    }

    #[test]
    fn a_changed_container_child_does_not_tint_the_container() {
        let before = composite("3 elements", "1");
        let after = composite("3 elements", "2");
        let changes = changed(Some(&before), &after);
        assert_eq!(changes.cells, HashSet::from([1]));
        assert!(changes.headers.is_empty());
    }

    #[test]
    fn a_changed_composite_summary_tints_only_its_header() {
        let before = composite("3 elements", "1");
        let after = composite("4 elements", "1");
        let changes = changed(Some(&before), &after);
        assert_eq!(changes.headers, HashSet::from([0]));
        assert!(changes.cells.is_empty());
    }

    fn indexed_container(root: &str, values: &[&str]) -> VisualMemory {
        let mut memory = VisualMemory::default();
        let range = memory.cells.alloc(values.len() as u32 + 1);
        let root_id = memory.cells.str(&format!("stack-f1-{root}"));
        let summary = memory.cells.str(&format!("{} elements", values.len()));
        memory.cells.cell_mut(range.start).id = root_id;
        memory.cells.cell_mut(range.start).display_value = summary;
        memory.cells.cell_mut(range.start).kind = Kind::Container;
        memory.cells.cell_mut(range.start).children = Some(CellRange {
            start: range.start + 1,
            len: values.len() as u32,
        });
        for (i, value) in values.iter().enumerate() {
            let id = memory.cells.str(&format!("stack-f1-{root}-{i}"));
            let value = memory.cells.str(value);
            let cell = memory.cells.cell_mut(range.start + 1 + i as u32);
            cell.id = id;
            cell.display_value = value;
        }
        memory.globals = CellRange {
            start: range.start,
            len: 1,
        };
        memory
    }

    macro_rules! child_change_case {
        ($name:ident, $root:literal, $old:expr, $new:expr, $index:expr) => {
            #[test]
            fn $name() {
                let before = indexed_container($root, &$old);
                let after = indexed_container($root, &$new);
                let changes = changed(Some(&before), &after);
                assert_eq!(changes.cells, HashSet::from([1 + $index]));
                assert!(changes.headers.is_empty());
            }
        };
    }

    #[test]
    fn marks_only_the_changed_struct_child() {
        let before = indexed_container("s", &["1", "5"]);
        let after = indexed_container("s", &["2", "5"]);
        let changes = changed(Some(&before), &after);
        assert_eq!(changes.cells, HashSet::from([1]));
        assert!(changes.headers.is_empty());
    }

    child_change_case!(
        marks_only_the_moved_vector_buffer_logical_element,
        "v",
        ["1", "2", "3"],
        ["1", "9", "3"],
        1
    );
    child_change_case!(
        marks_only_the_array_element,
        "a",
        ["1", "2", "3"],
        ["1", "9", "3"],
        1
    );
    child_change_case!(
        marks_only_the_vector_bool_bit,
        "vb",
        ["false", "true", "false", "false"],
        ["false", "true", "true", "false"],
        2
    );
    child_change_case!(
        marks_only_the_moved_deque_chunk_logical_element,
        "d",
        ["10", "20", "30"],
        ["10", "99", "30"],
        1
    );
    child_change_case!(
        marks_only_the_stack_element_after_reparenting,
        "st",
        ["1", "2", "3"],
        ["1", "99", "3"],
        1
    );
    child_change_case!(
        marks_only_the_queue_element_after_reparenting,
        "q",
        ["10", "20", "30"],
        ["10", "77", "30"],
        1
    );
    child_change_case!(
        marks_only_the_priority_queue_element_after_reparenting,
        "pq",
        ["9", "5", "1"],
        ["9", "6", "1"],
        1
    );
    child_change_case!(marks_only_the_pair_member, "pr", ["1", "2"], ["1", "9"], 1);
    child_change_case!(
        marks_only_the_string_character,
        "s",
        ["a", "b", "c"],
        ["a", "x", "c"],
        1
    );
    child_change_case!(
        marks_only_the_bitset_bit,
        "bs",
        ["true", "false", "true", "false"],
        ["true", "true", "true", "false"],
        1
    );
    child_change_case!(
        marks_only_the_list_element_and_not_its_siblings,
        "l",
        ["1", "2", "3"],
        ["1", "2", "99"],
        2
    );
    child_change_case!(
        marks_only_the_forward_list_element,
        "fl",
        ["4", "5", "6"],
        ["4", "99", "6"],
        1
    );
    child_change_case!(
        marks_only_the_set_child,
        "s",
        ["1", "2", "3"],
        ["1", "9", "3"],
        1
    );
    child_change_case!(
        marks_only_the_multiset_child,
        "ms",
        ["1", "1", "2"],
        ["1", "9", "2"],
        1
    );
    child_change_case!(
        marks_only_the_map_value_member,
        "m",
        ["10", "20"],
        ["10", "99"],
        1
    );
    child_change_case!(
        marks_only_the_multimap_value_member,
        "mm",
        ["10", "11"],
        ["10", "99"],
        1
    );
    child_change_case!(
        marks_only_the_unordered_set_child,
        "us",
        ["7", "8"],
        ["7", "9"],
        1
    );
    child_change_case!(
        marks_only_the_unordered_multiset_child,
        "ums",
        ["7", "7"],
        ["7", "9"],
        1
    );
    child_change_case!(
        marks_only_the_unordered_map_value_member,
        "um",
        ["10", "20"],
        ["10", "99"],
        1
    );
    child_change_case!(
        marks_only_the_unordered_multimap_value_member,
        "umm",
        ["10", "11"],
        ["10", "99"],
        1
    );

    #[test]
    fn marks_a_changed_heap_leaf() {
        let mut before = scalar("heap-heap-0x100", "7");
        before.globals = CellRange::default();
        before.heap = CellRange { start: 0, len: 1 };
        let mut after = scalar("heap-heap-0x100", "8");
        after.globals = CellRange::default();
        after.heap = CellRange { start: 0, len: 1 };
        assert_eq!(changed(Some(&before), &after).cells, HashSet::from([0]));
    }
}
