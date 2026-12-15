use crate::theme::{dotted_in, Theme as T};
use eframe::egui::*;
use engine::{
    analysis::graph::{graph_as, GraphScene},
    Session,
};
use layout::graph::{label_point, positions, trim_endpoint};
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
/// How a node draws: its fill, the opacity of its box (fill and border),
/// an optional solid ring and its text colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeLook {
    pub fill: Color32,
    pub opacity: f32,
    pub ring: Option<Stroke>,
    pub text: Color32,
}
/// The site's `.graph-node` rules: boxes at 0.4 until visited, current or
/// frontier; current and flashed fill yellow; frontier a 2px blue ring,
/// selection a 2px deep-blue one; detached boxes 0.25, their text 0.4.
pub fn node_look(c: NodeCues) -> NodeLook {
    let opacity = if c.detached {
        0.25
    } else if c.visited || c.current || c.frontier {
        1.
    } else {
        0.4
    };
    let ring = if c.selected {
        Some(Stroke::new(2., T::BLUE_DEEP))
    } else if c.frontier {
        Some(Stroke::new(2., T::BLUE))
    } else {
        None
    };
    NodeLook {
        fill: if c.current || c.flashed {
            T::YELLOW
        } else {
            T::PANEL
        },
        opacity,
        ring,
        text: if c.detached {
            T::INK.gamma_multiply(0.4)
        } else {
            T::INK
        },
    }
}

#[derive(Default)]
pub struct State {
    mode: usize,
    cache: Option<(usize, usize, Option<GraphScene>)>,
    zoom: f32,
    pan: Vec2,
    pub selected: Option<String>,
}
pub fn show(ui: &mut Ui, s: &Session, step: usize, state: &mut State) {
    let modes = ["auto", "graph", "grid"];
    ui.horizontal(|ui| {
        for (i, name) in modes.iter().enumerate() {
            ui.selectable_value(&mut state.mode, i, *name);
        }
        if ui.button("Fit").clicked() {
            state.zoom = 1.;
            state.pan = Vec2::ZERO;
        }
        if state.selected.is_some() && ui.button("Close  Esc").clicked() {
            state.selected = None;
        }
    });
    if !matches!(state.cache,Some((i,m,_)) if i==step&&m==state.mode) {
        let scene = graph_as(s, step, modes[state.mode]);
        state.cache = Some((step, state.mode, scene));
    }
    let Some((_, _, Some(g))) = &state.cache else {
        ui.monospace("No graph at this step.");
        return;
    };
    if let Some(count) = g.implicit_node_count {
        ui.monospace(format!(
            "Implied graph of {count} nodes exceeds the display limit."
        ));
        return;
    }
    let o = &g.overlays;
    ui.monospace(format!(
        "{}   ·   {} nodes   ·   {} edges   ·   {} visited",
        g.kind.as_str(),
        g.nodes.len(),
        g.edges.len(),
        o.visited.len()
    ));
    if let Some(node) = g
        .nodes
        .iter()
        .find(|n| Some(&n.id) == state.selected.as_ref())
    {
        ui.monospace(format!(
            "{}   ·   {}   ·   {} outgoing   ·   {} incoming",
            node.id,
            node.label,
            g.edges.iter().filter(|e| e.from == node.id).count(),
            g.edges.iter().filter(|e| e.to == node.id).count()
        ));
    }
    let (canvas, response) = ui.allocate_exact_size(ui.available_size(), Sense::drag());
    let painter = ui.painter_at(canvas);
    if state.zoom == 0. {
        state.zoom = 1.;
    }
    state.pan += response.drag_delta();
    if response.hovered() {
        let factor = ui.input(|i| i.zoom_delta() * (i.smooth_scroll_delta.y * 0.005).exp());
        let zoom = (state.zoom * factor).clamp(0.2, 10.);
        let p = response.hover_pos().unwrap_or(canvas.center()) - canvas.center();
        state.pan = p - (p - state.pan) * (zoom / state.zoom);
        state.zoom = zoom;
    }
    let ids: HashMap<_, _> = g
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (&n.id, i))
        .collect();
    let edges: Vec<_> = g
        .edges
        .iter()
        .filter_map(|e| Some((*ids.get(&e.from)?, *ids.get(&e.to)?, e.slot)))
        .collect();
    let coords = positions(g.kind.as_str(), g.nodes.len(), &edges, g.rows.zip(g.cols));
    let size = canvas.size() - vec2(95., 95.);
    let points: Vec<_> = coords
        .iter()
        .map(|&(x, y)| {
            canvas.center() + state.pan + vec2((x - 0.5) * size.x, (y - 0.5) * size.y) * state.zoom
        })
        .collect();
    let unit = (size.x / g.cols.unwrap_or(1).max(1) as f32)
        .min(size.y / g.rows.unwrap_or(1).max(1) as f32);
    let r = (unit * 0.42).clamp(6., 17.) * state.zoom.sqrt();
    for e in &g.edges {
        let (Some(&i), Some(&j)) = (ids.get(&e.from), ids.get(&e.to)) else {
            continue;
        };
        let (a, b) = (points[i], points[j]);
        let stroke = Stroke::new(
            if e.on_path { 2.5 } else { 1. },
            if e.dangling == Some(true) {
                T::RED
            } else if e.on_path || e.cycle_back {
                T::BLUE
            } else {
                T::INK_SOFT
            },
        );
        if i == j {
            painter.circle_stroke(a - vec2(0., r), r, stroke);
            continue;
        }
        let (x, y) = trim_endpoint((a.x, a.y), (b.x, b.y), r + 3.);
        let end = pos2(x, y);
        painter.line_segment([a, end], stroke);
        if e.directed {
            let delta = (end - a).normalized() * 9.;
            painter.arrow(end - delta, delta, stroke);
        }
        if let Some(label) = e.label.clone().or_else(|| e.weight.map(|w| w.to_string())) {
            let (x, y) = label_point((a.x, a.y), (b.x, b.y), 10.);
            painter.text(
                pos2(x, y),
                Align2::CENTER_CENTER,
                label,
                FontId::monospace(11.),
                T::BLUE,
            );
        }
    }
    for (n, &p) in g.nodes.iter().zip(&points) {
        let rect = Rect::from_center_size(
            p,
            vec2(
                (n.label.chars().count() as f32 * 7. + 9.).max(2. * r),
                2. * r,
            ),
        );
        if !canvas.expand(24.).intersects(rect) {
            continue;
        }
        let look = node_look(NodeCues {
            current: o.current.contains(&n.id),
            visited: o.visited.contains(&n.id),
            frontier: o.frontier.contains(&n.id),
            flashed: o.flashed.contains(&n.id),
            detached: o.detached.contains(&n.id),
            selected: state.selected.as_ref() == Some(&n.id),
        });
        // The box's opacity, composited over the panel.
        painter.rect_filled(rect, 0., T::PANEL.lerp_to_gamma(look.fill, look.opacity));
        match look.ring {
            Some(ring) => {
                painter.rect_stroke(rect, 0., ring, StrokeKind::Inside);
            }
            None => dotted_in(&painter, rect, T::INK.gamma_multiply(look.opacity)),
        }
        if n.terminal {
            // `.graph-terminal-ring`: the accepting-state outer ring.
            painter.rect_stroke(
                rect.expand(3.),
                0.,
                Stroke::new(1., T::INK),
                StrokeKind::Outside,
            );
        }
        painter.text(
            p,
            Align2::CENTER_CENTER,
            &n.label,
            FontId::monospace(12.),
            look.text,
        );
        if let Some((_, v)) = g.dist.iter().find(|(i, _)| i == &n.id) {
            painter.text(
                rect.center_bottom(),
                Align2::CENTER_TOP,
                v,
                FontId::monospace(11.),
                T::BLUE,
            );
        }
        if let Some((_, names)) = o.fingers.iter().find(|(id, _)| id == &n.id) {
            painter.text(
                rect.center_top(),
                Align2::CENTER_BOTTOM,
                names.join(" "),
                FontId::monospace(11.),
                T::BLUE,
            );
        }
        let res = ui
            .interact(rect, ui.id().with(&n.id), Sense::click())
            .on_hover_text(&n.id);
        if res.clicked() {
            state.selected = Some(n.id.clone());
        }
    }
}
