use cpp_tutor_app::theme::{self, Palette, Theme, DARK, LIGHT};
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

/// Every colour among the site's `:root` tokens (copied from
/// `legacy-web`) has a light colour equal to it.
#[test]
fn theme_matches_web_tokens() {
    let tokens: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(include_str!("data/web-tokens.json")).unwrap();
    let theme = |name: &str| -> Option<Color32> {
        Some(match name {
            "--bg" => LIGHT.bg,
            "--panel" => LIGHT.panel,
            "--code-bg" => LIGHT.code_bg,
            "--ink" | "--border-dotted" => LIGHT.ink,
            "--ink-soft" => LIGHT.ink_soft,
            "--green" => LIGHT.green,
            "--red" => LIGHT.red,
            "--blue" | "--outline-selected" => LIGHT.blue,
            "--blue-pale" => LIGHT.blue_pale,
            "--blue-deep" => LIGHT.blue_deep,
            "--yellow" => LIGHT.yellow,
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

/// What `over` looks like on `under`, and the WCAG contrast of two colours.
fn blend(over: Color32, under: Color32) -> Color32 {
    let keep = 1. - over.a() as f32 / 255.;
    let mix = |o: u8, u: u8| (o as f32 + u as f32 * keep).round() as u8;
    Color32::from_rgb(
        mix(over.r(), under.r()),
        mix(over.g(), under.g()),
        mix(over.b(), under.b()),
    )
}
fn contrast(a: Color32, b: Color32) -> f32 {
    let light = |c: Color32| {
        let part = |v: u8| {
            let v = v as f32 / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Every text colour of the dark theme can be read on every fill it is drawn
/// on, and what is faint on purpose is no fainter than in light.
#[test]
fn dark_text_can_be_read_on_every_fill() {
    let p = &DARK;
    let washes = [
        p.panel,
        p.just_executed,
        p.error_line,
        p.error_bg,
        p.changed,
        p.active_line,
        p.blue_pale,
        p.notice,
        p.button_face,
    ];
    for (name, text) in [
        ("ink", p.ink),
        ("soft", p.ink_soft),
        ("blue", p.blue),
        ("red", p.red),
        ("green", p.green),
        ("keyword", p.keyword),
        ("type", p.type_name),
        ("number", p.number),
        ("string", p.string),
    ] {
        for fill in washes.map(|w| blend(w, p.panel)) {
            let c = contrast(text, fill);
            assert!(c >= 4.5, "{name} on {fill:?}: {c:.2}");
        }
    }
    // The code under the selection and the find bar's matches.
    for text in [
        p.ink,
        p.ink_soft,
        p.keyword,
        p.type_name,
        p.number,
        p.string,
    ] {
        for fill in [p.selection, p.find_match, p.find_active] {
            assert!(contrast(text, fill) >= 3., "{text:?} on {fill:?}");
        }
    }
    assert!(contrast(p.on_ink, p.ink) >= 4.5 && contrast(p.on_ink, p.red) >= 4.5);
    assert!(contrast(p.button_ink, p.button_face) >= 4.5);
    let faint = |p: &Palette, c| contrast(blend(c, p.panel), p.panel);
    for of in [|p: &Palette| p.gutter, |p: &Palette| p.stdout_title] {
        assert!(faint(p, of(p)) >= faint(&LIGHT, of(&LIGHT)));
    }
    // Lines and outlines.
    for line in [p.blue_deep, p.yellow, p.caret, p.dependent] {
        assert!(contrast(line, p.panel) >= 3., "{line:?}");
    }
    // The hottest DP cell still shows its number.
    let hot = cpp_tutor_app::views::dp_panel::heat_fill(1.);
    assert!(contrast(Theme::ink(), hot) >= 4.5, "{hot:?}");
}

/// Yellow is as bright in both themes: what is on it is drawn as in light.
#[test]
fn text_on_yellow_is_dark_in_both_themes() {
    use cpp_tutor_app::settings::ThemeChoice;
    for choice in [ThemeChoice::Dark, ThemeChoice::Light] {
        theme::apply(&Context::default(), choice);
        for color in [Theme::ink(), Theme::ink_soft(), Theme::blue()] {
            assert!(contrast(theme::on_yellow(color), Theme::yellow()) >= 3.);
        }
        assert_eq!(theme::on_yellow(Theme::ink()), LIGHT.ink);
    }
}

/// Dark until told otherwise; `System` goes with the system, dark when it
/// does not say.
#[test]
fn the_theme_follows_the_choice_and_the_system() {
    use cpp_tutor_app::settings::ThemeChoice;
    use eframe::egui;
    let ctx = Context::default();
    theme::install(&ctx);
    let drawn = |choice, system| {
        let input = RawInput {
            system_theme: system,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| theme::apply(ctx, choice));
        assert_eq!(ctx.style().visuals.dark_mode, theme::is_dark());
        assert_eq!(ctx.style().visuals.override_text_color, Some(Theme::ink()));
        theme::is_dark()
    };
    let (dark, light) = (Some(egui::Theme::Dark), Some(egui::Theme::Light));
    assert!(drawn(ThemeChoice::default(), light));
    assert!(!drawn(ThemeChoice::Light, dark));
    assert!(!drawn(ThemeChoice::System, light));
    assert!(drawn(ThemeChoice::System, dark));
    assert!(drawn(ThemeChoice::System, None));
}
