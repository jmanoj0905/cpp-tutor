//! Unit-square coordinates, independent of the painting surface.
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
pub fn label_point(a: Point, b: Point, offset: f32) -> Point {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let scale = offset / dx.hypot(dy).max(f32::EPSILON);
    (
        (a.0 + b.0) * 0.5 + dy * scale,
        (a.1 + b.1) * 0.5 - dx * scale,
    )
}
pub fn trim_endpoint(a: Point, b: Point, r: f32) -> Point {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let scale = r / dx.hypot(dy).max(f32::EPSILON);
    (b.0 - dx * scale, b.1 - dy * scale)
}
