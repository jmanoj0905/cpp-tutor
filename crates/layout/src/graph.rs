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
type Edges<'a> = &'a [(usize, usize, Option<usize>)];

/// How many columns and rows cells take.
pub fn extent(cells: &[Point]) -> (f32, f32) {
    let most = |of: fn(&Point) -> f32| cells.iter().map(of).fold(0., f32::max) + 1.;
    (most(|c| c.0), most(|c| c.1))
}

/// Whether every node has at most two neighbours and some lead back: a
/// doubly linked list, which goes along a line.
pub fn is_doubly_linked(n: usize, edges: Edges) -> bool {
    let pairs: std::collections::HashSet<_> = edges
        .iter()
        .filter(|e| e.0 < n && e.1 < n && e.0 != e.1)
        .map(|e| (e.0, e.1))
        .collect();
    let mut neighbours = vec![0; n];
    for &(a, b) in &pairs {
        if a < b || !pairs.contains(&(b, a)) {
            neighbours[a] += 1;
            neighbours[b] += 1;
        }
    }
    let back = pairs.iter().filter(|(a, b)| pairs.contains(&(*b, *a)));
    // A pointer up to the parent makes a small tree look like one too, but
    // there it is one pointer of three.
    back.count() * 3 >= pairs.len() * 2 && !pairs.is_empty() && neighbours.iter().all(|&k| k <= 2)
}

/// Lists, a row each, in columns.
pub fn chains(n: usize, edges: Edges) -> Vec<Point> {
    let mut near = vec![Vec::new(); n];
    let mut led = vec![false; n];
    for &(from, to, _) in edges {
        if from < n && to < n && from != to {
            near[from].push(to);
            led[to] = true;
        }
    }
    let ends = (0..n).filter(|&i| near[i].iter().all(|x| *x == near[i][0]) && !near[i].is_empty());
    let starts: Vec<_> = (0..n)
        .filter(|&i| !led[i])
        .chain(ends)
        .chain(0..n)
        .collect();
    let mut seen = vec![false; n];
    let mut at = vec![(0., 0.); n];
    let mut row = 0.;
    for start in starts {
        let (mut next, mut col) = (Some(start), 0.);
        while let Some(i) = next.filter(|&i| !seen[i]) {
            seen[i] = true;
            at[i] = (col, row);
            col += 1.;
            next = near[i].iter().copied().find(|&j| !seen[j]);
        }
        if col > 0. {
            row += 1.
        }
    }
    at
}

/// Trees side by side, in columns and rows. No two nodes share a column
/// unless one leads down to the other: a node stands between its left and
/// its right subtree, or over the middle of its children.
pub fn tree(n: usize, edges: Edges) -> Vec<Point> {
    let mut children = vec![Vec::new(); n];
    let mut root = vec![true; n];
    for &(from, to, slot) in edges {
        if from < n && to < n && from != to {
            children[from].push((to, slot));
            root[to] = false;
        }
    }
    enum Do {
        Enter(usize, f32),
        Place(usize),
        Over(usize, Vec<usize>),
    }
    let mut seen = vec![false; n];
    let mut at = vec![(0., 0.); n];
    let mut col = 0.;
    // A cycle has no root: it starts anywhere.
    let roots: Vec<_> = (0..n).filter(|&i| root[i]).chain(0..n).collect();
    for start in roots {
        if std::mem::replace(&mut seen[start], true) {
            continue;
        }
        let mut work = vec![Do::Enter(start, 0.)];
        while let Some(w) = work.pop() {
            match w {
                Do::Enter(i, depth) => {
                    at[i].1 = depth;
                    let mut own = Vec::new();
                    for &(j, slot) in &children[i] {
                        if !std::mem::replace(&mut seen[j], true) {
                            own.push((j, slot))
                        }
                    }
                    let enter = |j: &usize| Do::Enter(*j, depth + 1.);
                    let sided = own.iter().any(|c| c.1.is_some());
                    if sided || own.is_empty() {
                        type Side = Vec<(usize, Option<usize>)>;
                        let (left, right): (Side, Side) =
                            own.iter().copied().partition(|c| c.1 == Some(0));
                        work.extend(right.iter().rev().map(|c| enter(&c.0)));
                        work.push(Do::Place(i));
                        work.extend(left.iter().rev().map(|c| enter(&c.0)));
                    } else {
                        let own: Vec<_> = own.into_iter().map(|c| c.0).collect();
                        work.push(Do::Over(i, own.clone()));
                        work.extend(own.iter().rev().map(enter));
                    }
                }
                Do::Place(i) => {
                    at[i].0 = col;
                    col += 1.
                }
                Do::Over(i, own) => at[i].0 = (at[own[0]].0 + at[own[own.len() - 1]].0) / 2.,
            }
        }
    }
    at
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
        let cells = if kind == "list" {
            chains(n, edges)
        } else {
            tree(n, edges)
        };
        let (cols, rows) = extent(&cells);
        let part = |at: f32, n: f32| if n <= 1. { 0.5 } else { at / (n - 1.) };
        return cells
            .into_iter()
            .map(|(x, y)| (part(x, cols), part(y, rows)))
            .collect();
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
    let smallest = match outline {
        Outline::Circle(r) => r,
        Outline::Box(w, h) => w.min(h),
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
                // Away from the other nodes, or up; turned where something
                // is written.
                let (mut out, len) = toward(mid, a);
                if len < 1. {
                    out = (0., -1.);
                }
                let free = |out: &Point| {
                    let c = along(a, *out, border(a, a, *out, outline) + LOOP_R * 0.6);
                    let r = around(c, (2. * LOOP_R, 2. * LOOP_R));
                    let own = |t: &Rect| {
                        t.left <= a.0 && a.0 <= t.right && t.top <= a.1 && a.1 <= t.bottom
                    };
                    !taken.iter().any(|t| !own(t) && overlap(t, &r))
                };
                let turned = (0..8).map(|i| {
                    let by = [0., 1., -1., 2., -2., 3., -3., 4.][i] * TAU / 8.;
                    let (s, c) = by.sin_cos();
                    (out.0 * c - out.1 * s, out.0 * s + out.1 * c)
                });
                out = turned.into_iter().find(free).unwrap_or(out);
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
                APART.min(0.6 * smallest)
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
