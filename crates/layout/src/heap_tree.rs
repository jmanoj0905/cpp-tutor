//! Width-aware placement of the backing array of a binary heap.
#[derive(Default, Debug)]
pub struct Geometry {
    /// Centre x and top y, in backing-array order.
    pub positions: Vec<(f32, f32)>,
    pub edges: Vec<[(f32, f32); 2]>,
    pub width: f32,
    pub height: f32,
}
pub fn layout_heap_tree(sizes: &[(f32, f32)], h_gap: f32, v_gap: f32, pad: f32) -> Geometry {
    if sizes.is_empty() {
        return Geometry::default();
    }
    let mut tops = vec![0.0_f32; sizes.len().ilog2() as usize + 1];
    for (i, &(_, h)) in sizes.iter().enumerate() {
        let r = (i + 1).ilog2() as usize;
        tops[r] = tops[r].max(h);
    }
    let mut y = pad;
    for top in &mut tops {
        let height = *top;
        *top = y;
        y += height + v_gap;
    }
    let mut positions = vec![(0., 0.); sizes.len()];
    fn place(
        i: usize,
        positions: &mut [(f32, f32)],
        sizes: &[(f32, f32)],
        tops: &[f32],
        cursor: &mut f32,
        gap: f32,
    ) -> f32 {
        let left = 2 * i + 1;
        let x = if left >= sizes.len() {
            let x = *cursor + sizes[i].0 / 2.;
            *cursor += sizes[i].0 + gap;
            x
        } else {
            let l = place(left, positions, sizes, tops, cursor, gap);
            if left + 1 < sizes.len() {
                (l + place(left + 1, positions, sizes, tops, cursor, gap)) / 2.
            } else {
                l
            }
        };
        positions[i] = (x, tops[(i + 1).ilog2() as usize]);
        x
    }
    let mut cursor = pad;
    place(0, &mut positions, sizes, &tops, &mut cursor, h_gap);
    let min_x = positions
        .iter()
        .zip(sizes)
        .map(|(p, s)| p.0 - s.0 / 2.)
        .fold(pad, f32::min);
    for p in &mut positions {
        p.0 += pad - min_x;
    }
    let width = positions
        .iter()
        .zip(sizes)
        .map(|(p, s)| p.0 + s.0 / 2.)
        .fold(0., f32::max)
        + pad;
    let edges = (1..sizes.len())
        .map(|i| {
            let p = (i - 1) / 2;
            [(positions[p].0, positions[p].1 + sizes[p].1), positions[i]]
        })
        .collect();
    Geometry {
        positions,
        edges,
        width,
        height: y - v_gap + pad,
    }
}
