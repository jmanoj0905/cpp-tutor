use layout::{box_width, Metrics};

/// JetBrains Mono advances every glyph 600/1000 em.
#[test]
fn metrics_jetbrains_12px_advance_is_7_2() {
    assert!((Metrics::for_font_px(12.).char_w - 7.2).abs() < 1e-4);
    assert!((Metrics::for_font_px(10.).char_w - 6.0).abs() < 1e-4);
}

/// A grid cell as the site draws it: dotted box, padding 2px 6px, then
/// label, 8px gap, type tag (10px text, padding 0 4px, dotted border), 8px
/// gap, value. Width measured from the web reference `stl-node-containers`,
/// node `frame[0:main]/l/[0]` (`[0]`, `int`, `1`).
#[test]
fn box_width_matches_site_cell() {
    const WEB_WIDTH: f32 = 86.81;
    let data = Metrics::for_font_px(12.);
    let tag = Metrics::for_font_px(10.);
    let border = 1.;
    let gap = 8.;
    let width = 2. * border
        + 2. * 6.
        + "[0]".len() as f32 * data.char_w
        + gap
        + box_width("int", 0., 4., &tag)
        + 2. * border
        + gap
        + "1".len() as f32 * data.char_w;
    assert!((width - WEB_WIDTH).abs() <= 1., "{width} vs {WEB_WIDTH}");
}
