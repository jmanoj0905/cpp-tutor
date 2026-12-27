//! Step-to-step changes in the visible memory tree.

use crate::decode::CellId;
use crate::fxhash::FxHasher;
use crate::model::{CellRange, VisualMemory};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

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
///
/// Sets, maps and heaps put a new item among the old ones, which only move:
/// their items are found by what they hold. A string that is replaced has
/// changed as a whole, also where the old and new letters agree.
pub fn changed(prev: Option<&VisualMemory>, cur: &VisualMemory) -> ChangedSet {
    let Some(prev) = prev else {
        return ChangedSet::default();
    };
    let mut ids = HashMap::with_capacity(prev.cells.len());
    each_root(prev, |i| collect(prev, i, &mut ids));
    let mut diff = Diff {
        prev,
        cur,
        ids,
        out: ChangedSet::default(),
    };
    each_root(cur, |i| diff.cell(i, Old::SameId));
    diff.out
}

fn each_root(m: &VisualMemory, mut visit: impl FnMut(u32)) {
    let frames = m.frames.iter().map(|f| f.cells);
    for range in std::iter::once(m.globals).chain(frames).chain([m.heap]) {
        range.indices().for_each(|i| visit(i as u32))
    }
}
fn collect<'a>(m: &'a VisualMemory, i: u32, ids: &mut HashMap<&'a str, u32>) {
    ids.insert(m.cells.get(m.cells.cell(i).id), i);
    for k in children(m, i).indices() {
        collect(m, k as u32, ids)
    }
}
fn children(m: &VisualMemory, i: u32) -> CellRange {
    m.cells.cell(i).children.unwrap_or_default()
}
fn value(m: &VisualMemory, i: u32) -> &str {
    m.cells.get(m.cells.cell(i).display_value)
}
/// What a cell and everything in it holds.
fn hash_of(m: &VisualMemory, i: u32) -> u64 {
    fn feed(m: &VisualMemory, i: u32, h: &mut FxHasher) {
        value(m, i).hash(h);
        let c = children(m, i);
        c.len.hash(h);
        c.indices().for_each(|k| feed(m, k as u32, h))
    }
    let mut h = FxHasher::default();
    feed(m, i, &mut h);
    h.finish()
}

/// Where a cell was a step ago.
#[derive(Clone, Copy)]
enum Old {
    /// Under the same id, if there.
    SameId,
    Cell(u32),
    New,
    /// There, but all of it was written.
    Rewritten,
}
/// How the items of a container are told apart.
#[derive(Clone, Copy)]
enum By {
    Value,
    Key,
}

struct Diff<'a> {
    prev: &'a VisualMemory,
    cur: &'a VisualMemory,
    ids: HashMap<&'a str, u32>,
    out: ChangedSet,
}
impl Diff<'_> {
    fn cell(&mut self, i: u32, old: Old) {
        let (prev, cur) = (self.prev, self.cur);
        let now = children(cur, i);
        let was = match old {
            Old::SameId => self.ids.get(cur.cells.get(cur.cells.cell(i).id)).copied(),
            Old::Cell(o) => Some(o),
            Old::New | Old::Rewritten => None,
        };
        let Some(o) = was else {
            if now.len == 0 {
                self.out.cells.insert(i);
            }
            let under = match old {
                Old::Rewritten => old,
                Old::SameId => Old::SameId,
                _ => Old::New,
            };
            return now.indices().for_each(|k| self.cell(k as u32, under));
        };
        let then = children(prev, o);
        let differs = value(prev, o) != value(cur, i);
        if differs {
            if now.len > 0 || then.len > 0 {
                self.out.headers.insert(i);
            } else {
                self.out.cells.insert(i);
            }
        }
        let kind = cur.cells.cell(i).container_kind;
        let by = match kind.map_or("", |k| cur.cells.get(k)) {
            "string" if differs && self.replaced(then, now) => {
                return now
                    .indices()
                    .for_each(|k| self.cell(k as u32, Old::Rewritten));
            }
            "set" | "multiset" | "unordered_set" | "unordered_multiset" | "priority_queue" => {
                Some(By::Value)
            }
            "map" | "multimap" | "unordered_map" | "unordered_multimap" => Some(By::Key),
            _ => None,
        };
        if let Some(by) = by.filter(|_| then.len > 0) {
            return self.items(then, now, by);
        }
        for (n, k) in now.indices().enumerate() {
            let old = match old {
                Old::SameId => Old::SameId,
                _ if n < then.len as usize => Old::Cell(then.start + n as u32),
                _ => Old::New,
            };
            self.cell(k as u32, old)
        }
    }

    /// Whether other text was put in, and not a letter set or swapped, or
    /// the end moved.
    fn replaced(&self, then: CellRange, now: CellRange) -> bool {
        let old = |n: u32| value(self.prev, then.start + n);
        let new = |n: u32| value(self.cur, now.start + n);
        let mut differ = (0..then.len.min(now.len)).filter(|&n| old(n) != new(n));
        let (a, b, c) = (differ.next(), differ.next(), differ.next());
        match (a, b, c) {
            (None, ..) => false,
            _ if then.len != now.len => true,
            (_, None, _) => false,
            (Some(a), Some(b), None) => (old(a), old(b)) != (new(b), new(a)),
            _ => true,
        }
    }

    /// The items of a set, map or heap: those that were there before, at any
    /// place, are the same ones.
    fn items(&mut self, then: CellRange, now: CellRange, by: By) {
        let (prev, cur) = (self.prev, self.cur);
        let is = |m: &VisualMemory, i: u32| match by {
            By::Key if children(m, i).len > 0 => hash_of(m, children(m, i).start),
            _ => hash_of(m, i),
        };
        // Most of them stay in place, at one end or the other.
        let same = |o: u32, i: u32| is(prev, o) == is(cur, i);
        let least = then.len.min(now.len);
        let head = (0..least)
            .take_while(|n| same(then.start + n, now.start + n))
            .count() as u32;
        let tail = (0..least - head)
            .take_while(|n| same(then.start + then.len - 1 - n, now.start + now.len - 1 - n))
            .count() as u32;
        let mut moved: HashMap<u64, Vec<u32>> = HashMap::new();
        for n in (head..then.len - tail).rev() {
            let o = then.start + n;
            moved.entry(is(prev, o)).or_default().push(o)
        }
        for n in 0..now.len {
            let i = now.start + n;
            let old = if n < head {
                Some(then.start + n)
            } else if n >= now.len - tail {
                Some(then.start + then.len - (now.len - n))
            } else {
                moved.get_mut(&is(cur, i)).and_then(Vec::pop)
            };
            self.cell(i, old.map_or(Old::New, Old::Cell))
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
