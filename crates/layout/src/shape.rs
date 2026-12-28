//! Pure layout for list, binary tree, and trie shape models.
use std::collections::{HashMap, HashSet};

pub const SNODE_H: f32 = 42.0;
pub const SNODE_MIN_W: f32 = 44.0;
pub const S_H_GAP: f32 = 28.0;
pub const S_V_GAP: f32 = 26.0;
/// Between the nodes of a tree that has no room for [`S_H_GAP`].
const TIGHT_GAP: f32 = 8.0;
pub const CYCLE_ARC_H: f32 = 22.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SNodePos {
    pub x: f32,
    pub y: f32,
    pub w: f32,
}
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeLayoutResult {
    pub pos: HashMap<String, SNodePos>,
    pub width: f32,
    pub height: f32,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeEdge {
    pub from_id: String,
    pub to_id: String,
    pub slot: usize,
    pub cycle_back: bool,
    pub role: Role,
}
/// What an edge is in a list. Trees and tries have only `Next`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    Next,
    Prev,
    Down,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    List,
    Tree,
    Trie,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeModel {
    pub kind: ShapeKind,
    pub groups: Vec<Vec<String>>,
    pub edges: Vec<ShapeEdge>,
}

pub fn shape_node_width(label: &str) -> f32 {
    (label.chars().count() as f32 * crate::Metrics::for_font_px(12.0).char_w + 16.0)
        .ceil()
        .max(SNODE_MIN_W)
}

/// `room` is how wide it may be: the rows of a list are folded to it, and
/// the nodes of a tree move closer to each other.
pub fn layout_shape(
    shape: &ShapeModel,
    room: f32,
    width_of: impl Fn(&str) -> f32,
) -> ShapeLayoutResult {
    match shape.kind {
        ShapeKind::List => layout_list(shape, room, width_of),
        kind => {
            let lay = |gap| match kind {
                ShapeKind::Trie => layout_trie(shape, gap, &width_of),
                _ => layout_tree(shape, gap, &width_of),
            };
            let wide = lay(S_H_GAP);
            if wide.width <= room {
                wide
            } else {
                lay(TIGHT_GAP)
            }
        }
    }
}

/// Places rows of nodes, as `(x, line)` by node. A row that hangs from a node
/// of another (`down`, from node to node) starts under it, on the first line
/// that has room. Any other starts a line of its own.
pub fn place_rows(
    rows: &[Vec<usize>],
    width: impl Fn(usize) -> f32,
    gap: f32,
    down: &[(usize, usize)],
) -> Vec<(f32, usize)> {
    let n = rows.iter().flatten().map(|i| i + 1).max().unwrap_or(0);
    let mut row_of = vec![None; n];
    let mut offset = vec![0f32; n];
    let mut wide = vec![0f32; rows.len()];
    for (r, row) in rows.iter().enumerate() {
        let mut x = 0.;
        for &i in row {
            row_of[i] = Some(r);
            offset[i] = x;
            x += width(i) + gap;
        }
        wide[r] = x - gap;
    }
    // The rows under each row, with the nodes they hang between.
    let mut under = vec![Vec::new(); rows.len()];
    let mut hangs = vec![false; rows.len()];
    for &(a, b) in down {
        let of = |i: usize| row_of.get(i).copied().flatten();
        if let (Some(ra), Some(rb)) = (of(a), of(b)) {
            if ra != rb && !std::mem::replace(&mut hangs[rb], true) {
                under[ra].push((a, b, rb))
            }
        }
    }
    let mut at = vec![(0., 0); n];
    let mut lines: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut done = vec![false; rows.len()];
    // Rows that hang from each other in a ring start anywhere.
    let starts: Vec<usize> = (0..rows.len())
        .filter(|&r| !hangs[r])
        .chain(0..rows.len())
        .collect();
    for start in starts {
        if done[start] {
            continue;
        }
        let mut todo = vec![(start, 0f32, lines.len())];
        while let Some((r, x, from)) = todo.pop() {
            if std::mem::replace(&mut done[r], true) {
                continue;
            }
            let (lo, hi) = (x - gap, x + wide[r] + gap);
            let free =
                |l: &Vec<(f32, f32)>| !l.iter().any(|&(a, b)| a < hi - 0.01 && lo + 0.01 < b);
            let line = (from..lines.len())
                .find(|&l| free(&lines[l]))
                .unwrap_or(lines.len().max(from));
            lines.resize_with(lines.len().max(line + 1), Vec::new);
            lines[line].push((x, x + wide[r]));
            for &i in &rows[r] {
                at[i] = (x + offset[i], line)
            }
            // The last on the stack goes first: the rightmost.
            under[r].sort_by(|a, b| offset[a.0].total_cmp(&offset[b.0]));
            for &(a, b, child) in &under[r] {
                let x = (at[a].0 - offset[b]).max(0.);
                todo.push((child, x, line + 1))
            }
        }
    }
    at
}

/// Places rows under each other, each going on at the left of the next line
/// where it has no more room.
fn fold(rows: &[Vec<usize>], widths: &[f32], room: f32) -> Vec<(f32, usize)> {
    let mut at = vec![(0., 0); widths.len()];
    let mut line = 0;
    for row in rows {
        let mut x = 0.;
        for &i in row {
            if x > 0. && x + widths[i] > room {
                x = 0.;
                line += 1;
            }
            at[i] = (x, line);
            x += widths[i] + S_H_GAP;
        }
        line += 1;
    }
    at
}

/// Whether an edge between nodes of one row passes others by, given their
/// places in it.
pub fn passes(from: usize, to: usize) -> bool {
    from.abs_diff(to) != 1
}

fn layout_list(shape: &ShapeModel, room: f32, width_of: impl Fn(&str) -> f32) -> ShapeLayoutResult {
    let ids: Vec<&String> = shape.groups.iter().flatten().collect();
    let index: HashMap<&str, usize> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    let mut next = 0..;
    let rows: Vec<Vec<usize>> = shape
        .groups
        .iter()
        .map(|g| next.by_ref().take(g.len()).collect())
        .collect();
    let end = |id: &str| index.get(id).copied();
    let down: Vec<_> = shape
        .edges
        .iter()
        .filter(|e| e.role == Role::Down)
        .filter_map(|e| Some((end(&e.from_id)?, end(&e.to_id)?)))
        .collect();
    let widths: Vec<f32> = ids.iter().map(|id| width_of(id)).collect();
    let at = if down.is_empty() {
        fold(&rows, &widths, room)
    } else {
        place_rows(&rows, |i| widths[i], S_H_GAP, &down)
    };
    let lines = at.iter().map(|p| p.1 + 1).max().unwrap_or(0);
    // Room for the edges that run under a row.
    let mut row_of = vec![0; ids.len()];
    for (r, row) in rows.iter().enumerate() {
        for &i in row {
            row_of[i] = r
        }
    }
    let mut arc = vec![false; lines];
    for e in &shape.edges {
        if let (Some(a), Some(b)) = (end(&e.from_id), end(&e.to_id)) {
            arc[at[a].1] |= e.cycle_back || row_of[a] == row_of[b] && passes(a, b)
        }
    }
    let mut tops = Vec::with_capacity(lines);
    let mut y = 0.;
    for arc in arc {
        tops.push(y);
        y += SNODE_H + if arc { CYCLE_ARC_H } else { 0. } + S_V_GAP;
    }
    let place = |i: usize| SNodePos {
        x: at[i].0,
        y: tops[at[i].1],
        w: widths[i],
    };
    let pos: HashMap<String, SNodePos> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.to_string(), place(i)))
        .collect();
    ShapeLayoutResult {
        width: pos.values().map(|p| p.x + p.w).fold(0., f32::max),
        pos,
        height: (y - S_V_GAP).max(0.),
    }
}

fn layout_tree(shape: &ShapeModel, gap: f32, width_of: &impl Fn(&str) -> f32) -> ShapeLayoutResult {
    let ids: HashSet<_> = shape.groups.iter().flatten().cloned().collect();
    let mut kids: HashMap<String, [Option<String>; 2]> =
        ids.iter().map(|id| (id.clone(), [None, None])).collect();
    for e in &shape.edges {
        if let Some(slots) = kids.get_mut(&e.from_id) {
            if e.slot < 2 && slots[e.slot].is_none() && ids.contains(&e.to_id) {
                slots[e.slot] = Some(e.to_id.clone());
            }
        }
    }
    // A transient back edge must not recurse forever. Groups are already
    // in preorder, so each node can be adopted once, only after its parent.
    let mut adopted = HashSet::new();
    for grp in &shape.groups {
        for id in grp {
            adopted.insert(id.clone());
            for slot in 0..2 {
                if let Some(c) = kids.get(id).and_then(|k| k[slot].clone()) {
                    if !adopted.insert(c) {
                        kids.get_mut(id).unwrap()[slot] = None;
                    }
                }
            }
        }
    }
    let mut pos = HashMap::new();
    let mut center = HashMap::<String, f32>::new();
    let mut max_depth = 0usize;
    #[allow(clippy::too_many_arguments)]
    fn place(
        id: &str,
        depth: usize,
        x0: f32,
        kids: &HashMap<String, [Option<String>; 2]>,
        gap: f32,
        width_of: &impl Fn(&str) -> f32,
        pos: &mut HashMap<String, SNodePos>,
        center: &mut HashMap<String, f32>,
        max_depth: &mut usize,
    ) -> f32 {
        *max_depth = (*max_depth).max(depth);
        let [l, r] = kids.get(id).cloned().unwrap_or([None, None]);
        let w = width_of(id);
        let half = (w + gap) / 2.0;
        let (band, cx) = match (l, r) {
            (Some(l), Some(r)) => {
                let lw = place(
                    &l,
                    depth + 1,
                    x0,
                    kids,
                    gap,
                    width_of,
                    pos,
                    center,
                    max_depth,
                );
                let rw = place(
                    &r,
                    depth + 1,
                    x0 + lw + gap,
                    kids,
                    gap,
                    width_of,
                    pos,
                    center,
                    max_depth,
                );
                (lw + gap + rw, (center[&l] + center[&r]) / 2.0)
            }
            (Some(l), None) => {
                let lw = place(
                    &l,
                    depth + 1,
                    x0,
                    kids,
                    gap,
                    width_of,
                    pos,
                    center,
                    max_depth,
                );
                (lw + half, center[&l] + half)
            }
            (None, Some(r)) => {
                let rw = place(
                    &r,
                    depth + 1,
                    x0 + half,
                    kids,
                    gap,
                    width_of,
                    pos,
                    center,
                    max_depth,
                );
                (rw + half, center[&r] - half)
            }
            (None, None) => (w, x0 + w / 2.0),
        };
        let band = band.max(w);
        let cx = cx.clamp(x0 + w / 2.0, x0 + band - w / 2.0);
        center.insert(id.to_string(), cx);
        pos.insert(
            id.to_string(),
            SNodePos {
                x: cx - w / 2.0,
                y: depth as f32 * (SNODE_H + S_V_GAP),
                w,
            },
        );
        band
    }
    let mut cursor = 0.0;
    for grp in &shape.groups {
        if let Some(root) = grp.first() {
            cursor += place(
                root,
                0,
                cursor,
                &kids,
                gap,
                width_of,
                &mut pos,
                &mut center,
                &mut max_depth,
            ) + gap;
        }
    }
    let height = if pos.is_empty() {
        0.0
    } else {
        (max_depth + 1) as f32 * SNODE_H + max_depth as f32 * S_V_GAP
    };
    ShapeLayoutResult {
        pos,
        width: (cursor - gap).max(0.0),
        height,
    }
}

fn layout_trie(shape: &ShapeModel, gap: f32, width_of: &impl Fn(&str) -> f32) -> ShapeLayoutResult {
    let laid: HashSet<_> = shape.groups.iter().flatten().cloned().collect();
    let mut kids: HashMap<String, Vec<String>> =
        laid.iter().map(|i| (i.clone(), Vec::new())).collect();
    let rank: HashMap<_, _> = shape
        .groups
        .iter()
        .flatten()
        .enumerate()
        .map(|(i, id)| (id.clone(), i))
        .collect();
    let mut parented = HashSet::new();
    let mut edges = shape.edges.clone();
    edges.sort_by_key(|e| e.slot);
    for e in edges {
        if laid.contains(&e.from_id)
            && laid.contains(&e.to_id)
            && rank[&e.from_id] < rank[&e.to_id]
            && parented.insert(e.to_id.clone())
        {
            kids.get_mut(&e.from_id).unwrap().push(e.to_id)
        }
    }
    let mut pos = HashMap::new();
    let mut max_depth = 0usize;
    #[allow(clippy::too_many_arguments)]
    fn place(
        id: &str,
        depth: usize,
        x0: f32,
        kids: &HashMap<String, Vec<String>>,
        gap: f32,
        wf: &impl Fn(&str) -> f32,
        pos: &mut HashMap<String, SNodePos>,
        md: &mut usize,
    ) -> f32 {
        *md = (*md).max(depth);
        let w = wf(id);
        let cs = kids.get(id).map(Vec::as_slice).unwrap_or(&[]);
        let mut kw = 0.0;
        for c in cs {
            kw += place(c, depth + 1, x0 + kw, kids, gap, wf, pos, md) + gap;
        }
        if !cs.is_empty() {
            kw -= gap;
        }
        let band = w.max(kw);
        let mid = if cs.is_empty() {
            x0 + w / 2.0
        } else {
            let a = &pos[&cs[0]];
            let b = &pos[cs.last().unwrap()];
            (a.x + a.w / 2.0 + b.x + b.w / 2.0) / 2.0
        };
        let cx = mid.clamp(x0 + w / 2.0, x0 + band - w / 2.0);
        pos.insert(
            id.to_string(),
            SNodePos {
                x: cx - w / 2.0,
                y: depth as f32 * (SNODE_H + S_V_GAP),
                w,
            },
        );
        band
    }
    let mut cursor = 0.0;
    for grp in &shape.groups {
        if let Some(root) = grp.first() {
            cursor += place(
                root,
                0,
                cursor,
                &kids,
                gap,
                width_of,
                &mut pos,
                &mut max_depth,
            ) + gap;
        }
    }
    let height = if pos.is_empty() {
        0.0
    } else {
        (max_depth + 1) as f32 * SNODE_H + max_depth as f32 * S_V_GAP
    };
    ShapeLayoutResult {
        pos,
        width: (cursor - gap).max(0.0),
        height,
    }
}
