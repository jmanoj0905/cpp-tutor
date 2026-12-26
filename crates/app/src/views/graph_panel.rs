//! The site's `GraphPanel`: an auto / graph / grid strip, then the scene
//! drawn in a 320-unit square viewBox scaled to fit (at most `--graph-max`,
//! 560) and centred; clicking a node shows "node N — inspected at step S"
//! with a ×.
use super::{node_detail::close_button, panels::strip};
use crate::{
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    theme::{css_galley, dotted_in, half_leading, Theme as T},
};
use eframe::egui::*;
use engine::{
    analysis::graph::{graph_as, GraphKind, GraphScene},
    Session,
};
use layout::{
    graph::{label_point, positions, trim_endpoint},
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

const MODES: [&str; 3] = ["auto", "graph", "grid"];
/// The viewBox and its padding; circle radius; list box.
const W: f32 = 320.;
const PAD: f32 = 24.;
const NODE_R: f32 = 14.;
const BOX: Vec2 = vec2(34., 22.);
const ARC_BOW: f32 = 34.;
/// `--graph-max`.
const MAX: f32 = 560.;

#[derive(Default)]
pub struct State {
    mode: usize,
    cache: Option<(usize, usize, Option<GraphScene>)>,
    pub selected: Option<String>,
}

/// A dash-`1 1` outline: dots around a circle, or a dotted box.
fn dotted_shape(p: &Painter, r: Rect, circle: bool, width: f32, color: Color32) {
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

pub fn show(ui: &mut Ui, s: &Session, step: usize, state: &mut State, rec: &mut SceneRecorder) {
    let area = ui.max_rect();
    ui.painter().rect_filled(area, 0., T::PANEL);
    rec.node(|| "graph".into(), area, NodeStyle::new().fill(T::PANEL));
    // The strip sits flush with the panel's edges (`margin: -8px -8px 8px`).
    let items: Vec<_> = MODES
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let id: &'static str = ["graph.view.auto", "graph.view.graph", "graph.view.grid"][i];
            (id, *m, i == state.mode, false)
        })
        .collect();
    if let Some(i) = strip(ui, rec, "graph.view", area.min, area.width(), &items) {
        state.mode = i;
    }
    if !matches!(state.cache, Some((i, m, _)) if i == step && m == state.mode) {
        let scene = graph_as(s, step, MODES[state.mode]);
        state.cache = Some((step, state.mode, scene));
    }
    let content = Rect::from_min_max(
        pos2(area.left() + 8., area.top() + layout::panels::STRIP_H + 8.),
        area.max - vec2(8., 8.),
    );
    let ctx = ui.ctx().clone();
    let empty = |ui: &mut Ui, rec: &mut SceneRecorder, text: &str| {
        let font = FontSpec::mono(12.);
        let g = css_galley(&ctx, text, font, 0., 18., T::INK_SOFT, None);
        ui.painter()
            .galley(content.center() - g.size() / 2., g, T::INK_SOFT);
        rec.node(
            || "graph.empty".into(),
            content,
            NodeStyle::new().text(text, font, T::INK_SOFT),
        );
    };
    let Some((_, _, Some(g))) = &state.cache else {
        empty(ui, rec, "nothing to show for this view");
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
        vec2(canvas.width().min(MAX), canvas.height().min(MAX)),
    );
    let k = svg.width().min(svg.height()) / W;
    let view = Rect::from_center_size(svg.center(), vec2(W, W) * k);
    rec.node(|| "graph.canvas".into(), svg, NodeStyle::new());
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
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
    // viewBox → screen.
    let at = |(x, y): (f32, f32)| {
        view.min + vec2(PAD + x * (W - 2. * PAD), PAD + y * (W - 2. * PAD)) * k
    };
    let points: Vec<Pos2> = coords.iter().map(|&c| at(c)).collect();
    let list = g.kind == GraphKind::List;
    let boxed = matches!(g.kind, GraphKind::Grid | GraphKind::List);
    let rim = (if list { BOX.x / 2. } else { NODE_R } + 2.) * k;
    let font = FontSpec::mono(12.);
    let sfont = FontSpec::mono(12. * k);
    // SVG text: centred on (x, y) (`dominant-baseline: central`), or on its
    // alphabetic baseline; its box is the font's 1.3 em at the scale.
    let ascent = (1.02 * 12. * k).round();
    let text_h = layout::normal_line(12. * k);
    let label = |p: &Painter,
                 rec: &mut SceneRecorder,
                 id: String,
                 c: Pos2,
                 t: &str,
                 baseline: bool,
                 left: bool,
                 color: Color32| {
        let w = t.chars().count() as f32 * 0.6 * 12. * k;
        let x = if left { c.x } else { c.x - w / 2. };
        let y = if baseline {
            c.y - ascent
        } else {
            c.y - text_h / 2.
        };
        let r = Rect::from_min_size(pos2(x, y), vec2(w, text_h));
        let g = css_galley(&ctx, t, sfont, 0., text_h, color, None);
        p.galley(
            r.min + vec2(0., half_leading(&ctx, sfont, text_h)),
            g,
            color,
        );
        rec.node(|| id, r, NodeStyle::new().text(t, font, color));
    };
    for (i, e) in g.edges.iter().enumerate() {
        let (Some(&a), Some(&b)) = (ids.get(&e.from), ids.get(&e.to)) else {
            continue;
        };
        let (a, b) = (points[a], points[b]);
        let off = if e.directed {
            if e.from < e.to {
                8.
            } else {
                -8.
            }
        } else {
            0.
        } * k;
        let end = if e.directed {
            let (x, y) = trim_endpoint((a.x, a.y), (b.x, b.y), rim);
            pos2(x, y)
        } else {
            b
        };
        let (w, color) = if e.dangling == Some(true) {
            (1., T::RED)
        } else if e.on_path {
            (2.5, T::BLUE)
        } else {
            (1., T::BLUE)
        };
        let stroke = Stroke::new(w * k, color);
        let bounds = if e.cycle_back {
            let (bx, by) = label_point((a.x, a.y), (b.x, b.y), ARC_BOW * k);
            let bow = pos2(bx, by);
            p.add(epaint::QuadraticBezierShape::from_points_stroke(
                [a, bow, end],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
            Rect::from_points(&[a, bow, end])
        } else {
            p.line_segment([a, end], stroke);
            Rect::from_two_pos(a, end)
        };
        if e.directed {
            let d = (end - a).normalized();
            let n = vec2(-d.y, d.x);
            let s = 7. * k * w.max(1.) * 0.6;
            p.add(Shape::convex_polygon(
                vec![end, end - d * s + n * s * 0.5, end - d * s - n * s * 0.5],
                T::INK,
                Stroke::NONE,
            ));
        }
        let style = if e.dangling == Some(true) {
            Line::dashed(w, color)
        } else {
            Line::solid(w, color)
        };
        // A zero-width (vertical or horizontal) line has no box to compare.
        if bounds.width() > 0.01 && bounds.height() > 0.01 {
            rec.node(
                || format!("graph.edge[{i}]"),
                bounds,
                NodeStyle::new().border(style),
            );
        }
        let (lx, ly) = label_point((a.x, a.y), (b.x, b.y), off);
        if let Some(wt) = e.weight {
            label(
                &p,
                rec,
                format!("graph.edge[{i}].weight"),
                pos2(lx, ly),
                &wt.to_string(),
                false,
                false,
                T::INK,
            );
        }
        if let Some(l) = &e.label {
            label(
                &p,
                rec,
                format!("graph.edge[{i}].label"),
                pos2(lx, ly),
                l,
                false,
                false,
                T::INK,
            );
        }
    }
    let o = &g.overlays;
    let order: HashMap<_, _> = o.order.iter().map(|(id, n)| (id, *n)).collect();
    let mut clicked = None;
    for (i, (n, &c)) in g.nodes.iter().zip(&points).enumerate() {
        let size = if list {
            BOX
        } else {
            vec2(2. * NODE_R, 2. * NODE_R)
        } * k;
        let r = Rect::from_center_size(c, size);
        let look = node_look(NodeCues {
            current: o.current.contains(&n.id),
            visited: o.visited.contains(&n.id),
            frontier: o.frontier.contains(&n.id),
            flashed: o.flashed.contains(&n.id) && boxed,
            detached: o.detached.contains(&n.id),
            selected: state.selected.as_ref() == Some(&n.id),
        });
        let mut np = p.clone();
        np.multiply_opacity(look.opacity);
        if boxed {
            np.rect_filled(r, 0., look.fill);
        } else {
            np.circle_filled(c, size.x / 2., look.fill);
        }
        let ring = look.ring.unwrap_or(Stroke::new(1., T::INK));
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
        if n.terminal {
            // `.graph-terminal-ring`: an inner ring, 4 units in.
            let tr = Rect::from_center_size(c, vec2(2. * (NODE_R - 4.), 2. * (NODE_R - 4.)) * k);
            np.circle_stroke(c, tr.width() / 2., Stroke::new(k, T::INK));
            rec.node(
                || format!("graph.node[{i}].ring"),
                tr,
                NodeStyle::new().border(Line::solid(1., T::INK)),
            );
        }
        let tp = if o.detached.contains(&n.id) {
            let mut q = p.clone();
            q.multiply_opacity(0.4);
            q
        } else {
            p.clone()
        };
        label(
            &tp,
            rec,
            format!("graph.node[{i}].label"),
            c,
            &n.label,
            false,
            false,
            T::INK,
        );
        let half = size.y / 2.;
        if let Some((_, names)) = o.fingers.iter().find(|(id, _)| id == &n.id) {
            if !names.is_empty() {
                let y = (c.y - half - 5. * k).max(view.top() + 9. * k);
                label(
                    &tp,
                    rec,
                    format!("graph.node[{i}].finger"),
                    pos2(c.x, y),
                    &names.join(" "),
                    true,
                    false,
                    T::INK,
                );
            }
        }
        if let Some(ord) = order.get(&n.id) {
            let t = ord.to_string();
            if list {
                label(
                    &tp,
                    rec,
                    format!("graph.node[{i}].order"),
                    pos2(c.x, c.y + half + 9. * k),
                    &t,
                    true,
                    false,
                    T::INK,
                );
            } else {
                label(
                    &tp,
                    rec,
                    format!("graph.node[{i}].order"),
                    pos2(c.x + NODE_R * k, c.y - NODE_R * k),
                    &t,
                    true,
                    true,
                    T::INK,
                );
            }
        }
        if g.kind != GraphKind::Grid {
            if let Some((_, v)) = g.dist.iter().find(|(id, _)| id == &n.id) {
                label(
                    &tp,
                    rec,
                    format!("graph.node[{i}].dist"),
                    pos2(c.x, c.y + (NODE_R + 9.) * k),
                    v,
                    true,
                    false,
                    T::INK,
                );
            }
        }
        if ui
            .interact(r, Id::new(("graph-node", i)), Sense::click())
            .clicked()
        {
            clicked = Some(n.id.clone())
        }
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
        let t = format!("node {id} — inspected at step {}", step_number(step));
        let f = FontSpec::mono(15.);
        let tr = Rect::from_min_size(
            row.min + vec2(0., 1.),
            vec2(t.chars().count() as f32 * 9., 20.),
        );
        let gl = css_galley(&ctx, &t, f, 0., 20., T::INK, None);
        p.galley(tr.min + vec2(0., half_leading(&ctx, f, 20.)), gl, T::INK);
        rec.node(
            || "graph.detail.text".into(),
            tr,
            NodeStyle::new().text(&t, f, T::INK),
        );
        let close =
            Rect::from_min_size(pos2(tr.right(), row.top() + 3.), super::node_detail::CLOSE);
        if close_button(ui, rec, "graph.detail.close".into(), close, 0) {
            state.selected = None
        }
    }
}
