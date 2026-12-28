//! Whole-trace call tree and call-time frame inspection.

use crate::{
    analysis::Stop,
    decode::brief::Brief,
    frames::UNKNOWN,
    model::{Cell, CellArena, CellRange, VisualMemory},
    names,
    session::Session,
    steps::Event,
};
use std::sync::Arc;

mod lookup;
pub use lookup::LogRows;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallArgument {
    pub name: String,
    pub value: String,
    /// What the call's label says for it, where that is not the value.
    pub label: Option<Box<str>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallTreeNode {
    pub id: usize,
    pub func_name: String,
    pub label: String,
    /// The call as the source names the function, where `label` does not:
    /// a template or a lambda.
    pub written: Option<Box<str>>,
    pub args: Vec<CallArgument>,
    pub address: String,
    pub enter_step: usize,
    pub exit_step: Option<usize>,
    /// The return register as an `int`, as the site showed it. Views show
    /// [`CallTreeNode::result`].
    pub return_value: Option<String>,
    pub result: CallResult,
    /// The frame's place on the stack. Not the depth in the tree when
    /// library frames were joined above it.
    pub depth: usize,
    pub children: Vec<Arc<CallTreeNode>>,
}

/// What a call gave back.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CallResult {
    /// It has not returned, it threw, or the recording does not say.
    #[default]
    Unknown,
    /// The function returns nothing.
    Void,
    Value(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CallTree {
    pub roots: Vec<Arc<CallTreeNode>>,
    /// Preorder flattening of `roots`, used by virtualized views. A node's
    /// id is its place here.
    pub nodes: Vec<Arc<CallTreeNode>>,
    pub has_recursion: bool,
    index: lookup::Index,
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
    address: String,
    enter_step: usize,
    exit_step: Option<usize>,
    return_value: Option<String>,
    result: CallResult,
    /// Whether it reached a return statement.
    ran_return: bool,
    depth: usize,
    parent: Option<usize>,
    children: Vec<Arc<CallTreeNode>>,
}

/// Whether the source writes the function of this key some other way.
fn is_mangled(key: &str) -> bool {
    key.contains(['<', ' ', '{', '['])
}

impl CallTreeNode {
    /// Code without debug information, such as `qsort`, that calls the
    /// program back. Its own calls are not told apart.
    pub fn is_library(&self) -> bool {
        self.func_name == UNKNOWN
    }
}

/// Build the invocation tree from the session's filtered rows.
pub fn build_call_tree(s: &Session) -> CallTree {
    build_call_tree_until(s, &Stop::default()).expect("nothing stops it")
}

/// [`build_call_tree`], or `None` once stopped.
pub fn build_call_tree_until(s: &Session, stop: &Stop) -> Option<CallTree> {
    let mut drafts: Vec<Draft> = Vec::new();
    let mut live: Vec<usize> = Vec::new();
    let mut recursive = false;
    let mut arena = CellArena::default();
    let mut prev_event = None;
    // `live` is exactly the previous row's frames.
    let mut settled = false;
    for step in 0..s.rows() {
        if stop.is_set() {
            return None;
        }
        let row = s.row(step);
        let frames = &row.frames;
        let mut common = match step.checked_sub(1) {
            Some(prev) if settled => frames.shared(&s.row(prev).frames),
            _ => 0,
        };
        // Library code can call a function again and again with no step of
        // its own between: the same function, often at the same address.
        let new_call = s.top_was_called_again(step);
        let known = frames.len() - usize::from(new_call && !frames.is_empty());
        common = common.min(known);
        while common < known && common < live.len() {
            let draft = &drafts[live[common]];
            let frame = &frames[common];
            if draft.func_name != names::key(&frame.name) {
                break;
            }
            if draft.frame_id != frame.frame_id {
                if draft.enter_step + 1 != step {
                    break;
                }
                drafts[live[common]].frame_id = frame.frame_id;
                drafts[live[common]].address = frame.frame_id.to_string();
            }
            common += 1;
        }
        // Consecutive calls can reuse a frame address; the call event always
        // marks the last matched frame as a new invocation.
        if row.event == Event::Call && common == frames.len() && common == live.len() && common > 0
        {
            common -= 1;
        }
        // A one-step post-return name glitch retains the caller's address.
        // Library code that returned is another matter: what the code it
        // returned to calls next can stand where it stood.
        let mut glitch_absorbed = false;
        if row.event != Event::Call
            && !new_call
            && prev_event == Some(Event::Return)
            && frames.len() + 1 == live.len()
            && common + 1 == frames.len()
            && !frames.is_empty()
            && drafts[live[common]].frame_id == frames[common].frame_id
            && drafts[live[common]].func_name != UNKNOWN
        {
            common = frames.len();
            glitch_absorbed = true;
        }
        while live.len() > common {
            let popped = live.pop().unwrap();
            drafts[popped].exit_step = Some(step.saturating_sub(1));
        }
        for (depth, frame) in frames.iter().enumerate().skip(common) {
            let name = names::key(&frame.name);
            recursive =
                recursive || name != UNKNOWN && live.iter().any(|&id| drafts[id].func_name == name);
            let id = drafts.len();
            drafts.push(Draft {
                frame_id: frame.frame_id,
                id,
                func_name: name.to_owned(),
                parent: live.last().copied(),
                address: frame.frame_id.to_string(),
                enter_step: step,
                exit_step: None,
                return_value: None,
                result: CallResult::Unknown,
                ran_return: false,
                depth,
                children: Vec::new(),
            });
            live.push(id);
        }
        if let Some(&id) = live.last() {
            drafts[id].ran_return |= s.line_returns(row.line);
        }
        if row.event == Event::Return {
            if let Some(&id) = live.last() {
                drafts[id].return_value = row.ret_value.map(|v| v.to_string());
                drafts[id].result = s.call_result(step, drafts[id].ran_return);
            }
        }
        prev_event = Some(row.event);
        settled = !glitch_absorbed;
    }

    let mut drafts = join_library_frames(drafts);

    // Drafts are in preorder. Popping them lets each completed child attach
    // to its parent without copying arguments or recursing down deep stacks.
    let mut roots = Vec::new();
    let mut nodes = Vec::with_capacity(drafts.len());
    while let Some(mut d) = drafts.pop() {
        if stop.is_set() {
            return None;
        }
        d.children.reverse();
        let last = d.exit_step.unwrap_or(s.rows() - 1);
        let args = passed_args(s, &d, last, &mut arena);
        let mut written = None;
        let label = if d.func_name == UNKNOWN {
            "library code".into()
        } else {
            // The object of a member function or a lambda is not among what
            // was written.
            let first = args.first().map_or("", |a| &a.name);
            let implicit = first == "__closure"
                || first == "this" && s.has_implicit_object(d.enter_step, d.depth);
            let args = &args[usize::from(implicit)..];
            if is_mangled(&d.func_name) {
                let row = s.row(d.enter_step);
                let full = row.frames.get(d.depth).map_or("", |f| &f.name);
                written = Some(names::call(full, &label_values(s, args)).into());
            }
            make_label(s, &d.func_name, args)
        };
        let node = Arc::new(CallTreeNode {
            id: d.id,
            label,
            written,
            func_name: d.func_name,
            args,
            address: d.address,
            enter_step: d.enter_step,
            exit_step: d.exit_step,
            return_value: d.return_value,
            result: d.result,
            depth: d.depth,
            children: d.children,
        });
        if let Some(parent) = d.parent {
            drafts[parent].children.push(Arc::clone(&node));
        } else {
            roots.push(Arc::clone(&node));
        }
        nodes.push(node);
    }
    nodes.reverse();
    roots.reverse();
    Some(CallTree::new(roots, nodes, recursive))
}

/// One call of a tree that no recording made, for tests.
#[doc(hidden)]
pub struct Call {
    pub parent: Option<usize>,
    pub enter_step: usize,
    pub exit_step: Option<usize>,
    pub label: String,
}

impl CallTree {
    fn new(
        roots: Vec<Arc<CallTreeNode>>,
        nodes: Vec<Arc<CallTreeNode>>,
        has_recursion: bool,
    ) -> CallTree {
        CallTree {
            index: lookup::Index::new(&roots, &nodes),
            roots,
            nodes,
            has_recursion,
        }
    }

    /// `calls` in the order they began.
    #[doc(hidden)]
    pub fn from_calls(calls: Vec<Call>) -> CallTree {
        let mut children = vec![Vec::new(); calls.len() + 1];
        let mut nodes = Vec::with_capacity(calls.len());
        for (id, c) in calls.into_iter().enumerate().rev() {
            let mut mine: Vec<Arc<CallTreeNode>> = std::mem::take(&mut children[id + 1]);
            mine.reverse();
            let node = Arc::new(CallTreeNode {
                id,
                func_name: c.label.clone(),
                label: c.label,
                written: None,
                args: Vec::new(),
                address: String::new(),
                enter_step: c.enter_step,
                exit_step: c.exit_step,
                return_value: None,
                result: CallResult::Void,
                depth: 0,
                children: mine,
            });
            children[c.parent.map_or(0, |p| p + 1)].push(node.clone());
            nodes.push(node);
        }
        nodes.reverse();
        let mut roots = std::mem::take(&mut children[0]);
        roots.reverse();
        CallTree::new(roots, nodes, false)
    }
}

/// One call for library frames that call each other: they have no names to
/// tell them apart.
fn join_library_frames(drafts: Vec<Draft>) -> Vec<Draft> {
    let mut out: Vec<Draft> = Vec::with_capacity(drafts.len());
    let mut ids = Vec::with_capacity(drafts.len());
    for mut d in drafts {
        d.parent = d.parent.map(|p| ids[p]);
        match d.parent {
            Some(p) if d.func_name == UNKNOWN && out[p].func_name == UNKNOWN => ids.push(p),
            _ => {
                d.id = out.len();
                ids.push(d.id);
                out.push(d);
            }
        }
    }
    out
}

/// The arguments as the call was made: read where its body begins, before
/// it can change them.
fn passed_args(s: &Session, d: &Draft, last: usize, arena: &mut CellArena) -> Vec<CallArgument> {
    let unknown = |name: String| CallArgument {
        name,
        value: "?".into(),
        label: None,
    };
    let Some(at) = s.body_step(d.enter_step, d.depth, last) else {
        let names = s.parameter_names(d.enter_step, d.depth);
        return names.into_iter().map(unknown).collect();
    };
    let names = s.parameters_at(d.enter_step, d.depth, at);
    if names.is_empty() {
        return Vec::new();
    }
    if let Some(values) = s.integers_at(d.enter_step, d.depth, at, &names) {
        return arguments(names, values);
    }
    if !s.as_site() {
        if let Some(values) = s.briefs_at(d.enter_step, d.depth, at, &names) {
            let of = |(name, b): (String, Brief)| {
                let label = b.label.unwrap_or_else(|| name.clone());
                CallArgument {
                    label: (label != b.value).then(|| label.into()),
                    value: b.value,
                    name,
                }
            };
            return names.into_iter().zip(values).map(of).collect();
        }
    }
    let mem = s.frame_at(d.enter_step, d.depth, at, arena);
    let cells = mem
        .frames
        .first()
        .map_or(&[][..], |f| mem.cells.cells(f.cells));
    let args = names
        .into_iter()
        .map(|name| {
            let cell = cells.iter().find(|c| mem.cells.get(c.name) == name);
            match cell {
                Some(c) => CallArgument {
                    value: compact_value(c, &mem.cells),
                    label: None,
                    name,
                },
                None => unknown(name),
            }
        })
        .collect();
    *arena = mem.into_arena();
    args
}

fn arguments(names: Vec<String>, values: Vec<i32>) -> Vec<CallArgument> {
    let of = |(name, n): (String, i32)| CallArgument {
        name,
        value: n.to_string(),
        label: None,
    };
    names.into_iter().zip(values).map(of).collect()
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
        return arguments(names, parameters);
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
                label: None,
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
        // C's own name for it, which the memory view shows as a number.
        _ if cell.ty.is_some_and(|t| arena.get(t) == "_Bool") => match value {
            "0" => "false".into(),
            "1" => "true".into(),
            v => v.to_owned(),
        },
        _ => value.strip_prefix("-> ").unwrap_or(value).to_owned(),
    }
}

fn make_label(s: &Session, name: &str, args: &[CallArgument]) -> String {
    format!("{name}({})", label_values(s, args))
}

/// About as wide as a call's box gets.
const LABEL: usize = 26;

fn label_values(s: &Session, args: &[CallArgument]) -> String {
    if !s.as_site() {
        let text = |a: &CallArgument| a.label.as_deref().unwrap_or(&a.value).to_owned();
        let mut each: Vec<String> = args.iter().map(text).collect();
        let len = each.iter().map(|t| t.chars().count() + 2).sum::<usize>();
        if len > LABEL + 2 && args.iter().any(|a| text(a) != a.name) {
            // What is only passed along says least.
            for (t, a) in each.iter_mut().zip(args) {
                if *t == a.name {
                    *t = "…".into()
                }
            }
            each.dedup_by(|a, b| a == b && a == "…");
        }
        return each.join(", ");
    }
    let mut values: Vec<_> = args.iter().take(3).map(|a| a.value.as_str()).collect();
    if args.len() > 3 {
        values.push("…");
    }
    values.join(", ")
}

fn live_at(node: &CallTreeNode, step: usize) -> bool {
    node.enter_step <= step && node.exit_step.is_none_or(|exit| step <= exit)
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

/// The call as a view writes it before it returns.
pub fn call_label(n: &CallTreeNode) -> String {
    readable(n.written.as_deref().unwrap_or(&n.label))
}

/// The call and what it gave back: nothing after the name when the function
/// returns nothing, `?` when the recording does not say.
pub fn final_label(n: &CallTreeNode) -> String {
    let label = call_label(n);
    match &n.result {
        _ if n.exit_step.is_none() || n.is_library() => label,
        CallResult::Void => label,
        CallResult::Value(v) => format!("{label} → {v}"),
        CallResult::Unknown => format!("{label} → ?"),
    }
}

/// Decoded text for a person: addresses in lower case as `printf` and
/// `cout` write them, a null pointer as `null`, and words for a variable
/// without a value. What the program itself quoted stays as it is.
pub fn readable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut word = false;
    while let Some(c) = rest.chars().next() {
        let mut take = c.len_utf8();
        let mut shown = None;
        if c == '"' || c == '\'' {
            let mut escaped = false;
            let close = rest.char_indices().skip(1).find(|&(_, x)| {
                let end = x == c && !escaped;
                escaped = x == '\\' && !escaped;
                end
            });
            take = close.map_or(rest.len(), |(i, _)| i + 1);
        } else if let Some(hex) = rest.strip_prefix("0x").filter(|_| !word) {
            let digits = hex.bytes().take_while(u8::is_ascii_hexdigit).count();
            take = 2 + digits;
            shown = (digits > 0).then(|| match &hex[..digits] {
                "0" => "null".to_owned(),
                h => format!("0x{}", h.to_ascii_lowercase()),
            });
        } else if rest.starts_with("<UNINITIALIZED>") {
            (take, shown) = ("<UNINITIALIZED>".len(), Some("not set yet".into()));
        } else if rest.starts_with("<UNALLOCATED>") {
            (take, shown) = ("<UNALLOCATED>".len(), Some("not allocated".into()));
        }
        word = c.is_alphanumeric() || c == '_';
        out.push_str(shown.as_deref().unwrap_or(&rest[..take]));
        rest = &rest[take..];
    }
    out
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
    (names::key(&frame.name) == n.func_name).then_some(n.depth)
}

pub fn inspect_variable(
    s: &Session,
    n: &CallTreeNode,
    name: &str,
    step: usize,
) -> Option<InspectedVariable> {
    if step >= s.rows() || !live_at(n, step) {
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

fn find_cell(mem: &VisualMemory, id: crate::model::Str) -> Option<&Cell> {
    fn in_range(mem: &VisualMemory, range: CellRange, id: crate::model::Str) -> Option<&Cell> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus;

    #[test]
    fn a_call_tree_can_stop_at_every_row_and_every_node() {
        corpus::recordings(|name, s| {
            let nodes = build_call_tree(s).nodes.len();
            assert!(nodes > 0, "{name}");
            let stops = |checks| build_call_tree_until(s, &Stop::after(checks)).is_none();
            // Past the last row, before the first node.
            assert!(stops(s.rows()), "{name}");
            assert!(stops(s.rows() + nodes - 1), "{name}");
            assert!(!stops(s.rows() + nodes), "{name}");
        });
    }
}
