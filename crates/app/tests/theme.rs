use cpp_tutor_app::theme::{self, Theme};
use eframe::egui::{Color32, Context, FontFamily, FontId, RawInput};

/// `#rgb` / `#rrggbb` anywhere in a token value (`1px dotted #111`).
fn colour(value: &str) -> Option<Color32> {
    let hex = value.split_whitespace().find_map(|w| w.strip_prefix('#'))?;
    let hex: String = match hex.len() {
        3 => hex.chars().flat_map(|c| [c, c]).collect(),
        6 => hex.into(),
        _ => panic!("unexpected colour {value}"),
    };
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
    Some(Color32::from_rgb(byte(0), byte(2), byte(4)))
}

/// Every colour among the site's `:root` tokens (copied from the web
/// reference by `scripts/ui-reference.sh`) has a `Theme` constant equal to it.
#[test]
fn theme_matches_web_tokens() {
    let tokens: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(include_str!("data/web-tokens.json")).unwrap();
    let theme = |name: &str| -> Option<Color32> {
        Some(match name {
            "--bg" => Theme::BG,
            "--panel" => Theme::PANEL,
            "--code-bg" => Theme::CODE_BG,
            "--ink" | "--border-dotted" => Theme::INK,
            "--ink-soft" => Theme::INK_SOFT,
            "--green" => Theme::GREEN,
            "--red" => Theme::RED,
            "--blue" | "--outline-selected" => Theme::BLUE,
            "--blue-pale" => Theme::BLUE_PALE,
            "--blue-deep" => Theme::BLUE_DEEP,
            "--yellow" => Theme::YELLOW,
            _ => return None,
        })
    };
    let mut checked = 0;
    for (name, value) in &tokens {
        let Some(web) = colour(value.as_str().unwrap()) else {
            continue;
        };
        assert_eq!(theme(name), Some(web), "{name}: {value}");
        checked += 1;
    }
    assert_eq!(checked, 13);
    assert!(tokens["--mono"]
        .as_str()
        .unwrap()
        .starts_with("\"JetBrains Mono\""));
}

fn context() -> Context {
    let ctx = Context::default();
    ctx.set_fonts(theme::fonts());
    let _ = ctx.run(RawInput::default(), |_| {});
    ctx
}

/// JetBrains Mono is the only face drawn: both families start with it,
/// and its 600/1000 em advance is what `layout::Metrics` assumes.
#[test]
fn jetbrains_mono_is_the_face() {
    let defs = theme::fonts();
    for family in [FontFamily::Monospace, FontFamily::Proportional] {
        assert_eq!(defs.families[&family][0], "JetBrainsMono-Regular");
    }
    let ctx = context();
    for weight in [400, 500, 700] {
        let w = ctx.fonts_mut(|f| f.glyph_width(&theme::font(12., weight), 'm'));
        assert!(
            (w - layout::Metrics::for_font_px(12.).char_w).abs() < 1e-3,
            "{weight}: {w}"
        );
    }
    let body = ctx.fonts_mut(|f| f.glyph_width(&FontId::proportional(12.), 'i'));
    assert!((body - 7.2).abs() < 1e-3, "{body}");
}

/// The symbols the views draw are in JetBrains Mono, and glyphs it lacks
/// (emoji in user code) still draw, from egui's fallback faces.
#[test]
fn missing_glyphs_fall_back() {
    let ctx = context();
    for weight in [400, 500, 700] {
        let id = theme::font(12., weight);
        for c in ['▶', '→', '·', '●', '😀'] {
            assert!(ctx.fonts_mut(|f| f.has_glyph(&id, c)), "{weight} {c}");
        }
    }
}
