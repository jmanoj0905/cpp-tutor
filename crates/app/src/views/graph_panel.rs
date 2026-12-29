//! The site's `GraphPanel`: an auto / graph / grid strip, then the scene
//! drawn in a 320-unit square viewBox scaled to fit (at most `--graph-max`,
//! 560) and centred; clicking a node shows "node N — inspected at step S"
//! with a ×.
use super::{node_detail::close_button, panels::strip};
use crate::{
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    theme::{css_galley, dotted_in, half_leading, on_yellow, Theme as T},
};
use eframe::egui::*;
use engine::{
    analysis::graph::{graph_as, GraphEdge, GraphKind, GraphScene},
    analysis::shapes::Role,
    Session,
};
use layout::{
    graph::{
        chains, extent, is_doubly_linked, positions, route, spacing, tree, Link, Outline, Path,
        Route, CIRCLE_MAX,
    },
    panels::step_number,
};
use std::collections::HashMap;

/// A node's state at this step, as the site's `.graph-node.is-*` classes.
#[derive(Clone, Copy, Debug, Default)]
pub struct NodeCues {
    pub current: bool,
    pub visited: bool,
    pub frontier: bool,
    pub flashed: bool,
    pub detached: bool,
    pub selected: bool,
}
/// How a node draws: its fill, the opacity of its shape (fill and stroke),
/// an optional 2px ring and its text colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeLook {
    pub fill: Color32,
    pub opacity: f32,
    pub ring: Option<Stroke>,
    pub text: Color32,
}
/// The site's `.graph-node` rules: shapes at 0.4 until visited, current or
/// frontier; current and flashed fill yellow; frontier a 2px blue ring,
/// selection a 2px deep-blue one (both keep the `1 1` dash); detached
/// shapes 0.25, their text 0.4.
pub fn node_look(c: NodeCues) -> NodeLook {
    let opacity = if c.detached {
        0.25
    } else if c.visited || c.current || c.frontier {
        1.
    } else {
        0.4
    };
    let ring = if c.selected {
        Some(Stroke::new(2., T::blue_deep()))
    } else if c.frontier {
        Some(Stroke::new(2., T::blue()))
    } else {
        None
    };
    NodeLook {
        fill: if c.current || c.flashed {
            T::yellow()
        } else {
            T::panel()
        },
        opacity,
        ring,
        text: if c.detached {
            T::ink().gamma_multiply(0.4)
        } else {
            T::ink()
        },
    }
}

const MODES: [&str; 3] = ["auto", "graph", "grid"];
const MODE_TIPS: [&str; 3] = [
    "Draws the data as what the program uses it for",
    "Draws the data as nodes with lines between them",
    "Draws the data as a grid of cells",
];
/// Why there is no picture.
fn nothing(s: &Session, step: usize, mode: usize) -> &'static str {
    if mode != 0 && graph_as(s, step, MODES[0]).is_some() {
        return [
            "",
            "This data is not a graph: see auto",
            "This data is not a grid: see auto",
        ][mode];
    }
    "Nothing to draw at this step: its data is not there yet, or gone"
}
/// The viewBox and its padding; circle radius; list box.
const W: f32 = 320.;
const PAD: f32 = 24.;
/// From one box of a list to the next.
const COLUMN: f32 = 56.;
const NODE_R: f32 = 14.;
const BOX: Vec2 = vec2(34., 22.);
/// A character and a line of the diagram's text.
const CHAR_W: f32 = 7.2;
const LINE_H: f32 = 16.;
/// The longest variable name written by a node.
const NAME: usize = 10;
/// `--graph-max`.
const MAX: f32 = 560.;

/// How an edge draws: its width, its colour, and whether it is dashed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeLook {
    pub width: f32,
    pub color: Color32,
    pub dashed: bool,
}
pub fn edge_look(on_path: bool, dangling: bool) -> EdgeLook {
    EdgeLook {
        width: if on_path && !dangling { 2.5 } else { 1. },
        color: if dangling { T::red() } else { T::blue() },
        dashed: dangling,
    }
}
fn look_of(e: &GraphEdge) -> EdgeLook {
    let mut look = edge_look(e.on_path, e.dangling == Some(true));
    // The way back is fainter than the way on.
    if e.role == Role::Prev {
        look.color = T::ink_soft()
    }
    look
}

/// Something written by a node.
struct Note {
    node: usize,
    what: &'static str,
    text: String,
    at: layout::Rect,
}
/// Where everything goes, in the viewBox: worked out once a step.
struct Drawing {
    /// The viewBox: `W` by `W`, larger where a tree or a list needs it.
    size: Vec2,
    /// Nodes are boxes, not circles.
    boxed: bool,
    points: Vec<(f32, f32)>,
    /// Half a node's width and height.
    half: (f32, f32),
    /// How much smaller than usual text is, among crowded nodes.
    text: f32,
    /// Each edge between two nodes shown, by its index.
    routes: Vec<(usize, Route)>,
    notes: Vec<Note>,
    /// The name of the values by the nodes, where it had no room there.
    caption: Option<String>,
    cues: Vec<NodeCues>,
    order: Vec<Option<usize>>,
    dist: Vec<Option<String>>,
}
fn overlaps(a: &layout::Rect, b: &layout::Rect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}
fn short_name(name: &str) -> String {
    if name.chars().count() <= NAME {
        return name.to_owned();
    }
    let mut s: String = name.chars().take(NAME - 1).collect();
    s.push('…');
    s
}
fn edge_text(e: &GraphEdge) -> Option<String> {
    match (e.weight, &e.label) {
        (Some(w), _) => Some(w.to_string()),
        (None, l) => l.clone(),
    }
}
impl Drawing {
    fn new(g: &GraphScene) -> Drawing {
        let ids: HashMap<&str, usize> = g
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.as_str(), i))
            .collect();
        let ends: Vec<_> = g
            .edges
            .iter()
            .enumerate()
            .filter_map(|(i, e)| Some((i, *ids.get(e.from.as_str())?, *ids.get(e.to.as_str())?, e)))
            .collect();
        let slots: Vec<_> = ends.iter().map(|&(_, a, b, e)| (a, b, e.slot)).collect();
        // Pointers are named over a node, the first row's too.
        let pad = match g.kind {
            GraphKind::Tree | GraphKind::List | GraphKind::Trie => PAD + 10.,
            _ => PAD,
        };
        let n = g.nodes.len();
        let list =
            g.kind == GraphKind::List || g.kind == GraphKind::Tree && is_doubly_linked(n, &slots);
        // A list's own rows, and which edges pass other nodes of a row.
        let mut row = vec![(0, 0); n];
        let rows: Vec<Vec<usize>> = g
            .lines
            .iter()
            .map(|r| r.iter().filter_map(|id| ids.get(id.as_str()).copied()))
            .map(Iterator::collect)
            .collect();
        for (r, line) in rows.iter().enumerate() {
            for (k, &i) in line.iter().enumerate() {
                row[i] = (r, k)
            }
        }
        let passes = |a: usize, b: usize| {
            !rows.is_empty() && row[a].0 == row[b].0 && layout::shape::passes(row[a].1, row[b].1)
        };
        let cells = match g.kind {
            _ if !rows.is_empty() => {
                let down: Vec<_> = ends
                    .iter()
                    .filter(|e| e.3.role == Role::Down)
                    .map(|e| (e.1, e.2))
                    .collect();
                let at = layout::shape::place_rows(&rows, |_| 1., 0., &down);
                let cells = at.into_iter().map(|(x, y)| (x, y as f32)).collect();
                Some((cells, COLUMN, 60.))
            }
            _ if list => Some((chains(n, &slots), COLUMN, 60.)),
            GraphKind::Tree | GraphKind::Trie => Some((tree(n, &slots), 28., 56.)),
            _ => None,
        };
        let mut size = Vec2::splat(W);
        let mut points: Vec<_> = match cells {
            // At least so far apart that nodes and what is written by them
            // stay clear of each other, and at most twice that.
            Some((cells, across, down)) => {
                let (cols, rows) = extent(&cells);
                let step = |n: f32, least: f32| {
                    ((W - 2. * pad) / (n - 1.).max(1.)).clamp(least, 2. * least)
                };
                let (dx, dy) = (step(cols, across), step(rows, down));
                let span = vec2((cols - 1.) * dx, (rows - 1.) * dy);
                size = size.max(span + Vec2::splat(2. * pad));
                let from = (size - span) / 2.;
                let place = |(x, y): (f32, f32)| (from.x + x * dx, from.y + y * dy);
                cells.into_iter().map(place).collect()
            }
            None => positions(g.kind.as_str(), n, &slots, g.rows.zip(g.cols))
                .into_iter()
                .map(|(x, y)| (pad + x * (W - 2. * pad), pad + y * (W - 2. * pad)))
                .collect(),
        };
        let full = if list {
            (BOX.x / 2., BOX.y / 2.)
        } else {
            (NODE_R, NODE_R)
        };
        // Crowded nodes shrink, so that they never cover the lines between.
        let scale = (0.4 * spacing(&points) / full.0).clamp(0.2, 1.);
        let half = (full.0 * scale, full.1 * scale);
        let text = scale.max(0.6);
        let (cw, lh) = (CHAR_W * text, LINE_H * text);

        let mut cues = vec![NodeCues::default(); points.len()];
        let o = &g.overlays;
        let boxed = list || g.kind == GraphKind::Grid;
        let mut mark = |list: &[String], set: fn(&mut NodeCues)| {
            for i in list.iter().filter_map(|id| ids.get(id.as_str())) {
                set(&mut cues[*i])
            }
        };
        mark(&o.current, |c| c.current = true);
        mark(&o.visited, |c| c.visited = true);
        mark(&o.frontier, |c| c.frontier = true);
        mark(&o.detached, |c| c.detached = true);
        if boxed {
            mark(&o.flashed, |c| c.flashed = true);
        }
        let mut order = vec![None; points.len()];
        // The cells of a grid have no room for one, and are too many to
        // count: pointing at one says it.
        for (id, n) in &o.order {
            if let Some(&i) = ids.get(id.as_str()) {
                order[i] = Some(*n)
            }
        }
        let mut dist = vec![None; points.len()];
        if g.kind != GraphKind::Grid {
            for (id, v) in &g.dist {
                if let Some(&i) = ids.get(id.as_str()) {
                    dist[i] = Some(v.clone())
                }
            }
        }
        // Where the node over each stands, in a tree.
        let mut above_of = vec![None; points.len()];
        if matches!(g.kind, GraphKind::Tree | GraphKind::Trie) && !list {
            for &(_, a, b, _) in &ends {
                if points[a].1 < points[b].1 {
                    above_of[b].get_or_insert(points[a].0);
                }
            }
        }
        let mut fingers = vec![None; points.len()];
        for (id, names) in o.fingers.iter().filter(|f| !f.1.is_empty()) {
            if let Some(&i) = ids.get(id.as_str()) {
                fingers[i] = Some(names.join(" "))
            }
        }

        let mut nodes: Vec<layout::Rect> = points
            .iter()
            .map(|c| layout::Rect {
                left: c.0 - half.0,
                top: c.1 - half.1,
                right: c.0 + half.0,
                bottom: c.1 + half.1,
            })
            .collect();
        // Nodes in a ring write on its outside, where no line runs.
        let ring =
            matches!(g.kind, GraphKind::Adjlist | GraphKind::Matrix) && points.len() <= CIRCLE_MAX;
        let width = |t: &str| t.chars().count() as f32 * cw + 2.;
        let write = |name: Option<&str>, outward: bool| {
            let mut notes = Vec::new();
            for (i, &(x, y)) in points.iter().enumerate() {
                let mut lines = Vec::new();
                if let Some(v) = &dist[i] {
                    lines.push((
                        "dist",
                        match name {
                            Some(n) => format!("{n} {v}"),
                            None => v.clone(),
                        },
                    ))
                }
                if let Some(n) = order[i].filter(|_| ring || list) {
                    lines.push(("order", format!("#{n}")))
                }
                let above = ring && y < W / 2. - 1.;
                let high = lines.len() as f32 * lh;
                let wide = lines.iter().map(|l| width(&l.1)).fold(0., f32::max);
                // Above or below the node, or straight away from the ring.
                let (cx, cy) = if outward {
                    let (dx, dy) = (x - W / 2., y - W / 2.);
                    let len = dx.hypot(dy).max(1.);
                    let (dx, dy) = (dx / len, dy / len);
                    let off = ((half.0 + 2. + wide / 2.) / dx.abs())
                        .min((half.1 + 2. + high / 2.) / dy.abs());
                    (x + dx * off, y + dy * off)
                } else {
                    let off = half.1 + 2. + high / 2.;
                    (x, if above { y - off } else { y + off })
                };
                // The value stands next to its node.
                if above {
                    lines.reverse()
                }
                for (k, (what, text)) in lines.into_iter().enumerate() {
                    let top = cy - high / 2. + k as f32 * lh;
                    let w = width(&text);
                    notes.push(Note {
                        node: i,
                        what,
                        text,
                        at: layout::Rect {
                            left: cx - w / 2.,
                            top,
                            right: cx + w / 2.,
                            bottom: top + lh,
                        },
                    })
                }
                if let Some(n) = order[i].filter(|_| !ring && !boxed) {
                    // Beside it: the lines of a tree run up and down.
                    let text = format!("#{n}");
                    let left = x + half.0 + 1.;
                    let top = y - lh / 2.;
                    notes.push(Note {
                        node: i,
                        what: "order",
                        at: layout::Rect {
                            left,
                            top,
                            right: left + width(&text),
                            bottom: top + lh,
                        },
                        text,
                    })
                }
                if let Some(names) = &fingers[i] {
                    let w = width(names);
                    // In a tree the arrow from above comes down on the side
                    // of the parent: the name stands on the other.
                    let left = match above_of[i] {
                        Some(px) if px > x => x - w - 3.,
                        Some(_) => x + 3.,
                        None => x - w / 2.,
                    };
                    let top = y - half.1 - 2. - lh;
                    notes.push(Note {
                        node: i,
                        what: "finger",
                        text: names.clone(),
                        at: layout::Rect {
                            left,
                            top,
                            right: left + w,
                            bottom: top + lh,
                        },
                    })
                }
            }
            // Names that would run into each other go one over the other.
            for i in 0..notes.len() {
                if notes[i].what != "finger" {
                    continue;
                }
                let hit = |at: &layout::Rect| {
                    let mut other = notes[..i].iter().filter(|n| n.what == "finger");
                    other.any(|n| overlaps(&n.at, at))
                };
                let mut at = notes[i].at;
                for _ in 0..3 {
                    if !hit(&at) {
                        break;
                    }
                    at.top -= lh;
                    at.bottom -= lh;
                }
                notes[i].at = at
            }
            notes
        };
        let name = g.dist_name.as_deref().map(short_name);
        let clear = |notes: &[Note]| {
            notes.iter().enumerate().all(|(i, a)| {
                a.at.left >= 0.
                    && a.at.right <= size.x
                    && !notes[i + 1..].iter().any(|b| overlaps(&a.at, &b.at))
                    && !nodes.iter().any(|b| overlaps(&a.at, b))
            })
        };
        let mut notes = write(name.as_deref(), false);
        let mut caption = None;
        if (ring || points.len() > CIRCLE_MAX) && notes.iter().any(|n| n.what == "dist") {
            // Too close together: move the notes outwards, then name the
            // values once for all of them.
            let crowded = |notes: &[Note]| points.len() > CIRCLE_MAX || !clear(notes);
            if ring && crowded(&notes) {
                notes = write(name.as_deref(), true)
            }
            if let Some(name) = name.filter(|_| crowded(&notes)) {
                notes = write(None, ring);
                caption = Some(format!("by each node: {name}"));
            }
        }

        // Names over the first row may need more room than there is.
        let lift = -notes.iter().map(|n| n.at.top).fold(0., f32::min);
        if lift > 0. {
            size.y += lift;
            points.iter_mut().for_each(|p| p.1 += lift);
            let down = |r: &mut layout::Rect| {
                r.top += lift;
                r.bottom += lift;
            };
            nodes.iter_mut().for_each(down);
            notes.iter_mut().for_each(|n| down(&mut n.at));
        }
        let links: Vec<_> = ends
            .iter()
            .map(|&(_, from, to, e)| Link {
                from,
                to,
                directed: e.directed,
                bow: e.cycle_back || from != to && passes(from, to),
                label: edge_text(e).map(|t| (t.chars().count() as f32 * cw + 4., lh)),
            })
            .collect();
        let outline = if boxed {
            Outline::Box(half.0, half.1)
        } else {
            Outline::Circle(half.0)
        };
        let mut taken = nodes;
        taken.extend(notes.iter().map(|n| n.at));
        let routes = route(&points, outline, &links, &taken);
        let routes = ends.iter().map(|e| e.0).zip(routes).collect();
        Drawing {
            size,
            boxed,
            points,
            half,
            text,
            routes,
            notes,
            caption,
            cues,
            order,
            dist,
        }
    }

    /// What pointing at a node says.
    fn about(&self, g: &GraphScene, i: usize) -> String {
        let c = self.cues[i];
        let mut s = format!("node {}", g.nodes[i].label);
        for (on, text) in [
            (c.current, "current"),
            (c.flashed, "just changed"),
            (c.frontier, "waiting in the queue or stack"),
            (c.visited, "reached"),
            (c.detached, "no variable leads to it"),
            (g.nodes[i].terminal, "a word ends here"),
        ] {
            if on {
                s.push('\n');
                s.push_str(text)
            }
        }
        if let Some(n) = self.order[i] {
            s.push_str(&format!("\n#{n} in the order they were reached"))
        }
        if let Some(v) = &self.dist[i] {
            s.push_str(&format!(
                "\n{} {v}",
                g.dist_name.as_deref().unwrap_or("value")
            ))
        }
        s
    }
}

/// Nothing when the program has no such graph at the step.
type Shown = Option<(GraphScene, Drawing)>;

#[derive(Default)]
pub struct State {
    mode: usize,
    /// The step and mode shown, and what they draw.
    cache: Option<(usize, usize, Shown)>,
    pub selected: Option<String>,
}

/// A dash-`1 1` outline: dots around a circle, or a dotted box.
pub(super) fn dotted_shape(p: &Painter, r: Rect, circle: bool, width: f32, color: Color32) {
    if !circle {
        if width <= 1. {
            dotted_in(p, r, color)
        } else {
            p.rect_stroke(r, 0., Stroke::new(width, color), StrokeKind::Middle);
        }
        return;
    }
    let radius = r.width() / 2.;
    let n = ((std::f32::consts::TAU * radius) / (2. * width)).max(8.) as usize;
    for i in 0..n {
        let a0 = std::f32::consts::TAU * i as f32 / n as f32;
        let a1 = a0 + std::f32::consts::TAU / n as f32 / 2.;
        let pt = |a: f32| r.center() + vec2(a.cos(), a.sin()) * radius;
        p.line_segment([pt(a0), pt(a1)], Stroke::new(width, color));
    }
}

/// What is written by a node no variable leads to is as faint as the node.
fn faded(p: &Painter, c: NodeCues) -> Painter {
    let mut p = p.clone();
    if c.detached {
        p.multiply_opacity(0.4);
    }
    p
}

pub fn show(ui: &mut Ui, s: &Session, step: usize, state: &mut State, rec: &mut SceneRecorder) {
    let area = ui.max_rect();
    ui.painter().rect_filled(area, 0., T::panel());
    rec.node(|| "graph".into(), area, NodeStyle::new().fill(T::panel()));
    // The strip sits flush with the panel's edges (`margin: -8px -8px 8px`).
    let items: Vec<_> = MODES
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let id: &'static str = ["graph.view.auto", "graph.view.graph", "graph.view.grid"][i];
            (id, *m, i == state.mode, false, MODE_TIPS[i])
        })
        .collect();
    if let Some(i) = strip(ui, rec, "graph.view", area.min, area.width(), &items) {
        state.mode = i;
    }
    if !matches!(state.cache, Some((i, m, _)) if i == step && m == state.mode) {
        let scene = graph_as(s, step, MODES[state.mode]).map(|g| {
            // A graph too big to show is not laid out either.
            let drawing = if g.implicit_node_count.is_some() {
                Drawing::new(&GraphScene::empty(g.kind))
            } else {
                Drawing::new(&g)
            };
            (g, drawing)
        });
        state.cache = Some((step, state.mode, scene));
    }
    let content = Rect::from_min_max(
        pos2(area.left() + 8., area.top() + layout::panels::STRIP_H + 8.),
        area.max - vec2(8., 8.),
    );
    let ctx = ui.ctx().clone();
    let empty = |ui: &mut Ui, rec: &mut SceneRecorder, text: &str| {
        let font = FontSpec::mono(12.);
        let g = css_galley(&ctx, text, font, 0., 18., T::ink_soft(), None);
        ui.painter()
            .galley(content.center() - g.size() / 2., g, T::ink_soft());
        rec.node(
            || "graph.empty".into(),
            content,
            NodeStyle::new().text(text, font, T::ink_soft()),
        );
    };
    if let Some((_, _, None)) = &state.cache {
        empty(ui, rec, nothing(s, step, state.mode));
        return;
    }
    let Some((_, _, Some((g, d)))) = &state.cache else {
        return;
    };
    if let Some(count) = g.implicit_node_count {
        // Desktop-only: the site would hang drawing these.
        empty(
            ui,
            rec,
            &format!("Implied graph of {count} nodes exceeds the display limit."),
        );
        return;
    }
    // The detail line takes its height from the canvas.
    let detail_h = if state.selected.is_some() {
        15. * 1.5
    } else {
        0.
    };
    let canvas = Rect::from_min_max(
        content.min,
        pos2(content.right(), content.bottom() - detail_h),
    );
    // `width/height: 100%` capped at `--graph-max`; the viewBox meets the
    // box, centred.
    let svg = Rect::from_center_size(
        canvas.center(),
        canvas.size().min(d.size.max(Vec2::splat(W)) * (MAX / W)),
    );
    let k = (svg.width() / d.size.x).min(svg.height() / d.size.y);
    let view = Rect::from_center_size(svg.center(), d.size * k);
    rec.node(|| "graph.canvas".into(), svg, NodeStyle::new());
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    // viewBox → screen.
    let at = |(x, y): (f32, f32)| view.min + vec2(x, y) * k;
    let area_of =
        |r: &layout::Rect| Rect::from_min_max(at((r.left, r.top)), at((r.right, r.bottom)));
    let boxed = d.boxed;
    let font = FontSpec::mono(12.);
    let sfont = FontSpec::mono(12. * d.text * k);
    let text_h = layout::normal_line(sfont.size);
    // Text centred in its place, on white where lines may run under it.
    let label = |p: &Painter,
                 rec: &mut SceneRecorder,
                 id: &dyn Fn() -> String,
                 c: Pos2,
                 t: &str,
                 back: Option<Rect>,
                 ink: Color32| {
        if let Some(back) = back {
            p.rect_filled(back, 0., T::panel());
        }
        let w = t.chars().count() as f32 * 0.6 * sfont.size;
        let r = Rect::from_center_size(c, vec2(w, text_h));
        let g = css_galley(&ctx, t, sfont, 0., text_h, ink, None);
        p.galley(r.min + vec2(0., half_leading(&ctx, sfont, text_h)), g, ink);
        rec.node(id, r, NodeStyle::new().text(t, font, ink));
    };
    for (i, route) in &d.routes {
        let e = &g.edges[*i];
        let look = look_of(e);
        let mut line: Vec<Pos2> = match &route.path {
            Path::Line(a, b) => vec![at(*a), at(*b)],
            Path::Curve(points) => points.iter().map(|&q| at(q)).collect(),
            Path::Hidden => continue,
        };
        let bounds = Rect::from_points(&line);
        if e.directed && line.len() > 1 {
            let tip = line[line.len() - 1];
            let s = 7. * k * look.width * 0.6;
            // From where the arrow's back meets the line.
            let back = line.iter().rposition(|q| q.distance(tip) >= s).unwrap_or(0);
            let dir = (tip - line[back]).normalized();
            let n = vec2(-dir.y, dir.x);
            let base = tip - dir * s;
            p.add(Shape::convex_polygon(
                vec![tip, base + n * s * 0.5, base - n * s * 0.5],
                T::ink(),
                Stroke::NONE,
            ));
            line.truncate(back + 1);
            line.push(base);
        }
        let stroke = Stroke::new(look.width * k, look.color);
        if look.dashed {
            p.extend(Shape::dashed_line(&line, stroke, 4. * k, 3. * k));
        } else {
            p.add(Shape::line(line, stroke));
        }
        let style = if look.dashed {
            Line::dashed(look.width, look.color)
        } else {
            Line::solid(look.width, look.color)
        };
        // A zero-width (vertical or horizontal) line has no box to compare.
        if bounds.width() > 0.01 && bounds.height() > 0.01 {
            rec.node(
                || format!("graph.edge[{i}]"),
                bounds,
                NodeStyle::new().border(style),
            );
        }
    }
    // Over every line, so none runs through a weight.
    for (i, route) in &d.routes {
        let e = &g.edges[*i];
        if let Some((r, t)) = route.label.as_ref().zip(edge_text(e)) {
            let what = if e.weight.is_some() {
                "weight"
            } else {
                "label"
            };
            let r = area_of(r);
            let id = || format!("graph.edge[{i}].{what}");
            label(&p, rec, &id, r.center(), &t, Some(r), T::ink());
        }
    }
    let mut clicked = None;
    for (i, n) in g.nodes.iter().enumerate() {
        let c = at(d.points[i]);
        let r = Rect::from_center_size(c, vec2(d.half.0, d.half.1) * 2. * k);
        let look = node_look(NodeCues {
            selected: state.selected.as_ref() == Some(&n.id),
            ..d.cues[i]
        });
        // No line shows through a faint node.
        if boxed {
            p.rect_filled(r, 0., T::panel());
        } else {
            p.circle_filled(c, r.width() / 2., T::panel());
        }
        let mut np = p.clone();
        np.multiply_opacity(look.opacity);
        if boxed {
            np.rect_filled(r, 0., look.fill);
        } else {
            np.circle_filled(c, r.width() / 2., look.fill);
        }
        let ring = look.ring.unwrap_or(Stroke::new(1., T::ink()));
        dotted_shape(&np, r, !boxed, ring.width * k.min(1.5), ring.color);
        rec.node(
            || format!("graph.node[{i}]"),
            r,
            NodeStyle::new()
                .fill(look.fill)
                .border(Line {
                    style: layout::scene::BorderStyle::Dotted,
                    width: ring.width,
                    color: ring.color,
                })
                .opacity(look.opacity),
        );
        let ink = if look.fill == T::yellow() {
            on_yellow(T::ink())
        } else {
            T::ink()
        };
        if n.terminal {
            // `.graph-terminal-ring`: an inner ring, 4 units in.
            let tr = Rect::from_center_size(c, r.size() * (NODE_R - 4.) / NODE_R);
            np.circle_stroke(c, tr.width() / 2., Stroke::new(k, ink));
            rec.node(
                || format!("graph.node[{i}].ring"),
                tr,
                NodeStyle::new().border(Line::solid(1., ink)),
            );
        }
        let id = || format!("graph.node[{i}].label");
        label(&faded(&p, d.cues[i]), rec, &id, c, &n.label, None, ink);
        let response = ui
            .interact(r, Id::new(("graph-node", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_ui(|ui| {
                ui.label(d.about(g, i));
            });
        if response.clicked() {
            clicked = Some(n.id.clone())
        }
    }
    for n in &d.notes {
        let r = area_of(&n.at);
        let id = || format!("graph.node[{}].{}", n.node, n.what);
        let p = faded(&p, d.cues[n.node]);
        label(&p, rec, &id, r.center(), &n.text, Some(r), T::ink());
    }
    if let Some(t) = &d.caption {
        let w = t.chars().count() as f32 * 0.6 * sfont.size;
        let c = view.min + vec2(w / 2., text_h / 2.);
        let back = Rect::from_center_size(c, vec2(w, text_h));
        label(
            &p,
            rec,
            &|| "graph.caption".into(),
            c,
            t,
            Some(back),
            T::ink(),
        );
    }
    if let Some(id) = clicked {
        state.selected = Some(id)
    }
    if let Some(id) = state.selected.clone() {
        // `.graph-detail`: the root's 15px text on a 1.5 line, the × after it.
        let row = Rect::from_min_size(
            pos2(content.left(), content.bottom() - detail_h),
            vec2(content.width(), detail_h),
        );
        rec.node(|| "graph.detail".into(), row, NodeStyle::new());
        // An object is known by its address.
        let name = match id.strip_prefix("heap-heap-") {
            Some(address) => address.to_lowercase(),
            None => id,
        };
        let t = format!("node {name} — inspected at step {}", step_number(step));
        let f = FontSpec::mono(15.);
        let tr = Rect::from_min_size(
            row.min + vec2(0., 1.),
            vec2(t.chars().count() as f32 * 9., 20.),
        );
        let gl = css_galley(&ctx, &t, f, 0., 20., T::ink(), None);
        p.galley(tr.min + vec2(0., half_leading(&ctx, f, 20.)), gl, T::ink());
        rec.node(
            || "graph.detail.text".into(),
            tr,
            NodeStyle::new().text(&t, f, T::ink()),
        );
        let close =
            Rect::from_min_size(pos2(tr.right(), row.top() + 3.), super::node_detail::CLOSE);
        if close_button(ui, rec, "graph.detail.close".into(), close, 0) {
            state.selected = None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::analysis::graph::GraphNode;

    fn scene(kind: GraphKind, n: usize, edges: &[(usize, usize)]) -> GraphScene {
        let mut g = GraphScene::empty(kind);
        g.nodes = (0..n)
            .map(|i| GraphNode {
                id: i.to_string(),
                label: i.to_string(),
                row: None,
                col: None,
                terminal: false,
            })
            .collect();
        g.edges = edges
            .iter()
            .map(|(a, b)| GraphEdge {
                from: a.to_string(),
                to: b.to_string(),
                directed: true,
                dangling: None,
                weight: None,
                slot: None,
                on_path: false,
                cycle_back: false,
                label: None,
                role: Role::Next,
            })
            .collect();
        g
    }
    fn covers_no_node(d: &Drawing) {
        for n in &d.notes {
            for (i, c) in d.points.iter().enumerate() {
                let node = layout::Rect {
                    left: c.0 - d.half.0,
                    top: c.1 - d.half.1,
                    right: c.0 + d.half.0,
                    bottom: c.1 + d.half.1,
                };
                assert!(
                    !overlaps(&n.at, &node),
                    "{} of {} covers node {i}: {:?} {node:?}",
                    n.text,
                    n.node,
                    n.at
                );
            }
            assert!(
                n.at.top >= 0. && n.at.bottom <= d.size.y,
                "{} is cut",
                n.text
            );
        }
    }

    #[test]
    fn names_of_pointers_and_visits_leave_nodes_visible() {
        for kind in [GraphKind::Tree, GraphKind::List, GraphKind::Trie] {
            let mut g = scene(kind, 3, &[(0, 1), (1, 2)]);
            g.overlays.fingers = (0..3)
                .map(|i| (i.to_string(), vec!["root".into()]))
                .collect();
            g.overlays.order = (0..3).map(|i| (i.to_string(), i + 1)).collect();
            let d = Drawing::new(&g);
            assert_eq!(d.notes.len(), 6);
            covers_no_node(&d);
        }
    }

    /// A cell's number would lie on its neighbours: pointing at it says it.
    #[test]
    fn a_grid_has_no_numbers_between_its_cells() {
        let mut g = scene(GraphKind::Grid, 9, &[]);
        (g.rows, g.cols) = (Some(3), Some(3));
        g.overlays.order = (0..9).map(|i| (i.to_string(), i + 1)).collect();
        let d = Drawing::new(&g);
        assert!(d.notes.is_empty());
        assert!(d.about(&g, 4).contains("#5"));
    }

    #[test]
    fn names_of_neighbours_do_not_run_together() {
        for (kind, edges) in [
            (GraphKind::List, vec![]),
            (GraphKind::List, vec![(0, 1), (1, 2)]),
            (GraphKind::Tree, vec![(0, 1), (0, 2)]),
        ] {
            let mut g = scene(kind, 3, &edges);
            g.lines = vec![(0..3).map(|i| i.to_string()).collect()];
            if kind == GraphKind::Tree {
                g.lines.clear()
            }
            let names = |i: usize| vec!["mergedHead".into(), format!("list{i}")];
            g.overlays.fingers = (0..3).map(|i| (i.to_string(), names(i))).collect();
            let d = Drawing::new(&g);
            covers_no_node(&d);
            for (i, a) in d.notes.iter().enumerate() {
                assert!(!d.notes[..i].iter().any(|b| overlaps(&a.at, &b.at)));
            }
        }
    }

    #[test]
    fn values_without_room_for_their_name_are_named_once() {
        let mut g = scene(GraphKind::Matrix, 5, &[]);
        g.dist_name = Some("minimumEffort".into());
        g.dist = (0..5).map(|i| (i.to_string(), "∞".into())).collect();
        let d = Drawing::new(&g);
        assert_eq!(d.notes[0].text, "minimumEf… ∞");
        assert_eq!(d.caption, None);
        assert!(d.about(&g, 0).ends_with("minimumEffort ∞"));
        covers_no_node(&d);
        let mut g = scene(GraphKind::Matrix, 25, &[]);
        g.dist_name = Some("dist".into());
        g.dist = (0..25).map(|i| (i.to_string(), "7".into())).collect();
        let d = Drawing::new(&g);
        assert_eq!(d.notes[0].text, "7");
        assert_eq!(d.caption.as_deref(), Some("by each node: dist"));
        covers_no_node(&d);
    }

    /// Every edge of a crowded graph still has a line to see.
    #[test]
    fn crowded_nodes_make_room_for_the_lines_between_them() {
        for (kind, n) in [
            (GraphKind::Adjlist, 30),
            (GraphKind::Adjlist, 90),
            (GraphKind::List, 20),
        ] {
            let next: Vec<_> = (1..n).map(|i| (i - 1, i)).collect();
            let d = Drawing::new(&scene(kind, n, &next));
            assert_eq!(d.routes.len(), n - 1);
            assert!(d.routes.iter().all(|(_, r)| r.path != Path::Hidden));
        }
    }

    /// A tree of the size of an exercise keeps its nodes at full size, each
    /// clear of the others and of what is written by them.
    #[test]
    fn the_nodes_of_a_tree_keep_their_size() {
        // 50, 25, 75, 60, 90, 80, 95, 85, 78, 83, 87 put into a search tree.
        let edges = [
            (0, 1, 0),
            (0, 2, 1),
            (2, 3, 0),
            (2, 4, 1),
            (4, 5, 0),
            (4, 6, 1),
            (5, 7, 1),
            (5, 8, 0),
            (7, 9, 0),
            (7, 10, 1),
        ];
        let pairs: Vec<_> = edges.iter().map(|e| (e.0, e.1)).collect();
        let mut g = scene(GraphKind::Tree, 11, &pairs);
        for (e, slot) in g.edges.iter_mut().zip(edges) {
            e.slot = Some(slot.2)
        }
        g.overlays.order = (0..11).map(|i| (i.to_string(), i + 1)).collect();
        let d = Drawing::new(&g);
        assert_eq!(d.half, (NODE_R, NODE_R));
        covers_no_node(&d);
        for (a, b, slot) in edges {
            assert_eq!(d.points[b].0 < d.points[a].0, slot == 0, "{a} to {b}");
            assert!(d.points[b].1 > d.points[a].1);
        }
    }

    /// `next` and `prev` between the same nodes are a list, not a tree with
    /// no root.
    #[test]
    fn a_doubly_linked_list_is_a_row_of_boxes() {
        for n in [2, 5, 18] {
            let edges: Vec<_> = (1..n).flat_map(|i| [(i - 1, i), (i, i - 1)]).collect();
            let mut g = scene(GraphKind::Tree, n, &edges);
            for (k, e) in g.edges.iter_mut().enumerate() {
                e.slot = Some(k % 2)
            }
            let d = Drawing::new(&g);
            assert!(d.boxed);
            assert_eq!(d.half, (BOX.x / 2., BOX.y / 2.));
            for w in d.points.windows(2) {
                assert!(w[1].0 - w[0].0 > BOX.x + 10. && w[0].1 == w[1].1);
            }
            assert!(d.routes.iter().all(|(_, r)| r.path != Path::Hidden));
        }
    }

    /// A node that leads to itself shows it, whatever is written by it.
    #[test]
    fn a_loop_keeps_clear_of_what_is_written() {
        let mut g = scene(GraphKind::Matrix, 5, &[(0, 0), (0, 1)]);
        g.edges[0].weight = Some(7);
        g.dist_name = Some("dist".into());
        g.dist = (0..5).map(|i| (i.to_string(), "0".into())).collect();
        let d = Drawing::new(&g);
        let Path::Curve(points) = &d.routes[0].1.path else {
            panic!()
        };
        for n in &d.notes {
            let inside = |p: &(f32, f32)| {
                n.at.left < p.0 && p.0 < n.at.right && n.at.top < p.1 && p.1 < n.at.bottom
            };
            assert!(!points.iter().any(inside), "{} covers the loop", n.text);
        }
    }
}
