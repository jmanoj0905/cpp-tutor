//! The site's `CallTreePanel`: the whole run as an SVG-like canvas inside a
//! dotted box, panned by dragging and zoomed by the wheel or the + / −
//! buttons. It opens as big as can be read, and Fit shows all of it; clicking a node opens its `NodeDetail`. Selection is an
//! invocation, so it survives stepping.
use crate::{
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    theme::{css_galley, dotted_in, half_leading, Theme as T},
    views::{call_log, node_detail},
};
use eframe::egui::*;
use engine::{
    analysis::calls::{call_label, final_label, CallTree, CallTreeNode, NodeState},
    Session,
};
use layout::tree::{
    crossing, layout_tree, node_width, Camera, Node, NodePos, NODE_H, READABLE_TEXT, V_GAP,
};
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
    /// The tree is shown as [`Camera::open`] puts it, until the user pans
    /// or zooms: the pane size it was put for, if it was already.
    fitted: Option<Option<Vec2>>,
    /// Fit was pressed: all of the tree, however small.
    whole: bool,
    placed: Option<Rc<Placed>>,
}

/// Where the nodes of one tree go: the same at every step.
struct Placed {
    /// Keeps the tree this is for from being taken for a later one.
    root: Arc<CallTreeNode>,
    /// By node id, like [`CallTree::nodes`].
    pos: Vec<NodePos>,
    /// The calls with as many callers as its place, left to right.
    levels: Vec<Vec<usize>>,
    /// The box around all of them.
    all: layout::tree::Rect,
}

impl Placed {
    fn new(tree: &CallTree) -> Option<Placed> {
        let roots: Vec<_> = tree.roots.iter().map(|n| layout_node(n)).collect();
        let pos = layout_tree(&roots);
        let pos: Vec<NodePos> = tree.nodes.iter().map(|n| pos[&n.id]).collect();
        let mut levels: Vec<Vec<usize>> = Vec::new();
        for id in 0..pos.len() {
            let depth = tree.depth(id);
            if depth == levels.len() {
                levels.push(Vec::new());
            }
            levels[depth].push(id);
        }
        let left = pos.iter().map(|p| p.x - p.w / 2.);
        let left = left.fold(f32::INFINITY, f32::min);
        let right = pos.iter().map(|p| p.x + p.w / 2.).fold(0., f32::max);
        Some(Placed {
            root: tree.roots.first()?.clone(),
            all: layout::tree::Rect {
                x: left,
                y: 0.,
                w: right - left,
                h: levels.len() as f32 * (NODE_H + V_GAP) - V_GAP,
            },
            pos,
            levels,
        })
    }
}

impl State {
    fn placed(&mut self, tree: &CallTree) -> Option<Rc<Placed>> {
        let root = tree.roots.first()?;
        if !matches!(&self.placed, Some(p) if Arc::ptr_eq(&p.root, root)) {
            self.placed = Placed::new(tree).map(Rc::new);
            if self.fitted.is_some() {
                self.fitted = Some(None);
            }
        }
        self.placed.clone()
    }
}
impl Default for State {
    fn default() -> Self {
        State {
            camera: Camera::default(),
            selected: None,
            collapsed: HashMap::new(),
            expanded: HashSet::new(),
            followed: None,
            tree_followed: None,
            fitted: Some(None),
            whole: false,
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

/// The line down to a call: width, colour and opacity.
pub fn edge_look(state: NodeState, lit: bool) -> (f32, Color32, f32) {
    match state {
        NodeState::Current => (2., T::BLUE, 1.),
        NodeState::Future if !lit => (1.5, T::INK_SOFT, 0.25),
        _ => (1.5, T::INK_SOFT, 1.),
    }
}

/// About as many lines as there are pixels between two levels.
const BAND: usize = 32;
/// The most characters a box is made wide enough for.
const TRIM: usize = 32;
/// `s` in at most `most` characters; nothing when that says too little.
fn shorten(s: &str, most: usize) -> String {
    if s.chars().count() <= most {
        s.to_owned()
    } else if most < 4 {
        String::new()
    } else {
        format!("{}…", s.chars().take(most - 1).collect::<String>())
    }
}
fn layout_node(n: &CallTreeNode) -> Node {
    Node {
        id: n.id,
        width: node_width(&shorten(&final_label(n), TRIM)),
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
        call_log::show(ui, s.call_tree(), step, state, rec);
    } else {
        canvas(ui, s.call_tree(), step, state, rec);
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

/// The tree itself. Only the calls in view are looked at, so a frame costs
/// the same however many calls the program made.
pub fn canvas(
    ui: &mut Ui,
    tree: &CallTree,
    step: usize,
    state: &mut State,
    rec: &mut SceneRecorder,
) {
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
    let Some(placed) = state.placed(tree) else {
        return;
    };
    let current = tree.current(step);
    let size = layout::tree::Size {
        w: view.width(),
        h: view.height(),
    };
    let world = |id: usize| {
        let p = placed.pos[id];
        layout::tree::Rect {
            x: p.x - p.w / 2.,
            y: p.y,
            w: p.w,
            h: NODE_H,
        }
    };
    // Fitted until the user pans or zooms; again when the pane or the tree
    // changes.
    if state.fitted.is_some_and(|to| to != Some(view.size())) {
        let call = current.unwrap_or(0);
        let callers = std::iter::successors(tree.parent(call), |&c| tree.parent(c));
        let whole = Camera::whole(placed.all, size).filter(|_| state.whole);
        state.camera = whole
            .unwrap_or_else(|| Camera::open(placed.all, world(call), callers.map(world), size));
        state.fitted = Some(Some(view.size()));
    }
    let response = ui.interact(view, Id::new("call-tree-canvas"), Sense::click_and_drag());
    if response.dragged() {
        let d = response.drag_delta();
        state.camera = state.camera.pan(d.x, d.y);
        state.fitted = None;
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0. {
            let at = response.hover_pos().unwrap_or(view.center()) - view.min;
            state.camera =
                state
                    .camera
                    .zoom_at(if scroll > 0. { 1.15 } else { 1. / 1.15 }, at.x, at.y);
            state.fitted = None;
        }
    }
    // Keep the current invocation in view while stepping (on a step change
    // only, as the site's effect on `[step, tree, pos]`).
    let follow = state.tree_followed != Some(step);
    state.tree_followed = Some(step);
    if let Some(id) = current.filter(|_| follow) {
        state.camera = state.camera.follow_if_offscreen(world(id), size, 24.);
    }
    let cam = state.camera;
    let screen = |x: f32, y: f32| view.min + vec2((x - cam.x) * cam.zoom, (y - cam.y) * cam.zoom);
    let p = ui.painter().with_clip_rect(view.intersect(ui.clip_rect()));
    let selected = state.selected.and_then(|id| tree.nodes.get(id));
    let lit = |id: usize, st: NodeState| {
        st == NodeState::Future
            && selected.is_some_and(|sel| tree.nodes[id].enter_step <= sel.enter_step)
    };
    let mut clicked_node = None;
    let (mut unnamed, mut cut) = (false, false);
    let ctx = ui.ctx().clone();
    // The levels in view, and in each the calls (and the lines down to
    // them) between the pane's sides.
    let level = NODE_H + V_GAP;
    let (left, right) = (cam.x, cam.x + size.w / cam.zoom);
    let first = (cam.y / level).floor().max(0.) as usize;
    let last = ((cam.y + size.h / cam.zoom) / level).ceil().max(0.) as usize + 1;
    let levels = first..last.min(placed.levels.len());
    let boxed = |id: usize| {
        let p = placed.pos[id];
        (p.x - p.w / 2., p.x + p.w / 2.)
    };
    for row in placed.levels.get(levels.clone()).unwrap_or_default() {
        let span = |i: usize| {
            let (x, up) = (placed.pos[row[i]].x, tree.parent(row[i]));
            let px = up.map_or(x, |up| placed.pos[up].x);
            (x.min(px) - 2., x.max(px) + 2.)
        };
        let lines = crossing(row.len(), span, left, right);
        let ends = crossing(row.len(), |i| boxed(row[i]), left, right);
        // A caller of thousands draws a solid band of lines to calls out of
        // view: a line a pixel is as many as can be told apart.
        let few = |r: std::ops::Range<usize>| r.clone().step_by(r.len() / BAND + 1);
        let before = lines.start..ends.start.max(lines.start);
        let after = ends.end.min(lines.end)..lines.end;
        for i in few(before).chain(ends).chain(few(after)) {
            let id = row[i];
            let Some(pp) = tree.parent(id).map(|id| placed.pos[id]) else {
                continue;
            };
            let st = tree.state(id, step);
            let a = screen(pp.x, pp.y + NODE_H);
            let b = screen(placed.pos[id].x, placed.pos[id].y);
            let (w, c, o) = edge_look(st, lit(id, st));
            let mut ep = p.clone();
            ep.multiply_opacity(o);
            ep.line_segment([a, b], Stroke::new(w * cam.zoom, c));
            // A vertical edge has no box to compare (the site's getBBox
            // is zero-wide and its capture drops it).
            if (a.x - b.x).abs() > 0.01 {
                rec.node(
                    || format!("tree.edge[{id}]"),
                    Rect::from_two_pos(a, b),
                    NodeStyle::new().border(Line::solid(w, c)).opacity(o),
                );
            }
        }
    }
    for row in placed.levels.get(levels).unwrap_or_default() {
        for &id in &row[crossing(row.len(), |i| boxed(row[i]), left, right)] {
            let n = &tree.nodes[id];
            let at = placed.pos[id];
            let st = tree.state(id, step);
            let look = node_look(st, selected.is_some_and(|x| x.id == id), lit(id, st));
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
                || format!("tree.node[{id}]"),
                r,
                NodeStyle::new()
                    .fill(look.fill)
                    .border(look.stroke)
                    .opacity(look.opacity),
            );
            let full = if st == NodeState::Returned {
                final_label(n)
            } else {
                call_label(n)
            };
            // Zoomed out, the text stops shrinking and is cut to its box.
            let px = (12. * cam.zoom).max(READABLE_TEXT);
            let text = shorten(&full, TRIM.min(((r.width() - 4.) / (0.6 * px)) as usize));
            let line = 16. * px / 12.;
            let named = !text.is_empty() && line <= r.height();
            unnamed |= !named;
            cut |= current == Some(id) && (!named || text != shorten(&full, TRIM));
            if named {
                let f = FontSpec::mono(px);
                let g = css_galley(&ctx, &text, f, 0., line, T::INK, None);
                let tr = Rect::from_center_size(r.center(), vec2(g.size().x, line));
                np.galley(tr.min + vec2(0., half_leading(&ctx, f, line)), g, T::INK);
                rec.node(
                    || format!("tree.node[{id}].label"),
                    tr,
                    NodeStyle::new()
                        .text(&text, f, T::INK)
                        .opacity(look.opacity),
                );
            }
            let hit = ui.interact(r, Id::new(("call-tree-node", id)), Sense::click());
            if hit.clicked() {
                clicked_node = Some(id)
            }
            if text != full {
                hit.on_hover_text(RichText::new(full).monospace());
            }
        }
    }
    // Too far out to read: the call that runs has its name beside its box.
    if unnamed {
        let hint = "Point at a box to read its call";
        let font = FontSpec::mono(12.);
        let r = Rect::from_min_size(
            view.left_bottom() + vec2(8., -24.),
            vec2(hint.len() as f32 * 7.2 + 8., 16.),
        );
        p.rect_filled(r, 0., T::CODE_BG);
        let g = css_galley(&ctx, hint, font, 0., 16., T::INK_SOFT, None);
        let lead = vec2(4., half_leading(&ctx, font, 16.));
        p.galley(r.min + lead, g, T::INK_SOFT);
        rec.node(
            || "tree.hint".into(),
            r,
            NodeStyle::new().text(hint, font, T::INK_SOFT),
        );
    }
    let of = |id: usize| {
        let w = world(id);
        Rect::from_min_size(screen(w.x, w.y), vec2(w.w, w.h) * cam.zoom)
    };
    if let Some(id) = current.filter(|_| cut) {
        let (r, n) = (of(id), &tree.nodes[id]);
        let name = shorten(&call_label(n), TRIM);
        let font = FontSpec::new(12., 700);
        let size = vec2(name.chars().count() as f32 * 7.2 + 12., 20.);
        // Under its box, where only lines are.
        let most = view.max - size - vec2(4., 4.);
        let at = pos2(r.center().x - size.x / 2., r.bottom() + 4.);
        let at = pos2(
            at.x.min(most.x).max(view.left() + 4.),
            at.y.min(most.y).max(view.top() + 4.),
        );
        let tag = Rect::from_min_size(at, size);
        p.rect_filled(tag, 0., T::BLUE_PALE);
        p.rect_stroke(tag, 0., Stroke::new(1., T::BLUE), StrokeKind::Inside);
        let g = css_galley(&ctx, &name, font, 0., 16., T::INK, None);
        let lead = vec2(6., 2. + half_leading(&ctx, font, 16.));
        p.galley(tag.min + lead, g, T::INK);
        rec.node(
            || "tree.current".into(),
            tag,
            NodeStyle::new()
                .fill(T::BLUE_PALE)
                .border(Line::solid(1., T::BLUE))
                .text(&name, font, T::INK),
        );
    }
    // Top right: Fit, then the site's two 28px buttons, 4px apart.
    let zoom = Rect::from_min_size(area.right_top() + vec2(-8. - 104., 8.), vec2(104., 28.));
    rec.node(|| "tree.zoom".into(), zoom, NodeStyle::new());
    let mut x = zoom.left();
    for (label, id, width, tip) in [
        ("Fit", "tree.zoom.fit", 40., "Show the whole tree"),
        ("+", "tree.zoom.in", 28., "Zoom in (or scroll up)"),
        ("−", "tree.zoom.out", 28., "Zoom out (or scroll down)"),
    ] {
        let b = Rect::from_min_size(pos2(x, zoom.top()), vec2(width, 28.));
        x = b.right() + 4.;
        let hit = ui
            .interact(b, Id::new(id), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(tip);
        let color = if hit.hovered() { T::INK } else { T::INK_SOFT };
        p.rect_filled(b, 0., T::PANEL);
        dotted_in(&p, b, T::INK);
        let f = FontSpec::mono(if label.len() == 3 && label.is_ascii() {
            12.
        } else {
            16.
        });
        let g = css_galley(&ctx, label, f, 0., 20., color, None);
        let lead = vec2(0., half_leading(&ctx, f, 20.));
        p.galley(b.center() - g.size() / 2. + lead, g, color);
        rec.node(
            || id.into(),
            b,
            NodeStyle::new()
                .fill(T::PANEL)
                .border(Line::dotted(T::INK))
                .text(label, f, color),
        );
        if hit.clicked() {
            state.fitted = if label == "Fit" {
                state.tree_followed = None;
                state.whole = true;
                ctx.request_repaint();
                Some(None)
            } else {
                let factor = if label == "+" { 1.25 } else { 1. / 1.25 };
                // About the call that runs, which stays where it is.
                let mid = current.map(|id| of(id).center());
                let mid = mid.filter(|c| view.contains(*c)).unwrap_or(view.center()) - view.min;
                state.camera = state.camera.zoom_at(factor, mid.x, mid.y);
                None
            }
        }
    }
    if let Some(id) = clicked_node {
        state.select(id)
    } else if response.clicked() {
        // A background click (not a pan) deselects.
        state.close_detail();
    }
}
