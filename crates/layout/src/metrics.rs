/// Monospace metrics used throughout the visualizations: JetBrains Mono,
/// whose every glyph advances 600/1000 em.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub char_w: f32,
    pub line_h: f32,
    pub pad_x: f32,
    pub pad_y: f32,
}

impl Metrics {
    pub fn for_font_px(px: f32) -> Self {
        let scale = px / 12.0;
        Self {
            char_w: 0.6 * px,
            line_h: 17.0 * scale,
            pad_x: 7.0 * scale,
            pad_y: 6.0 * scale,
        }
    }
}

pub fn box_width(label: &str, min_width: f32, pad_x: f32, m: &Metrics) -> f32 {
    min_width.max((label.chars().count() as f32 * m.char_w + 2.0 * pad_x).ceil())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn box_width_matches_text_metrics() {
        let m = Metrics::for_font_px(12.0);
        assert_eq!(box_width("abc", 0.0, 8.0, &m), 38.0);
        assert_eq!(box_width("", 24.0, 8.0, &m), 24.0);
    }
}
