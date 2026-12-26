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

/// The last segment terminates on the actual border. Indexed tiles are
/// approached vertically through the clear strip below their row.
pub const UNRESOLVED_STUB: f32 = 16.;
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    pub from: Point,
    pub to: Point,
    pub ctrl: [Point; 3],
    pub resolved: bool,
    pub from_cell: u32,
    pub to_cell: Option<u32>,
    pub inactive: bool,
    pub changed: bool,
}
impl Edge {
    pub fn points(&self) -> [Point; 5] {
        [self.from, self.ctrl[0], self.ctrl[1], self.ctrl[2], self.to]
    }
    pub fn bounds(&self) -> Rect {
        let mut b = Rect {
            left: self.from.x,
            right: self.from.x,
            top: self.from.y,
            bottom: self.from.y,
        };
        for p in self.points() {
            b.left = b.left.min(p.x);
            b.right = b.right.max(p.x);
            b.top = b.top.min(p.y);
            b.bottom = b.bottom.max(p.y);
        }
        b
    }
    pub fn shape_offset(&mut self, dx: f32, dy: f32) {
        self.to.x -= dx;
        self.to.y -= dy;
        self.ctrl[1].y -= dy;
        self.ctrl[2].y -= dy;
        self.ctrl[2].x -= dx;
    }
}
/// Reserve a track per arrow until eight fit. Denser rows subdivide the
/// same band instead of reusing a track or displacing the values.
pub(crate) fn band(n: usize, k: f32) -> f32 {
    (12. + 6. * n.saturating_sub(1).min(7) as f32) * k
}
fn spread(index: usize, count: usize, available: f32, spacing: f32) -> f32 {
    let last = count.saturating_sub(1) as f32;
    (index as f32 - last / 2.) * spacing.min(available / last.max(1.))
}

fn route(l: &MemoryLayout, edges: &mut [Edge]) {
    let k = l.k;
    let mut order: Vec<_> = (0..edges.len()).collect();
    // A channel is shared in space only by routes on opposite sides
    // of the divider. Within a side each vertical segment owns its x.
    order.sort_unstable_by(|&a, &b| edges[a].from.y.total_cmp(&edges[b].from.y).then(a.cmp(&b)));
    let mut occupied = engine::fxhash::FxHashSet::default();
    let n = edges.len();
    for (rank, &i) in order.iter().enumerate() {
        let e = &mut edges[i];
        let side = if e.from.x >= l.heap.rect.left {
            1.
        } else {
            -1.
        };
        let x = l.stack.rect.right
            + side
                * (5. * k
                    + rank as f32 * (6. * k).min(28. * k / n.saturating_sub(1).max(1) as f32));
        e.ctrl[0] = Point { x, y: e.from.y };
        occupied.insert(e.from.y.to_bits());
    }
    // Approach the nearest tile first, then pass below its tip to
    // reach the next tile. Group by geometry, since several logical
    // targets may have the same folded disclosure or shape node.
    let vertical = |e: &Edge| l.vertical.contains(&e.to_cell.unwrap());
    let distance = |e: &Edge| (e.to.x - l.stack.rect.right).abs();
    order.sort_unstable_by(|&i, &j| {
        let (a, b) = (&edges[i], &edges[j]);
        vertical(a)
            .cmp(&vertical(b))
            .then(a.to.y.total_cmp(&b.to.y))
            .then(distance(a).total_cmp(&distance(b)))
            .then(a.to.x.total_cmp(&b.to.x))
            .then(i.cmp(&j))
    });
    let mut row_start = 0;
    while row_start < order.len() {
        let first = &edges[order[row_start]];
        let mut next = row_start + 1;
        while next < order.len() {
            let e = &edges[order[next]];
            if vertical(first) != vertical(e) || first.to.y != e.to.y {
                break;
            }
            next += 1;
        }
        let row = &order[row_start..next];
        row_start = next;
        let mut start = 0;
        while start < row.len() {
            let tip = edges[row[start]].to;
            let mut end = start + 1;
            while end < row.len() && edges[row[end]].to == tip {
                end += 1;
            }
            for rank in start..end {
                let e = &mut edges[row[rank]];
                let r = l.targets[&e.to_cell.unwrap()];
                let lane = e.ctrl[0].x;
                let tile = vertical(e);
                let mut y = if tile {
                    e.to.x += spread(rank - start, end - start, r.width() * 0.78, 9. * k);
                    tip.y
                        + 9. * k
                        + rank as f32
                            * (6. * k).min(42. * k / row.len().saturating_sub(1).max(1) as f32)
                } else {
                    tip.y + spread(rank, row.len(), r.height() * 0.75, 8. * k)
                };
                // A source port on the opposite pane can have this exact
                // ordinate. Keep both horizontal segments distinct.
                while !occupied.insert(y.to_bits()) {
                    y = (y + 2. * k).max(y.next_up());
                }
                e.ctrl[1] = Point { x: lane, y };
                if tile {
                    e.ctrl[2] = Point { x: e.to.x, y };
                } else {
                    e.to.y = y;
                    e.ctrl[2] = Point {
                        x: e.to.x + (lane - e.to.x).clamp(-7. * k, 7. * k),
                        y,
                    };
                }
            }
            start = end;
        }
    }
}
pub fn edges(l: &MemoryLayout, links: &[Link], scroll: Point) -> Vec<Edge> {
    let mut out = Vec::with_capacity(l.ports.len());
    let source = |r: Rect| {
        if r.left >= l.heap.rect.left {
            target_point(r)
        } else {
            source_point(r)
        }
    };
    for link in links {
        let Some(&i) = l.id_to_cell.get(&link.from_id) else {
            continue;
        };
        let (Some(&r), Some(&j)) = (l.ports.get(&i), l.destinations.get(&i)) else {
            continue;
        };
        if !l.id_to_cell.contains_key(&link.to_id) {
            continue;
        }
        let Some(&dest) = l.targets.get(&j) else {
            continue;
        };
        let to = if l.vertical.contains(&j) {
            Point {
                x: (dest.left + dest.right) * 0.5,
                y: dest.bottom,
            }
        } else {
            source(dest)
        };
        out.push(Edge {
            from: source(r),
            to,
            ctrl: [Point::default(); 3],
            resolved: true,
            from_cell: i,
            to_cell: Some(j),
            inactive: l.dimmed(i),
            changed: l.changed.contains(&i),
        });
    }
    route(l, &mut out);
    for &(i, r) in &l.unresolved {
        let from = source(r);
        let sign = if r.left >= l.heap.rect.left { -1. } else { 1. };
        let to = Point {
            x: from.x + sign * UNRESOLVED_STUB * l.k,
            y: from.y,
        };
        out.push(Edge {
            from,
            to,
            ctrl: [from; 3],
            resolved: false,
            from_cell: i,
            to_cell: None,
            inactive: l.dimmed(i),
            changed: l.changed.contains(&i),
        });
    }
    for e in &mut out {
        for p in [&mut e.from, &mut e.to]
            .into_iter()
            .chain(e.ctrl.iter_mut())
        {
            p.x -= scroll.x;
            p.y -= scroll.y;
        }
    }
    out
}
/// Hit-test the same segments used for painting and the recorded bounds.
pub fn distance_to(edge: &Edge, p: Point) -> f32 {
    edge.points()
        .windows(2)
        .map(|s| {
            let (a, b) = (s[0], s[1]);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / (dx * dx + dy * dy).max(f32::EPSILON))
                .clamp(0., 1.);
            (p.x - a.x - t * dx).hypot(p.y - a.y - t * dy)
        })
        .fold(f32::INFINITY, f32::min)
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
