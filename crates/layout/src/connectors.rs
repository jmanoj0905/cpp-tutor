use crate::memory::MemoryLayout;
use engine::model::Link;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}
impl Rect {
    pub fn width(self) -> f32 {
        self.right - self.left
    }
    pub fn height(self) -> f32 {
        self.bottom - self.top
    }
    pub fn translated(self, p: Point) -> Self {
        Self {
            left: self.left + p.x,
            right: self.right + p.x,
            top: self.top + p.y,
            bottom: self.bottom + p.y,
        }
    }
}
pub fn source_point(r: Rect) -> Point {
    Point {
        x: r.right,
        y: (r.top + r.bottom) / 2.0,
    }
}
pub fn target_point(r: Rect) -> Point {
    Point {
        x: r.left,
        y: (r.top + r.bottom) / 2.0,
    }
}
pub fn bezier(from: Point, to: Point) -> [Point; 4] {
    let dx = 40.0_f32.max((to.x - from.x).abs() / 2.0);
    [
        from,
        Point {
            x: from.x + dx,
            y: from.y,
        },
        Point {
            x: to.x - dx,
            y: to.y,
        },
        to,
    ]
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    pub from: Point,
    pub to: Point,
    pub ctrl: [Point; 2],
    pub resolved: bool,
}

pub fn edges(layout: &MemoryLayout, links: &[Link], scroll: Point) -> Vec<Edge> {
    let mut out: Vec<_> = links
        .iter()
        .filter_map(|link| {
            let from = layout
                .id_to_cell
                .get(&link.from_id)
                .and_then(|id| layout.ports.get(id))
                .copied();
            let to = layout
                .id_to_cell
                .get(&link.to_id)
                .and_then(|id| layout.targets.get(id))
                .copied();
            let (from, to) = match (from, to) {
                (Some(a), Some(b)) => (a, b),
                _ => return None,
            };
            let a = source_point(from.translated(Point {
                x: -scroll.x,
                y: -scroll.y,
            }));
            let b = target_point(to.translated(Point {
                x: -scroll.x,
                y: -scroll.y,
            }));
            let curve = bezier(a, b);
            Some(Edge {
                from: a,
                to: b,
                ctrl: [curve[1], curve[2]],
                resolved: true,
            })
        })
        .collect();
    out.extend(layout.unresolved.iter().map(|r| {
        let a = source_point(r.translated(Point {
            x: -scroll.x,
            y: -scroll.y,
        }));
        let b = Point {
            x: a.x + 35.0,
            y: a.y,
        };
        Edge {
            from: a,
            to: b,
            ctrl: [a, b],
            resolved: false,
        }
    }));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn points_use_midlines() {
        let r = Rect {
            left: 1.0,
            top: 2.0,
            right: 9.0,
            bottom: 8.0,
        };
        assert_eq!(source_point(r), Point { x: 9.0, y: 5.0 });
        assert_eq!(target_point(r), Point { x: 1.0, y: 5.0 });
    }
    #[test]
    fn bezier_uses_minimum_handle() {
        let c = bezier(Point { x: 0., y: 1. }, Point { x: 20., y: 3. });
        assert_eq!(c[1].x, 40.);
        assert_eq!(c[2].x, -20.);
    }
}
