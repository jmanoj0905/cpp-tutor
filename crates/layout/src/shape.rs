//! Pure layout for list, binary tree, and trie shape models.
use std::collections::{HashMap, HashSet};

pub const SNODE_H: f32 = 30.0;
pub const SNODE_MIN_W: f32 = 44.0;
pub const S_H_GAP: f32 = 28.0;
pub const S_V_GAP: f32 = 26.0;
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

pub fn layout_shape(shape: &ShapeModel, width_of: impl Fn(&str) -> f32) -> ShapeLayoutResult {
    match shape.kind {
        ShapeKind::List => layout_list(shape, width_of),
        ShapeKind::Tree => layout_tree(shape, width_of),
        ShapeKind::Trie => layout_trie(shape, width_of),
    }
}

fn layout_list(shape: &ShapeModel, width_of: impl Fn(&str) -> f32) -> ShapeLayoutResult {
    let mut pos = HashMap::new();
    let mut y = 0.0f32;
    let mut max_right = 0.0f32;
    for chain in &shape.groups {
        let mut x = 0.0;
        for id in chain {
            let w = width_of(id);
            pos.insert(id.clone(), SNodePos { x, y, w });
            x += w + S_H_GAP;
        }
        max_right = max_right.max(x - S_H_GAP);
        let arc = shape
            .edges
            .iter()
            .any(|e| e.cycle_back && chain.contains(&e.from_id));
        y += SNODE_H + if arc { CYCLE_ARC_H } else { 0.0 } + S_V_GAP;
    }
    ShapeLayoutResult {
        pos,
        width: max_right,
        height: (y - S_V_GAP).max(0.0),
    }
}

fn layout_tree(shape: &ShapeModel, width_of: impl Fn(&str) -> f32) -> ShapeLayoutResult {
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
        width_of: &impl Fn(&str) -> f32,
        pos: &mut HashMap<String, SNodePos>,
        center: &mut HashMap<String, f32>,
        max_depth: &mut usize,
    ) -> f32 {
        *max_depth = (*max_depth).max(depth);
        let [l, r] = kids.get(id).cloned().unwrap_or([None, None]);
        let w = width_of(id);
        let half = (w + S_H_GAP) / 2.0;
        let (band, cx) = match (l, r) {
            (Some(l), Some(r)) => {
                let lw = place(&l, depth + 1, x0, kids, width_of, pos, center, max_depth);
                let rw = place(
                    &r,
                    depth + 1,
                    x0 + lw + S_H_GAP,
                    kids,
                    width_of,
                    pos,
                    center,
                    max_depth,
                );
                (lw + S_H_GAP + rw, (center[&l] + center[&r]) / 2.0)
            }
            (Some(l), None) => {
                let lw = place(&l, depth + 1, x0, kids, width_of, pos, center, max_depth);
                (lw + half, center[&l] + half)
            }
            (None, Some(r)) => {
                let rw = place(
                    &r,
                    depth + 1,
                    x0 + half,
                    kids,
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
                &width_of,
                &mut pos,
                &mut center,
                &mut max_depth,
            ) + S_H_GAP;
        }
    }
    let height = if pos.is_empty() {
        0.0
    } else {
        (max_depth + 1) as f32 * SNODE_H + max_depth as f32 * S_V_GAP
    };
    ShapeLayoutResult {
        pos,
        width: (cursor - S_H_GAP).max(0.0),
        height,
    }
}

fn layout_trie(shape: &ShapeModel, width_of: impl Fn(&str) -> f32) -> ShapeLayoutResult {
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
    fn place(
        id: &str,
        depth: usize,
        x0: f32,
        kids: &HashMap<String, Vec<String>>,
        wf: &impl Fn(&str) -> f32,
        pos: &mut HashMap<String, SNodePos>,
        md: &mut usize,
    ) -> f32 {
        *md = (*md).max(depth);
        let w = wf(id);
        let cs = kids.get(id).map(Vec::as_slice).unwrap_or(&[]);
        let mut kw = 0.0;
        for c in cs {
            kw += place(c, depth + 1, x0 + kw, kids, wf, pos, md) + S_H_GAP;
        }
        if !cs.is_empty() {
            kw -= S_H_GAP;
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
            cursor += place(root, 0, cursor, &kids, &width_of, &mut pos, &mut max_depth) + S_H_GAP;
        }
    }
    let height = if pos.is_empty() {
        0.0
    } else {
        (max_depth + 1) as f32 * SNODE_H + max_depth as f32 * S_V_GAP
    };
    ShapeLayoutResult {
        pos,
        width: (cursor - S_H_GAP).max(0.0),
        height,
    }
}
