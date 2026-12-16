//! Pointer arrows over the memory canvas (`viz/Connectors.tsx`): a blue
//! 1.5 px Bézier from a reference's port to its target's left edge, with an
//! arrowhead; 3 px while selected, at .38 opacity from a suspended frame.
//! The desktop adds a short dashed red stub at an unresolved pointer's port.
use crate::{
    scene::{Line, NodeStyle, SceneRecorder},
    theme::Theme,
};
use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke};
use layout::{Edge, Point, CONNECTOR_W};

/// `.connector.inactive`.
pub const INACTIVE: f32 = 0.38;

fn p(q: Point) -> Pos2 {
    Pos2::new(q.x, q.y)
}

/// The stroke width and opacity an edge is drawn with.
pub fn look(edge: &Edge, k: f32, selected: bool) -> (f32, f32) {
    let w = if selected { 3. } else { CONNECTOR_W } * k;
    let o = if edge.inactive && !selected {
        INACTIVE
    } else {
        1.
    };
    (w, o)
}

/// The arrow marker (`<marker markerWidth=7 refX=9>` in stroke-width
/// units): a triangle 7 stroke widths long whose tip sits 0.7 past the end.
fn head(to: Pos2, w: f32) -> [Pos2; 3] {
    let s = 7. * w;
    [
        Pos2::new(to.x + 0.1 * s, to.y),
        Pos2::new(to.x - 0.9 * s, to.y - s / 2.),
        Pos2::new(to.x - 0.9 * s, to.y + s / 2.),
    ]
}

pub fn paint(painter: &egui::Painter, edges: &[Edge], k: f32, selected: &dyn Fn(&Edge) -> bool) {
    for edge in edges {
        let (w, o) = look(edge, k, selected(edge));
        let color = if edge.resolved {
            Theme::BLUE
        } else {
            Theme::RED
        }
        .gamma_multiply(o);
        let stroke = Stroke::new(w, color);
        if edge.resolved {
            let pts = edge.points().map(p);
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                pts,
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
            painter.add(Shape::convex_polygon(
                head(pts[3], w).to_vec(),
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
            Line::solid(w, Theme::BLUE)
        } else {
            Line::dashed(w, Theme::RED)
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
