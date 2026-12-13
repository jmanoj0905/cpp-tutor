use crate::theme::Theme;
use eframe::egui::{self, Color32, Pos2, Shape, Stroke, Vec2};
use engine::model::Link;
use layout::{edges, MemoryLayout, Point};

/// Paint links over the memory canvas. The same scroll offset used by the
/// memory viewport is applied to the pure layout endpoints.
pub fn paint(ui: &egui::Ui, layout: &MemoryLayout, links: &[Link], scroll: Point) {
    let p = ui.painter();
    for edge in edges(layout, links, scroll) {
        let color = if edge.resolved {
            Theme::BLUE
        } else {
            Theme::RED
        };
        let stroke = Stroke::new(1.25, color);
        let from = Pos2::new(edge.from.x, edge.from.y);
        let to = Pos2::new(edge.to.x, edge.to.y);
        p.circle_filled(from, 3., color);
        if edge.resolved {
            p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [
                    from,
                    Pos2::new(edge.ctrl[0].x, edge.ctrl[0].y),
                    Pos2::new(edge.ctrl[1].x, edge.ctrl[1].y),
                    to,
                ],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
            p.line_segment([to - Vec2::new(6.0, 3.0), to], stroke);
            p.line_segment([to - Vec2::new(6.0, -3.0), to], stroke);
        } else {
            p.extend(Shape::dashed_line(&[from, to], stroke, 4.0, 3.0));
        }
    }
}
