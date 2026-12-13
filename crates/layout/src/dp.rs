//! The DP grid shrinks until the scrolling threshold, at a uniform pitch.
pub const CELL_MAX: f32 = 36.;
pub const CELL_MIN: f32 = 14.;
pub const DIGIT_MIN: f32 = 20.;
pub fn grid_pitch(cols: usize, rows: usize, available: f32) -> f32 {
    (available.min(12. * CELL_MAX) / (cols.max(rows).max(1) as f32))
        .floor()
        .clamp(CELL_MIN, CELL_MAX)
}
pub fn arrow_path(from: (usize, usize), to: (usize, usize), pitch: f32) -> [(f32, f32); 3] {
    let center = |(r, c): (usize, usize)| ((c as f32 + 0.5) * pitch, (r as f32 + 0.5) * pitch);
    let a = center(from);
    let b = center(to);
    [a, ((a.0 + b.0) / 2., (a.1 + b.1 - pitch) / 2.), b]
}
