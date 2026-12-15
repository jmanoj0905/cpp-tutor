use crate::theme::{dotted, Theme as T};
use eframe::egui::*;
use engine::{
    analysis::graph::{graph_as, GraphScene},
    Session,
};
use layout::graph::{label_point, positions, trim_endpoint};
use std::collections::HashMap;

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
        let active = o.current.contains(&n.id);
        let fill = if active {
            T::YELLOW
        } else if o.flashed.contains(&n.id) || o.frontier.contains(&n.id) {
            T::BLUE_PALE
        } else {
            T::PANEL
        };
        painter.rect_filled(rect, 0., fill);
        dotted(&painter, rect);
        if state.selected.as_ref() == Some(&n.id) || n.terminal {
            painter.rect_stroke(
                rect.expand(2.),
                0.,
                Stroke::new(1.5, T::BLUE),
                StrokeKind::Outside,
            );
        }
        painter.text(
            p,
            Align2::CENTER_CENTER,
            &n.label,
            FontId::monospace(12.),
            // `.graph-node.is-detached text { opacity: 0.4 }`
            if o.detached.contains(&n.id) {
                T::INK.gamma_multiply(0.4)
            } else {
                T::INK
            },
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
