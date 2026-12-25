//! The site's `CallTreePanel`: the whole run as an SVG-like canvas inside a
//! dotted box, panned by dragging and zoomed by the wheel or the + / −
//! buttons; clicking a node opens its `NodeDetail`. Selection is an
//! invocation, so it survives stepping.
use crate::{
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    theme::{css_galley, dotted_in, half_leading, Theme as T},
    views::{call_log, node_detail},
};
use eframe::egui::*;
use engine::{
    analysis::calls::{final_label, node_state, CallTree, CallTreeNode, NodeState},
    Session,
};
use layout::tree::{layout_tree, node_width, Camera, Node, NodePos, NODE_H};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

pub struct State {
    pub camera: Camera,
    pub selected: Option<usize>,
    pub collapsed: HashMap<usize, bool>,
    pub expanded: HashSet<String>,
    /// The step the log last scrolled its current row into view for.
    pub(crate) followed: Option<usize>,
    /// The step the canvas last followed the current call for: the site
    /// follows on a step change only, never fighting a manual pan.
    pub(crate) tree_followed: Option<usize>,
    placed: Option<Rc<Placed>>,
}

/// Where the nodes of one tree go: the same at every step.
struct Placed {
    /// Keeps the tree this is for from being taken for a later one.
    root: Arc<CallTreeNode>,
    /// By node id, like [`CallTree::nodes`].
    pos: Vec<NodePos>,
    parent: Vec<Option<usize>>,
}

impl Placed {
    fn new(tree: &CallTree) -> Option<Placed> {
        let roots: Vec<_> = tree.roots.iter().map(|n| layout_node(n)).collect();
        let pos = layout_tree(&roots);
        let mut parent = vec![None; tree.nodes.len()];
        for n in &tree.nodes {
            for c in &n.children {
                parent[c.id] = Some(n.id);
            }
        }
        Some(Placed {
            root: tree.roots.first()?.clone(),
            pos: tree.nodes.iter().map(|n| pos[&n.id]).collect(),
            parent,
        })
    }
}

impl State {
    fn placed(&mut self, tree: &CallTree) -> Option<Rc<Placed>> {
        let root = tree.roots.first()?;
        if !matches!(&self.placed, Some(p) if Arc::ptr_eq(&p.root, root)) {
            self.placed = Placed::new(tree).map(Rc::new);
        }
        self.placed.clone()
    }
}
impl Default for State {
    fn default() -> Self {
        State {
            // `useState<Camera>({ x: -24, y: -24, scale: 1 })`.
            camera: Camera {
                x: -24.,
                y: -24.,
                zoom: 1.,
            },
            selected: None,
            collapsed: HashMap::new(),
            expanded: HashSet::new(),
            followed: None,
            tree_followed: None,
            placed: None,
        }
    }
}

impl State {
    /// Closes the open node detail. Returns whether one was open (so Esc is
    /// spent on it).
    pub fn close_detail(&mut self) -> bool {
        self.expanded.clear();
        self.selected.take().is_some()
    }
    /// Opens `id`'s detail with its variables collapsed.
    pub fn select(&mut self, id: usize) {
        if self.selected != Some(id) {
            self.expanded.clear()
        }
        self.selected = Some(id)
    }
}

/// How a node draws: the `.ct-*` classes resolved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeLook {
    pub fill: Color32,
    pub stroke: Line,
    pub opacity: f32,
}
/// `.ct-node rect` (white, dotted ink), `.ct-current` (blue-pale fill, 2px
/// blue), `.ct-on-stack` (2px blue), `.ct-selected` (2px blue-deep, after
/// the others), `.ct-future` (0.25 unless preview-lit).
pub fn node_look(state: NodeState, selected: bool, lit: bool) -> NodeLook {
    let mut fill = T::PANEL;
    let mut stroke = Line::dotted(T::INK);
    match state {
        NodeState::Current => {
            fill = T::BLUE_PALE;
            stroke = Line::solid(2., T::BLUE)
        }
        NodeState::OnStack => stroke = Line::solid(2., T::BLUE),
        _ => {}
    }
    if selected {
        stroke = Line::solid(2., T::BLUE_DEEP)
    }
    NodeLook {
        fill,
        stroke,
        opacity: if state == NodeState::Future && !lit {
            0.25
        } else {
            1.
        },
    }
}

fn trim(s: &str) -> String {
    if s.chars().count() > 32 {
        format!("{}…", s.chars().take(31).collect::<String>())
    } else {
        s.to_owned()
    }
}
fn layout_node(n: &CallTreeNode) -> Node {
    Node {
        id: n.id,
        width: node_width(&trim(&final_label(n))),
        children: n.children.iter().map(|c| layout_node(c)).collect(),
    }
}

pub fn show(
    ui: &mut Ui,
    s: &Session,
    step: usize,
    state: &mut State,
    log: bool,
    rec: &mut SceneRecorder,
) {
    let area = ui.max_rect();
    if log {
        call_log::show(ui, s, step, state, rec);
    } else {
        canvas(ui, s, step, state, rec);
    }
    if let Some(id) = state.selected {
        if let Some(node) = s.call_tree().nodes.get(id) {
            if node_detail::show(ui, area, s, node, state, rec) {
                state.close_detail();
            }
        } else {
            state.selected = None
        }
    }
}

fn canvas(ui: &mut Ui, s: &Session, step: usize, state: &mut State, rec: &mut SceneRecorder) {
    let area = ui.max_rect();
    rec.node(|| "tree".into(), area, NodeStyle::new());
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    p.rect_filled(area, 0., T::CODE_BG);
    dotted_in(&p, area, T::INK);
    rec.node(
        || "tree.canvas".into(),
        area,
        NodeStyle::new()
            .fill(T::CODE_BG)
            .border(Line::dotted(T::INK)),
    );
    // The SVG's viewport is inside its 1px border.
    let view = area.shrink(1.);
    let tree = s.call_tree();
    let placed = state.placed(tree);
    let placed = placed.as_deref();
    let response = ui.interact(view, Id::new("call-tree-canvas"), Sense::click_and_drag());
    if response.dragged() {
        let d = response.drag_delta();
        state.camera = state.camera.pan(d.x, d.y);
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0. {
            let at = response.hover_pos().unwrap_or(view.center()) - view.min;
            state.camera =
                state
                    .camera
                    .zoom_at(if scroll > 0. { 1.15 } else { 1. / 1.15 }, at.x, at.y);
        }
    }
    // Keep the current invocation in view while stepping (on a step change
    // only, as the site's effect on `[step, tree, pos]`).
    let follow = state.tree_followed != Some(step);
    state.tree_followed = Some(step);
    let current = tree
        .nodes
        .iter()
        .find(|n| node_state(n, step) == NodeState::Current);
    if let Some(n) = current.filter(|_| follow) {
        if let Some(p) = placed.map(|p| p.pos[n.id]) {
            state.camera = state.camera.follow_if_offscreen(
                layout::tree::Rect {
                    x: p.x - p.w / 2.,
                    y: p.y,
                    w: p.w,
                    h: NODE_H,
                },
                layout::tree::Size {
                    w: view.width(),
                    h: view.height(),
                },
                24.,
            );
        }
    }
    let cam = state.camera;
    let screen = |x: f32, y: f32| view.min + vec2((x - cam.x) * cam.zoom, (y - cam.y) * cam.zoom);
    let p = ui.painter().with_clip_rect(view.intersect(ui.clip_rect()));
    let selected = state.selected.and_then(|id| tree.nodes.get(id));
    let mut clicked_node = None;
    let font = FontSpec::mono(12.);
    let ctx = ui.ctx().clone();
    // Pre-order, as the site renders: each node's edge in, then the node.
    for n in &tree.nodes {
        let Some(placed) = placed else { break };
        let at = placed.pos[n.id];
        let st = node_state(n, step);
        let lit =
            selected.is_some_and(|sel| st == NodeState::Future && n.enter_step <= sel.enter_step);
        let look = node_look(st, selected.is_some_and(|x| x.id == n.id), lit);
        if let Some(pp) = placed.parent[n.id].map(|id| placed.pos[id]) {
            let a = screen(pp.x, pp.y + NODE_H);
            let b = screen(at.x, at.y);
            let (w, c) = if st == NodeState::Current {
                (2., T::BLUE)
            } else {
                (1.5, T::INK_SOFT)
            };
            let o = if st == NodeState::Future && !lit {
                0.25
            } else {
                1.
            };
            if view.intersects(Rect::from_two_pos(a, b).expand(w * cam.zoom)) {
                let mut ep = p.clone();
                ep.multiply_opacity(o);
                ep.line_segment([a, b], Stroke::new(w * cam.zoom, c));
            }
            // A vertical edge has no box to compare (the site's getBBox
            // is zero-wide and its capture drops it).
            if (a.x - b.x).abs() > 0.01 {
                rec.node(
                    || format!("tree.edge[{}]", n.id),
                    Rect::from_two_pos(a, b),
                    NodeStyle::new().border(Line::solid(w, c)).opacity(o),
                );
            }
        }
        let r = Rect::from_min_size(
            screen(at.x - at.w / 2., at.y),
            vec2(at.w, NODE_H) * cam.zoom,
        );
        if !view.intersects(r) {
            continue;
        }
        let mut np = p.clone();
        np.multiply_opacity(look.opacity);
        np.rect_filled(r, 0., look.fill);
        match look.stroke.style {
            layout::scene::BorderStyle::Dotted => dotted_in(&np, r, look.stroke.color),
            _ => {
                np.rect_stroke(
                    r,
                    0.,
                    Stroke::new(look.stroke.width * cam.zoom, look.stroke.color),
                    StrokeKind::Middle,
                );
            }
        }
        rec.node(
            || format!("tree.node[{}]", n.id),
            r,
            NodeStyle::new()
                .fill(look.fill)
                .border(look.stroke)
                .opacity(look.opacity),
        );
        let text = trim(&if st == NodeState::Returned {
            final_label(n)
        } else {
            n.label.clone()
        });
        let f = FontSpec::mono(12. * cam.zoom);
        let g = css_galley(&ctx, &text, f, 0., 16. * cam.zoom, T::INK, None);
        let tr = Rect::from_center_size(r.center(), vec2(g.size().x, 16. * cam.zoom));
        let lead = half_leading(&ctx, f, 16. * cam.zoom);
        np.galley(tr.min + vec2(0., lead), g, T::INK);
        rec.node(
            || format!("tree.node[{}].label", n.id),
            tr,
            NodeStyle::new()
                .text(&text, font, T::INK)
                .opacity(look.opacity),
        );
        let hit = ui.interact(r, Id::new(("call-tree-node", n.id)), Sense::click());
        if hit.clicked() {
            clicked_node = Some(n.id)
        }
    }
    // `.calltree-zoom`: top-right, two 28px buttons 4px apart.
    let zoom = Rect::from_min_size(area.right_top() + vec2(-8. - 60., 8.), vec2(60., 28.));
    rec.node(|| "tree.zoom".into(), zoom, NodeStyle::new());
    for (i, (label, id, factor)) in [
        ("+", "tree.zoom.in", 1.25),
        ("−", "tree.zoom.out", 1. / 1.25),
    ]
    .into_iter()
    .enumerate()
    {
        let b = Rect::from_min_size(zoom.min + vec2(i as f32 * 32., 0.), vec2(28., 28.));
        let hit = ui
            .interact(b, Id::new(id), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let color = if hit.hovered() { T::INK } else { T::INK_SOFT };
        p.rect_filled(b, 0., T::PANEL);
        dotted_in(&p, b, T::INK);
        let f = FontSpec::mono(16.);
        let g = css_galley(&ctx, label, f, 0., b.height(), color, None);
        p.galley(b.center() - g.size() / 2., g, color);
        rec.node(
            || id.into(),
            b,
            NodeStyle::new()
                .fill(T::PANEL)
                .border(Line::dotted(T::INK))
                .text(label, f, color),
        );
        if hit.clicked() {
            state.camera = state
                .camera
                .zoom_at(factor, view.width() / 2., view.height() / 2.);
        }
    }
    if let Some(id) = clicked_node {
        state.select(id)
    } else if response.clicked() {
        // A background click (not a pan) deselects.
        state.close_detail();
    }
}
