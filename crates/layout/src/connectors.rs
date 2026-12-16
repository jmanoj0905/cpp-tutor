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

/// The tight bounding box of a cubic Bézier (`SVGGraphicsElement.getBBox`
/// of the drawn path): its end points plus the extremes where the curve's
/// derivative is zero.
pub fn bezier_bounds(c: [Point; 4]) -> Rect {
    let mut xs = vec![c[0].x, c[3].x];
    let mut ys = vec![c[0].y, c[3].y];
    let at = |t: f32, a: f32, b: f32, cc: f32, d: f32| {
        let u = 1. - t;
        u * u * u * a + 3. * u * u * t * b + 3. * u * t * t * cc + t * t * t * d
    };
    for (vals, out) in [
        ([c[0].x, c[1].x, c[2].x, c[3].x], &mut xs),
        ([c[0].y, c[1].y, c[2].y, c[3].y], &mut ys),
    ] {
        let [p0, p1, p2, p3] = vals;
        // B'(t)/3 = a t^2 + b t + c
        let a = -p0 + 3. * p1 - 3. * p2 + p3;
        let b = 2. * (p0 - 2. * p1 + p2);
        let cc = p1 - p0;
        let mut roots = Vec::new();
        if a.abs() < 1e-6 {
            if b.abs() > 1e-6 {
                roots.push(-cc / b);
            }
        } else {
            let disc = b * b - 4. * a * cc;
            if disc >= 0. {
                let r = disc.sqrt();
                roots.push((-b + r) / (2. * a));
                roots.push((-b - r) / (2. * a));
            }
        }
        for t in roots.into_iter().filter(|t| *t > 0. && *t < 1.) {
            out.push(at(t, p0, p1, p2, p3));
        }
    }
    let min = |v: &[f32]| v.iter().copied().fold(f32::INFINITY, f32::min);
    let max = |v: &[f32]| v.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    Rect {
        left: min(&xs),
        top: min(&ys),
        right: max(&xs),
        bottom: max(&ys),
    }
}

/// The unresolved stub's length: the desktop draws a short dashed red tail
/// from an unresolved pointer's port (the site draws none).
pub const UNRESOLVED_STUB: f32 = 35.;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    pub from: Point,
    pub to: Point,
    pub ctrl: [Point; 2],
    pub resolved: bool,
    /// The source cell and, when resolved, the target cell.
    pub from_cell: u32,
    pub to_cell: Option<u32>,
    /// `.connector.inactive`: the source sits in a suspended frame.
    pub inactive: bool,
}
impl Edge {
    pub fn points(&self) -> [Point; 4] {
        [self.from, self.ctrl[0], self.ctrl[1], self.to]
    }
    pub fn bounds(&self) -> Rect {
        bezier_bounds(self.points())
    }
}

/// One edge per link whose port and target are both drawn (`Connectors`
/// skips the rest), then a stub per unresolved pointer.
pub fn edges(layout: &MemoryLayout, links: &[Link], scroll: Point) -> Vec<Edge> {
    let back = Point {
        x: -scroll.x,
        y: -scroll.y,
    };
    let unresolved: std::collections::HashSet<u32> =
        layout.unresolved.iter().map(|(c, _)| *c).collect();
    let mut out: Vec<_> = links
        .iter()
        .filter_map(|link| {
            let from_cell = *layout.id_to_cell.get(&link.from_id)?;
            let to_cell = *layout.id_to_cell.get(&link.to_id)?;
            let from = *layout.ports.get(&from_cell)?;
            let to = *layout.targets.get(&to_cell)?;
            if unresolved.contains(&from_cell) {
                return None;
            }
            let a = source_point(from.translated(back));
            let b = target_point(to.translated(back));
            let curve = bezier(a, b);
            Some(Edge {
                from: a,
                to: b,
                ctrl: [curve[1], curve[2]],
                resolved: true,
                from_cell,
                to_cell: Some(to_cell),
                inactive: layout.dimmed(from_cell),
            })
        })
        .collect();
    out.extend(layout.unresolved.iter().map(|(cell, r)| {
        let a = source_point(r.translated(back));
        let b = Point {
            x: a.x + UNRESOLVED_STUB * layout.k.max(0.1),
            y: a.y,
        };
        Edge {
            from: a,
            to: b,
            ctrl: [a, b],
            resolved: false,
            from_cell: *cell,
            to_cell: None,
            inactive: layout.dimmed(*cell),
        }
    }));
    out
}

/// Distance from `p` to the drawn curve (sampled), for hit-testing a click
/// on an arrow (`.connector-hit` is 14 px wide).
pub fn distance_to(edge: &Edge, p: Point) -> f32 {
    let c = edge.points();
    let at = |t: f32| {
        let u = 1. - t;
        let f = |a: f32, b: f32, cc: f32, d: f32| {
            u * u * u * a + 3. * u * u * t * b + 3. * u * t * t * cc + t * t * t * d
        };
        Point {
            x: f(c[0].x, c[1].x, c[2].x, c[3].x),
            y: f(c[0].y, c[1].y, c[2].y, c[3].y),
        }
    };
    let mut best = f32::INFINITY;
    let mut prev = at(0.);
    for i in 1..=48 {
        let q = at(i as f32 / 48.);
        let (dx, dy) = (q.x - prev.x, q.y - prev.y);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 0. {
            (((p.x - prev.x) * dx + (p.y - prev.y) * dy) / len2).clamp(0., 1.)
        } else {
            0.
        };
        let (ex, ey) = (prev.x + t * dx - p.x, prev.y + t * dy - p.y);
        best = best.min((ex * ex + ey * ey).sqrt());
        prev = q;
    }
    best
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
    fn bounds_match_the_sites_bbox() {
        // stl-iterator `conn[frame[0:main]/p]`: port right-mid to v/[1].
        let c = bezier(
            Point {
                x: 1054.,
                y: 426.29,
            },
            Point {
                x: 852.02,
                y: 280.59,
            },
        );
        let r = bezier_bounds(c);
        assert!((r.left - 835.67).abs() < 0.5, "{r:?}");
        assert!((r.right - 1070.35).abs() < 0.5, "{r:?}");
        assert!((r.top - 280.59).abs() < 0.01 && (r.bottom - 426.29).abs() < 0.01);
    }
    #[test]
    fn bezier_uses_minimum_handle() {
        let c = bezier(Point { x: 0., y: 1. }, Point { x: 20., y: 3. });
        assert_eq!(c[1].x, 40.);
        assert_eq!(c[2].x, -20.);
    }
}
