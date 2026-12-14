use crate::{
    scene::{Line, NodeStyle, SceneRecorder},
    theme::Theme,
};
use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, Vec2};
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

/// Records what [`paint`] draws: per arrow a `conn[<source id>]` node whose
/// rect bounds the drawn path (sampled curve and arrow head) and whose text
/// is the target's id, plus the source dot as `<source id>/port`.
pub fn record(
    rec: &mut SceneRecorder,
    mem: &engine::model::VisualMemory,
    layout: &MemoryLayout,
    scroll: Point,
    path: impl Fn(u32) -> String,
) {
    let shift = |r: layout::Rect| {
        r.translated(Point {
            x: -scroll.x,
            y: -scroll.y,
        })
    };
    let mut add = |from: u32, a: Point, points: &[Pos2], to: Option<u32>, resolved: bool| {
        let color = if resolved { Theme::BLUE } else { Theme::RED };
        let source = path(from);
        let dot = Rect::from_center_size(Pos2::new(a.x, a.y), Vec2::splat(6.));
        rec.node(
            || format!("{source}/port"),
            dot,
            NodeStyle::new().fill(color),
        );
        let target = to.map(&path);
        let mut style = NodeStyle::new().border(if resolved {
            Line::solid(1.25, color)
        } else {
            Line::dashed(1.25, color)
        });
        style.text = target.as_deref();
        rec.node(
            || format!("conn[{source}]"),
            Rect::from_points(points),
            style,
        );
    };
    for link in &mem.links {
        let from = layout.id_to_cell.get(&link.from_id).copied();
        let to = layout.id_to_cell.get(&link.to_id).copied();
        let (Some(from), Some(to)) = (from, to) else {
            continue;
        };
        let (Some(fr), Some(tr)) = (layout.ports.get(&from), layout.targets.get(&to)) else {
            continue;
        };
        let a = layout::source_point(shift(*fr));
        let b = layout::target_point(shift(*tr));
        let c = layout::bezier(a, b);
        let p = |p: Point| Pos2::new(p.x, p.y);
        let curve = egui::epaint::CubicBezierShape::from_points_stroke(
            [p(c[0]), p(c[1]), p(c[2]), p(c[3])],
            false,
            Color32::TRANSPARENT,
            Stroke::NONE,
        );
        let mut points: Vec<Pos2> = (0..=32).map(|i| curve.sample(i as f32 / 32.)).collect();
        points.extend([p(b) - Vec2::new(6.0, 3.0), p(b) - Vec2::new(6.0, -3.0)]);
        add(from, a, &points, Some(to), true);
    }
    for b in &layout.boxes {
        if mem.cells.cell(b.cell).unresolved == Some(true) {
            let r = b.rect;
            let edge = layout::Rect {
                left: r.right,
                right: r.right,
                ..r
            };
            let a = layout::source_point(shift(edge));
            let end = Pos2::new(a.x + 35.0, a.y);
            add(b.cell, a, &[Pos2::new(a.x, a.y), end], None, false);
        }
    }
}
