//! Unit-square coordinates, independent of the painting surface.
use crate::Rect;
use std::f32::consts::{FRAC_PI_2, TAU};
type Point = (f32, f32);
pub const CIRCLE_MAX: usize = 30;
fn fraction(i: usize, n: usize) -> f32 {
    if n <= 1 {
        0.5
    } else {
        i as f32 / (n - 1) as f32
    }
}
pub fn positions(
    kind: &str,
    n: usize,
    edges: &[(usize, usize, Option<usize>)],
    grid: Option<(usize, usize)>,
) -> Vec<Point> {
    if n == 0 {
        return vec![];
    }
    if matches!(kind, "tree" | "trie" | "list") {
        let mut children = vec![Vec::new(); n];
        let mut root = vec![true; n];
        for &(from, to, slot) in edges {
            if from < n && to < n {
                children[from].push((to, slot));
                root[to] = false;
            }
        }
        let mut seen = vec![false; n];
        let mut pos = vec![(0.5, 0.5); n];
        let roots = (0..n).filter(|&i| root[i]);
        if kind == "list" {
            let mut chains = Vec::new();
            for start in roots.chain(0..n) {
                if seen[start] {
                    continue;
                }
                let mut chain = Vec::new();
                let mut next = Some(start);
                while let Some(i) = next {
                    if std::mem::replace(&mut seen[i], true) {
                        break;
                    }
                    chain.push(i);
                    next = children[i].first().map(|e| e.0);
                }
                chains.push(chain);
            }
            let len = chains.iter().map(Vec::len).max().unwrap_or(1);
            for (r, chain) in chains.iter().enumerate() {
                for (c, &i) in chain.iter().enumerate() {
                    pos[i] = (fraction(c, len), fraction(r, chains.len()));
                }
            }
        } else {
            let mut bands = vec![];
            let mut depth = 0;
            for start in roots {
                let mut row = vec![(start, Some(0.5))];
                seen[start] = true;
                let mut band = vec![];
                let mut d = 0;
                let mut half = 0.25;
                while !row.is_empty() {
                    let mut next = vec![];
                    for (index, &(i, x)) in row.iter().enumerate() {
                        band.push((i, x.unwrap_or_else(|| fraction(index, row.len())), d));
                        for &(j, slot) in &children[i] {
                            if std::mem::replace(&mut seen[j], true) {
                                continue;
                            }
                            let child_x =
                                slot.map(|s| x.unwrap_or(0.5) + if s == 0 { -half } else { half });
                            next.push((j, child_x));
                        }
                    }
                    depth = depth.max(d);
                    d += 1;
                    half /= 2.;
                    row = next;
                }
                bands.push(band);
            }
            let total = bands.iter().map(Vec::len).sum::<usize>().max(1) as f32;
            let mut left = 0.;
            for band in bands {
                let width = band.len() as f32 / total;
                for (i, x, d) in band {
                    pos[i] = (left + x * width, fraction(d, depth + 1));
                }
                left += width;
            }
        }
        return pos;
    }
    if kind == "grid" || n > CIRCLE_MAX {
        let cols = (n as f32).sqrt().ceil() as usize;
        let (rows, cols) = grid.unwrap_or((n.div_ceil(cols), cols));
        let cols = cols.max(1);
        return (0..n)
            .map(|i| (fraction(i % cols, cols), fraction(i / cols, rows)))
            .collect();
    }
    (0..n)
        .map(|i| {
            let angle = TAU * i as f32 / n as f32 - FRAC_PI_2;
            (0.5 + 0.4 * angle.cos(), 0.5 + 0.4 * angle.sin())
        })
        .collect()
}

/// The distance between the two closest points.
pub fn spacing(points: &[Point]) -> f32 {
    let mut by_x = points.to_vec();
    by_x.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut best = f32::INFINITY;
    for (i, a) in by_x.iter().enumerate() {
        for b in &by_x[i + 1..] {
            if b.0 - a.0 >= best {
                break;
            }
            best = best.min((a.0 - b.0).hypot(a.1 - b.1));
        }
    }
    best
}

/// A node's border, around its centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outline {
    Circle(f32),
    /// Half its width and height.
    Box(f32, f32),
}
/// An edge to route between two nodes.
#[derive(Clone, Debug)]
pub struct Link {
    pub from: usize,
    pub to: usize,
    pub directed: bool,
    /// Drawn as an arc, out of the way of the straight ones.
    pub bow: bool,
    /// The size of what is written on it.
    pub label: Option<(f32, f32)>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Path {
    Line(Point, Point),
    Curve(Vec<Point>),
    /// The nodes leave no room for it.
    Hidden,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub path: Path,
    pub label: Option<Rect>,
}
/// How far an arc bows out, and how far apart two edges run that join the
/// same nodes in opposite directions.
const BOW: f32 = 34.;
const APART: f32 = 5.;
const LOOP_R: f32 = 9.;
/// Labels look for a free place among at most this many edges.
const CROWD: usize = 200;

fn toward(a: Point, b: Point) -> (Point, f32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy);
    let by = len.max(f32::EPSILON);
    ((dx / by, dy / by), len)
}
fn along(p: Point, d: Point, t: f32) -> Point {
    (p.0 + d.0 * t, p.1 + d.1 * t)
}
/// How far from `p`, inside the node at `centre`, the border is along `d`.
fn border(centre: Point, p: Point, d: Point, outline: Outline) -> f32 {
    let (x, y) = (p.0 - centre.0, p.1 - centre.1);
    match outline {
        Outline::Circle(r) => {
            let mid = x * d.0 + y * d.1;
            let c = x * x + y * y - r * r;
            (mid * mid - c).max(0.).sqrt() - mid
        }
        Outline::Box(w, h) => {
            let side = |at: f32, d: f32, half: f32| {
                if d.abs() < 1e-6 {
                    f32::INFINITY
                } else {
                    (half * d.signum() - at) / d
                }
            };
            side(x, d.0, w).min(side(y, d.1, h)).max(0.)
        }
    }
}
fn overlap(a: &Rect, b: &Rect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}
fn around(c: Point, (w, h): (f32, f32)) -> Rect {
    Rect {
        left: c.0 - w / 2.,
        top: c.1 - h / 2.,
        right: c.0 + w / 2.,
        bottom: c.1 + h / 2.,
    }
}

/// Each edge from the border of one node to the border of the other, and a
/// place on it for its label clear of `taken` (nodes and what is written by
/// them) and of the other labels, where there is one.
pub fn route(at: &[Point], outline: Outline, links: &[Link], taken: &[Rect]) -> Vec<Route> {
    let both: std::collections::HashSet<(usize, usize)> = links
        .iter()
        .filter(|l| l.directed)
        .map(|l| (l.from, l.to))
        .collect();
    let mid = {
        let n = at.len().max(1) as f32;
        let sum = at.iter().fold((0., 0.), |s, p| (s.0 + p.0, s.1 + p.1));
        (sum.0 / n, sum.1 / n)
    };
    let mut placed: Vec<Rect> = Vec::new();
    let mut place = |size: Option<(f32, f32)>, spots: &mut dyn Iterator<Item = Point>| {
        let size = size?;
        let mut best: Option<(usize, Rect)> = None;
        for spot in spots {
            let r = around(spot, size);
            if links.len() > CROWD {
                return Some(r);
            }
            // Covering a node is worse than covering another weight.
            let hits = taken.iter().filter(|t| overlap(t, &r)).count() * 100
                + placed.iter().filter(|t| overlap(t, &r)).count();
            if best.is_none_or(|b| hits < b.0) {
                best = Some((hits, r));
            }
            if hits == 0 {
                break;
            }
        }
        placed.extend(best.map(|b| b.1));
        best.map(|b| b.1)
    };
    // The middle first, then away from it on either side.
    const SPOTS: [f32; 11] = [
        0.5, 0.42, 0.58, 0.34, 0.66, 0.26, 0.74, 0.18, 0.82, 0.1, 0.9,
    ];
    links
        .iter()
        .map(|l| {
            let (a, b) = (at[l.from], at[l.to]);
            if l.from == l.to {
                // Away from the other nodes, or up.
                let (mut out, len) = toward(mid, a);
                if len < 1. {
                    out = (0., -1.);
                }
                let c = along(a, out, border(a, a, out, outline) + LOOP_R * 0.6);
                let from = out.1.atan2(out.0) + TAU / 2.;
                let inside = |p: Point| {
                    let (d, len) = toward(a, p);
                    len < border(a, a, d, outline)
                };
                let points: Vec<_> = (0..=48)
                    .map(|i| from + TAU * i as f32 / 48.)
                    .map(|t| (c.0 + LOOP_R * t.cos(), c.1 + LOOP_R * t.sin()))
                    .filter(|&p| !inside(p))
                    .collect();
                let reach = l.label.map_or(0., |(w, h)| {
                    LOOP_R + (w / 2. * out.0).abs() + (h / 2. * out.1).abs() + 1.
                });
                let label = place(l.label, &mut std::iter::once(along(c, out, reach)));
                return Route {
                    path: Path::Curve(points),
                    label,
                };
            }
            let (d, len) = toward(a, b);
            if l.bow {
                let bend = ((a.0 + b.0) / 2. + d.1 * BOW, (a.1 + b.1) / 2. - d.0 * BOW);
                let (u, _) = toward(a, bend);
                let (v, _) = toward(b, bend);
                let a = along(a, u, border(a, a, u, outline));
                let b = along(b, v, border(b, b, v, outline));
                let point = |t: f32| {
                    let s = 1. - t;
                    let f = |a: f32, c: f32, b: f32| s * s * a + 2. * s * t * c + t * t * b;
                    (f(a.0, bend.0, b.0), f(a.1, bend.1, b.1))
                };
                return Route {
                    path: Path::Curve((0..=24).map(|i| point(i as f32 / 24.)).collect()),
                    label: place(l.label, &mut SPOTS.iter().map(|&t| point(t))),
                };
            }
            let side = if l.directed && both.contains(&(l.to, l.from)) {
                APART
            } else {
                0.
            };
            let shift = |p: Point| along(p, (d.1, -d.0), side);
            let (p, q) = (shift(a), shift(b));
            let from = border(a, p, d, outline);
            let to = len - border(b, q, (-d.0, -d.1), outline);
            if to - from < 1. {
                return Route {
                    path: Path::Hidden,
                    label: None,
                };
            }
            // Two edges between the same nodes write on their outer sides.
            let out = l.label.map_or(0., |(w, h)| {
                let reach = (w / 2. * d.1).abs() + (h / 2. * d.0).abs();
                if side > 0. {
                    (reach - side + 1.).max(0.)
                } else {
                    0.
                }
            });
            let label = place(
                l.label,
                &mut SPOTS
                    .iter()
                    .map(|&t| along(along(p, d, from + t * (to - from)), (d.1, -d.0), out)),
            );
            Route {
                path: Path::Line(along(p, d, from), along(p, d, to)),
                label,
            }
        })
        .collect()
}
