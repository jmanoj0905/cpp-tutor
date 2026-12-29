//! Pointer channels, exact arrow tips and scene geometry.
use crate::{
    scene::{Line, NodeStyle, SceneRecorder},
    theme::Theme,
};
use eframe::egui::{self, Pos2, Rect, Shape, Stroke};
use layout::{Edge, Point, CONNECTOR_W};

/// `.connector.inactive`.
pub const INACTIVE: f32 = 0.38;

fn p(q: Point) -> Pos2 {
    Pos2::new(q.x, q.y)
}

/// The stroke width and opacity an edge is drawn with.
pub fn look(edge: &Edge, k: f32, selected: bool) -> (f32, f32) {
    let w = if selected { 3. } else { CONNECTOR_W } * k;
    let o = if edge.resolved && !edge.changed && !selected {
        INACTIVE
    } else {
        1.
    };
    (w, o)
}

pub fn paint(painter: &egui::Painter, edges: &[Edge], k: f32, selected: &dyn Fn(&Edge) -> bool) {
    for edge in edges {
        let (w, o) = look(edge, k, selected(edge));
        let color = if edge.resolved {
            Theme::blue()
        } else {
            Theme::red()
        }
        .gamma_multiply(o);
        let stroke = Stroke::new(w, color);
        if edge.resolved {
            let pts = edge.points().map(p);
            let tip = pts[4];
            let d = (tip - pts[3]).normalized();
            let n = egui::vec2(-d.y, d.x);
            let base = tip - d * 7. * k;
            painter.add(Shape::line(pts.to_vec(), stroke));
            painter.add(Shape::convex_polygon(
                vec![tip, base + n * 4. * k, base - n * 4. * k],
                color,
                Stroke::NONE,
            ));
        } else {
            painter.extend(Shape::dashed_line(
                &[p(edge.from), p(edge.to)],
                stroke,
                4. * k,
                3. * k,
            ));
        }
    }
}

/// Records each arrow as `conn[<source id>]`: its rect is the path's
/// bounding box (`getBBox`, no marker), its text the target's id.
pub fn record(
    rec: &mut SceneRecorder,
    edges: &[Edge],
    k: f32,
    selected: &dyn Fn(&Edge) -> bool,
    path: impl Fn(u32) -> String,
) {
    for edge in edges {
        let (w, o) = look(edge, k, selected(edge));
        let b = edge.bounds();
        let source = path(edge.from_cell);
        let target = edge.to_cell.map(&path);
        let mut style = NodeStyle::new().border(if edge.resolved {
            Line::solid(w, Theme::blue())
        } else {
            Line::dashed(w, Theme::red())
        });
        style.text = target.as_deref();
        style.opacity = o;
        rec.node(
            || format!("conn[{source}]"),
            Rect::from_min_max(Pos2::new(b.left, b.top), Pos2::new(b.right, b.bottom)),
            style,
        );
    }
}
