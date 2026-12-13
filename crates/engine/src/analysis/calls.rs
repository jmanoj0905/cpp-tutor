//! Whole-trace call tree and call-time frame inspection.

use crate::{
    model::{Cell, CellArena, CellRange, VisualMemory},
    session::Session,
    steps::Event,
};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallArgument {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallTreeNode {
    pub id: usize,
    pub func_name: String,
    pub label: String,
    pub args: Vec<CallArgument>,
    pub address: String,
    pub enter_step: usize,
    pub exit_step: Option<usize>,
    pub return_value: Option<String>,
    pub depth: usize,
    pub children: Vec<Arc<CallTreeNode>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CallTree {
    pub roots: Vec<Arc<CallTreeNode>>,
    /// Preorder flattening of `roots`, used by virtualized views.
    pub nodes: Vec<Arc<CallTreeNode>>,
    pub has_recursion: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeState {
    Future,
    Current,
    OnStack,
    Returned,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectedCell {
    pub id: String,
    pub name: String,
    pub value: String,
    pub ty: Option<String>,
    pub kind: String,
    pub children: Vec<InspectedCell>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectedVariable {
    pub cell: InspectedCell,
    pub step: usize,
    pub deref: bool,
}

#[derive(Debug, Clone)]
struct Draft {
    frame_id: crate::frames::FrameId,
    id: usize,
    func_name: String,
    label: String,
    args: Vec<CallArgument>,
    address: String,
    enter_step: usize,
    exit_step: Option<usize>,
    return_value: Option<String>,
    depth: usize,
    args_step: usize,
    children: Vec<usize>,
}

/// Build the invocation tree from the session's filtered rows.
pub fn build_call_tree(s: &Session) -> CallTree {
    let mut drafts: Vec<Draft> = Vec::new();
    let mut live: Vec<usize> = Vec::new();
    let mut recursive = false;
    let mut arena = CellArena::default();
    let mut prev_event = None;
    for step in 0..s.rows() {
        let row = s.row(step);
        let frames = &row.frames;
        let mut common = 0;
        while common < frames.len() && common < live.len() {
            let draft = &drafts[live[common]];
            let frame = &frames[common];
            if draft.frame_id == frame.frame_id
                && draft.func_name == frame.name.split('(').next().unwrap_or_default()
            {
                common += 1;
            } else if draft.func_name == frame.name.split('(').next().unwrap_or_default()
                && draft.enter_step + 1 == step
            {
                drafts[live[common]].frame_id = frame.frame_id;
                drafts[live[common]].address = frame.frame_id.to_string();
                common += 1;
            } else {
                break;
            }
        }
        // Consecutive calls can reuse a frame address; the call event always
        // marks the last matched frame as a new invocation.
        if row.event == Event::Call && common == frames.len() && common == live.len() && common > 0
        {
            common -= 1;
        }
        // A one-step post-return name glitch retains the caller's address.
        let mut glitch_absorbed = false;
        if row.event != Event::Call
            && prev_event == Some(Event::Return)
            && frames.len() + 1 == live.len()
            && common + 1 == frames.len()
            && !frames.is_empty()
            && drafts[live[common]].frame_id == frames[common].frame_id
        {
            common = frames.len();
            glitch_absorbed = true;
        }
        while live.len() > common {
            let popped = live.pop().unwrap();
            drafts[popped].exit_step = Some(step.saturating_sub(1));
        }
        for (depth, frame) in frames.iter().enumerate().skip(common) {
            let name = base_name(&frame.name);
            if live.iter().any(|&id| drafts[id].func_name == name) {
                recursive = true;
            }
            let args = Vec::new();
            let label = String::new();
            let id = drafts.len();
            drafts.push(Draft {
                frame_id: frame.frame_id,
                id,
                func_name: name,
                label,
                args,
                address: frame.frame_id.to_string(),
                enter_step: step,
                exit_step: None,
                return_value: None,
                depth,
                args_step: step,
                children: Vec::new(),
            });
            if let Some(&parent) = live.last() {
                drafts[parent].children.push(id);
            }
            live.push(id);
        }
        if row.event == Event::Return {
            if let Some(&id) = live.last() {
                drafts[id].return_value = row.ret_value.map(|v| v.to_string());
            }
        }
        // Only the last eligible top-of-stack snapshot survives in the label.
        if !glitch_absorbed && row.event != Event::Return {
            if let Some(&id) = live.last() {
                drafts[id].args_step = step;
            }
        }
        prev_event = Some(row.event);
    }

    for d in &mut drafts {
        d.args = frame_args(s, d.args_step, d.depth, &mut arena);
        d.label = make_label(&d.func_name, &d.args);
    }
    fn materialize(id: usize, drafts: &[Draft]) -> Arc<CallTreeNode> {
        let d = &drafts[id];
        Arc::new(CallTreeNode {
            id: d.id,
            func_name: d.func_name.clone(),
            label: d.label.clone(),
            args: d.args.clone(),
            address: d.address.clone(),
            enter_step: d.enter_step,
            exit_step: d.exit_step,
            return_value: d.return_value.clone(),
            depth: d.depth,
            children: d.children.iter().map(|&c| materialize(c, drafts)).collect(),
        })
    }
    fn flatten(n: &Arc<CallTreeNode>, out: &mut Vec<Arc<CallTreeNode>>) {
        out.push(Arc::clone(n));
        for child in &n.children {
            flatten(child, out);
        }
    }
    let roots: Vec<_> = drafts
        .iter()
        .filter(|d| d.depth == 0)
        .map(|d| materialize(d.id, &drafts))
        .collect();
    let mut nodes = Vec::with_capacity(drafts.len());
    for root in &roots {
        flatten(root, &mut nodes);
    }
    CallTree {
        roots,
        nodes,
        has_recursion: recursive,
    }
}

fn base_name(name: &str) -> String {
    name.split_once('(').map_or(name, |(n, _)| n).to_owned()
}

fn frame_args(
    s: &Session,
    step: usize,
    frame_index: usize,
    arena: &mut CellArena,
) -> Vec<CallArgument> {
    let names = s.parameter_names(step, frame_index);
    if names.is_empty() {
        return Vec::new();
    }
    if let Some(parameters) = s.integer_parameters(step, frame_index, &names) {
        return names
            .into_iter()
            .zip(parameters)
            .map(|(name, n)| CallArgument {
                name,
                value: n.to_string(),
            })
            .collect();
    }
    let mem = s.model_at(step, arena);
    let Some(frame) = mem.frames.get(frame_index) else {
        return Vec::new();
    };
    let cells = mem.cells.cells(frame.cells);
    let args = names
        .iter()
        .filter_map(|name| {
            let cell = cells.iter().find(|cell| mem.cells.get(cell.name) == name)?;
            let value = mem.cells.get(cell.display_value);
            if value == "<UNALLOCATED>" || value == "<UNINITIALIZED>" {
                return None;
            }
            Some(CallArgument {
                name: name.clone(),
                value: compact_value(cell, &mem.cells),
            })
        })
        .collect();
    *arena = mem.into_arena();
    args
}

fn compact_value(cell: &Cell, arena: &CellArena) -> String {
    let value = arena.get(cell.display_value);
    match cell.kind {
        crate::model::Kind::Struct | crate::model::Kind::Container => "{…}".into(),
        crate::model::Kind::Array => "[…]".into(),
        _ => value.strip_prefix("-> ").unwrap_or(value).to_owned(),
    }
}

fn make_label(name: &str, args: &[CallArgument]) -> String {
    let mut values: Vec<_> = args.iter().take(3).map(|a| a.value.as_str()).collect();
    if args.len() > 3 {
        values.push("…");
    }
    format!("{name}({})", values.join(", "))
}

fn live_at(node: &CallTreeNode, step: usize) -> bool {
    node.enter_step <= step && node.exit_step.map_or(true, |exit| step <= exit)
}

pub fn node_state(n: &CallTreeNode, step: usize) -> NodeState {
    if n.enter_step > step {
        NodeState::Future
    } else if !live_at(n, step) {
        NodeState::Returned
    } else if n.children.iter().any(|c| live_at(c, step)) {
        NodeState::OnStack
    } else {
        NodeState::Current
    }
}

pub fn final_label(n: &CallTreeNode) -> String {
    if n.exit_step.is_some() {
        format!("{} → {}", n.label, n.return_value.as_deref().unwrap_or("?"))
    } else {
        n.label.clone()
    }
}

pub fn count_descendants(n: &CallTreeNode) -> usize {
    n.children.iter().map(|c| 1 + count_descendants(c)).sum()
}

pub fn is_collapsed(
    n: &CallTreeNode,
    step: usize,
    overrides: &std::collections::HashMap<usize, bool>,
) -> bool {
    if n.children.is_empty() {
        return false;
    }
    overrides
        .get(&n.id)
        .copied()
        .unwrap_or_else(|| n.exit_step.is_some_and(|exit| exit < step))
}

/// Earliest step where the call's visible locals are available, bounded by
/// the first child call or this invocation's return.
pub fn settled_entry_step(s: &Session, n: &CallTreeNode) -> usize {
    let upper = n
        .children
        .first()
        .map_or(usize::MAX, |c| c.enter_step)
        .min(n.exit_step.unwrap_or(usize::MAX))
        .min(s.rows().saturating_sub(1));
    let params = s.parameter_names(n.enter_step, n.depth);
    if params.is_empty() {
        return n.enter_step.min(upper);
    }
    let mut arena = CellArena::default();
    (n.enter_step..=upper.max(n.enter_step))
        .find(|&step| {
            frame_index(s, n, step).is_some()
                && frame_args(s, step, n.depth, &mut arena).len() == params.len()
        })
        .unwrap_or(upper)
}

fn frame_index(s: &Session, n: &CallTreeNode, step: usize) -> Option<usize> {
    let frame = s.row(step).frames.get(n.depth)?;
    (base_name(&frame.name) == n.func_name).then_some(n.depth)
}

pub fn inspect_variable(
    s: &Session,
    n: &CallTreeNode,
    name: &str,
    step: usize,
) -> Option<InspectedVariable> {
    if step >= s.rows() {
        return None;
    }
    let frame_idx = frame_index(s, n, step)?;
    let mem = s.model_at(step, &mut CellArena::default());
    let frame = mem.frames.get(frame_idx)?;
    let cell = mem
        .cells
        .cells(frame.cells)
        .iter()
        .find(|c| mem.cells.get(c.name) == name)?;
    let mut owned = own_cell(cell, &mem, name, n.id);
    let mut deref = false;
    if cell.kind == crate::model::Kind::Reference {
        if let Some(target_id) = cell.target_id {
            if let Some(target) = find_cell(&mem, target_id) {
                owned = own_cell(target, &mem, name, n.id);
                deref = true;
            }
        }
    }
    Some(InspectedVariable {
        cell: owned,
        step,
        deref,
    })
}

fn own_cell(cell: &Cell, mem: &VisualMemory, name_override: &str, node_id: usize) -> InspectedCell {
    let children = cell.children.map_or_else(Vec::new, |r| {
        mem.cells
            .cells(r)
            .iter()
            .map(|c| own_cell(c, mem, "", node_id))
            .collect()
    });
    InspectedCell {
        id: format!("ct-inspect-{node_id}-{}", mem.cells.get(cell.id)),
        name: if name_override.is_empty() {
            mem.cells.get(cell.name).to_owned()
        } else {
            name_override.to_owned()
        },
        value: mem.cells.get(cell.display_value).to_owned(),
        ty: cell.ty.map(|t| mem.cells.get(t).to_owned()),
        kind: cell.kind.as_str().to_owned(),
        children,
    }
}

fn find_cell<'a>(mem: &'a VisualMemory, id: crate::model::Str) -> Option<&'a Cell> {
    fn in_range<'a>(
        mem: &'a VisualMemory,
        range: CellRange,
        id: crate::model::Str,
    ) -> Option<&'a Cell> {
        for cell in mem.cells.cells(range) {
            if cell.id == id {
                return Some(cell);
            }
            if let Some(children) = cell.children {
                if let Some(found) = in_range(mem, children, id) {
                    return Some(found);
                }
            }
        }
        None
    }
    in_range(mem, mem.globals, id)
        .or_else(|| mem.frames.iter().find_map(|f| in_range(mem, f.cells, id)))
        .or_else(|| in_range(mem, mem.heap, id))
}
