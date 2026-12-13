//! Complete binary tree over the logical (visible) priority queue payload.
use crate::model::{CellRange, VisualMemory};
#[derive(Debug, Clone, PartialEq)]
pub struct HeapNode {
    /// Arena index, valid while the step's model is alive.
    pub cell: usize,
    pub index: usize,
    pub row: usize,
    pub col: f64,
}
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct HeapEdge {
    pub parent: usize,
    pub child: usize,
}
#[derive(Debug, Clone, PartialEq)]
pub struct HeapLayout {
    pub nodes: Vec<HeapNode>,
    pub edges: Vec<HeapEdge>,
    pub rows: usize,
}

pub fn build_heap_layout(children: &[usize], m: &VisualMemory) -> HeapLayout {
    let mut nodes = Vec::with_capacity(children.len());
    let mut edges = Vec::with_capacity(children.len().saturating_sub(1));
    for (index, &cell) in children.iter().enumerate() {
        debug_assert!(cell < m.cells.len());
        let row = (index + 1).ilog2() as usize;
        let slots = 1usize << row;
        let col = ((index + 1 - slots) as f64 + 0.5) / slots as f64;
        nodes.push(HeapNode {
            cell,
            index,
            row,
            col,
        });
        if index > 0 {
            edges.push(HeapEdge {
                parent: (index - 1) / 2,
                child: index,
            });
        }
    }
    HeapLayout {
        rows: nodes.last().map_or(0, |n| n.row + 1),
        nodes,
        edges,
    }
}

pub fn heap_trees(m: &VisualMemory) -> Vec<(usize, HeapLayout)> {
    fn walk(m: &VisualMemory, range: CellRange, out: &mut Vec<(usize, HeapLayout)>) {
        for i in range.indices() {
            let cell = m.cells.cell(i as u32);
            if cell
                .container_kind
                .is_some_and(|kind| m.cells.get(kind) == "priority_queue")
            {
                let ids: Vec<_> = cell.children.unwrap_or_default().indices().collect();
                out.push((i, build_heap_layout(&ids, m)));
            }
            if let Some(r) = cell.children {
                walk(m, r, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(m, m.globals, &mut out);
    for frame in &m.frames {
        walk(m, frame.cells, &mut out);
    }
    walk(m, m.heap, &mut out);
    out
}
