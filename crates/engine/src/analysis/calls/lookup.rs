//! Which call runs at a step, and which rows a fold list of the calls has,
//! without visiting the calls in between: a frame costs the same after a
//! million calls as after ten.
//!
//! Calls are numbered in the order they began, which is the order of the
//! rows. A call that returned is folded unless the user opened it, so at any
//! step the unfolded rows are the calls on the stack, each with its returned
//! children, then every call yet to come. The first part follows from where
//! a call stands among its siblings and those of its callers, which never
//! changes; the second is a run of consecutive numbers. The user's own folds
//! cut that list into pieces.
use super::{is_collapsed, live_at, CallTree, CallTreeNode, NodeState};
use std::{collections::HashMap, sync::Arc};

const NONE: u32 = u32::MAX;

/// Facts about each call that hold at every step, by id.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Index {
    parent: Vec<u32>,
    /// A caller further out, chosen so that any caller is reached in a
    /// logarithmic number of hops.
    jump: Vec<u32>,
    depth: Vec<u32>,
    /// Its place among its caller's calls.
    sibling: Vec<u32>,
    /// One past the last call made inside it.
    end: Vec<u32>,
    /// Its row while its caller is on the stack and nothing is folded or
    /// opened by hand.
    row: Vec<u32>,
    /// The innermost call from each step on, where it changes.
    tops: Vec<(usize, u32)>,
}

impl Index {
    pub fn new(roots: &[Arc<CallTreeNode>], nodes: &[Arc<CallTreeNode>]) -> Index {
        let n = nodes.len();
        let mut x = Index {
            parent: vec![NONE; n],
            jump: (0..n as u32).collect(),
            depth: vec![0; n],
            sibling: vec![0; n],
            end: (1..=n as u32).collect(),
            row: vec![0; n],
            tops: Vec::new(),
        };
        for (k, r) in roots.iter().enumerate() {
            x.sibling[r.id] = k as u32;
            x.row[r.id] = k as u32;
        }
        for node in nodes {
            let p = node.id;
            let far = x.jump[p] as usize;
            let farther = x.jump[far] as usize;
            let even = x.depth[p] - x.depth[far] == x.depth[far] - x.depth[farther];
            for (k, c) in node.children.iter().enumerate() {
                x.parent[c.id] = p as u32;
                x.jump[c.id] = if even { farther } else { p } as u32;
                x.depth[c.id] = x.depth[p] + 1;
                x.sibling[c.id] = k as u32;
                x.row[c.id] = x.row[p] + 1 + k as u32;
            }
        }
        for node in nodes.iter().rev() {
            if let Some(last) = node.children.last() {
                x.end[node.id] = x.end[last.id];
            }
        }
        let mut live: Vec<u32> = Vec::new();
        for node in nodes {
            x.leave(nodes, &mut live, node.enter_step);
            live.push(node.id as u32);
            x.top(node.enter_step, node.id as u32);
        }
        x.leave(nodes, &mut live, usize::MAX);
        x
    }
    /// Takes the calls that returned before `step` off the stack.
    fn leave(&mut self, nodes: &[Arc<CallTreeNode>], live: &mut Vec<u32>, step: usize) {
        while let Some(exit) = live.last().and_then(|&id| nodes[id as usize].exit_step) {
            if exit >= step {
                break;
            }
            live.pop();
            self.top(exit + 1, live.last().copied().unwrap_or(NONE));
        }
    }
    fn top(&mut self, step: usize, id: u32) {
        match self.tops.last_mut() {
            Some(last) if last.0 == step => last.1 = id,
            _ => self.tops.push((step, id)),
        }
    }
}

fn some(id: u32) -> Option<usize> {
    (id != NONE).then_some(id as usize)
}

impl CallTree {
    /// The call running at `step`.
    pub fn current(&self, step: usize) -> Option<usize> {
        let tops = &self.index.tops;
        let i = tops.partition_point(|t| t.0 <= step).checked_sub(1)?;
        some(tops[i].1)
    }
    /// [`super::node_state`] of call `id`, whatever number of calls it made.
    pub fn state(&self, id: usize, step: usize) -> NodeState {
        let n = &self.nodes[id];
        if n.enter_step > step {
            NodeState::Future
        } else if !live_at(n, step) {
            NodeState::Returned
        } else if self.current(step) == Some(id) {
            NodeState::Current
        } else {
            NodeState::OnStack
        }
    }
    pub fn parent(&self, id: usize) -> Option<usize> {
        some(self.index.parent[id])
    }
    /// How many callers it has.
    pub fn depth(&self, id: usize) -> usize {
        self.index.depth[id] as usize
    }
    /// How many calls were made inside it, by it or by those it called.
    pub fn descendants(&self, id: usize) -> usize {
        self.index.end[id] as usize - id - 1
    }
    /// The rows of the call log at `step`. `folds` holds what the user
    /// folded (true) or opened (false).
    pub fn log_rows(&self, step: usize, folds: &HashMap<usize, bool>) -> LogRows<'_> {
        LogRows::new(self, step, folds)
    }
}

#[derive(Debug, Clone, Copy)]
enum Rows {
    /// From this row of the list without the user's folds.
    Plain(usize),
    /// Calls made by `parent`, which the user opened, from the `from`-th.
    Of { parent: usize, from: usize },
}
#[derive(Debug, Clone, Copy)]
struct Piece {
    row: usize,
    len: usize,
    rows: Rows,
}

/// The rows of the call log at one step.
#[derive(Debug)]
pub struct LogRows<'t> {
    tree: &'t CallTree,
    step: usize,
    current: Option<usize>,
    /// The first call that has not begun, and its plain row.
    future: usize,
    before: usize,
    pieces: Vec<Piece>,
    len: usize,
}

impl<'t> LogRows<'t> {
    fn new(tree: &'t CallTree, step: usize, folds: &HashMap<usize, bool>) -> Self {
        let began = |c: &[Arc<CallTreeNode>]| c.partition_point(|n| n.enter_step <= step);
        let current = tree.current(step);
        let mut l = LogRows {
            tree,
            step,
            current,
            future: began(&tree.nodes),
            before: match current {
                Some(c) => tree.index.row[c] as usize + 1 + began(&tree.nodes[c].children),
                None => began(&tree.roots),
            },
            pieces: Vec::new(),
            len: 0,
        };
        // Those that say something else than the step does.
        let none = HashMap::new();
        let mut mine: Vec<(usize, bool)> = folds
            .iter()
            .map(|(&id, &folded)| (id, folded))
            .filter(|&(id, folded)| {
                let n = tree.nodes.get(id);
                n.is_some_and(|n| !n.children.is_empty() && is_collapsed(n, step, &none) != folded)
            })
            .collect();
        mine.sort_unstable();
        // Opened calls that show only when their caller, too, is opened.
        let mut inner: Vec<(usize, usize)> = Vec::new();
        mine.retain(|&(id, _)| match tree.parent(id) {
            Some(p) if !l.plain(id) => {
                inner.push((p, id));
                false
            }
            _ => true,
        });
        inner.sort_unstable();
        let (mut at, mut hidden) = (0, 0);
        for (id, folded) in mine {
            if id < hidden {
                continue;
            }
            let row = l.plain_row(id);
            l.push(row + 1 - at, Rows::Plain(at));
            if folded {
                hidden = tree.index.end[id] as usize;
                at = l.before + hidden - l.future;
            } else {
                l.open(id, &inner);
                at = row + 1;
            }
        }
        l.push(l.before + tree.nodes.len() - l.future - at, Rows::Plain(at));
        l
    }
    /// The rows of the calls `parent` made.
    fn open(&mut self, parent: usize, inner: &[(usize, usize)]) {
        let first = inner.partition_point(|i| i.0 < parent);
        let mut from = 0;
        for &(_, id) in inner[first..].iter().take_while(|i| i.0 == parent) {
            let k = self.tree.index.sibling[id] as usize + 1;
            self.push(k - from, Rows::Of { parent, from });
            self.open(id, inner);
            from = k;
        }
        let all = self.tree.nodes[parent].children.len();
        self.push(all - from, Rows::Of { parent, from });
    }
    fn push(&mut self, len: usize, rows: Rows) {
        if len > 0 {
            let row = self.len;
            self.pieces.push(Piece { row, len, rows });
            self.len += len;
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// How many runs of rows the user's folds make of the list.
    pub fn pieces(&self) -> usize {
        self.pieces.len()
    }
    /// The call on row `i` and how many callers it has.
    pub fn get(&self, i: usize) -> Option<(usize, usize)> {
        let p = self.pieces.partition_point(|p| p.row <= i).checked_sub(1)?;
        let p = self.pieces[p];
        let k = i - p.row;
        if k >= p.len {
            return None;
        }
        let id = match p.rows {
            Rows::Plain(from) => self.plain_call(from + k),
            Rows::Of { parent, from } => self.tree.nodes[parent].children[from + k].id,
        };
        Some((id, self.tree.depth(id)))
    }
    /// The row call `id` is on, unless it is folded away.
    pub fn find(&self, id: usize) -> Option<usize> {
        let plain = self.plain(id).then(|| self.plain_row(id));
        self.pieces.iter().find_map(|p| {
            let k = match (p.rows, plain) {
                (Rows::Plain(from), Some(row)) => row.checked_sub(from)?,
                (Rows::Of { parent, from }, None) if self.tree.parent(id) == Some(parent) => {
                    (self.tree.index.sibling[id] as usize).checked_sub(from)?
                }
                _ => return None,
            };
            (k < p.len).then_some(p.row + k)
        })
    }

    /// Whether `id` has a row when the user folded nothing.
    fn plain(&self, id: usize) -> bool {
        id >= self.future
            || self
                .tree
                .parent(id)
                .is_none_or(|p| live_at(&self.tree.nodes[p], self.step))
    }
    fn plain_row(&self, id: usize) -> usize {
        match id.checked_sub(self.future) {
            Some(k) => self.before + k,
            None => self.tree.index.row[id] as usize,
        }
    }
    fn plain_call(&self, row: usize) -> usize {
        if let Some(k) = row.checked_sub(self.before) {
            return self.future + k;
        }
        // The innermost call on the stack that is not below this row.
        let x = &self.tree.index;
        let mut at = self.current;
        while let Some(v) = at.filter(|&v| x.row[v] as usize > row) {
            let far = x.jump[v];
            at = if far as usize != v && x.row[far as usize] as usize > row {
                Some(far as usize)
            } else {
                self.tree.parent(v)
            };
        }
        match at {
            Some(v) if x.row[v] as usize == row => v,
            Some(v) => self.tree.nodes[v].children[row - x.row[v] as usize - 1].id,
            None => self.tree.roots[row].id,
        }
    }
}
