use eframe::egui::*;
/// One table for both themes: a colour's name, then what it is in light and
/// in dark.
macro_rules! palettes {
    ($($(#[$doc:meta])* $name:ident: $light:expr, $dark:expr;)*) => {
        /// Every colour of one theme.
        #[derive(Debug, PartialEq)]
        pub struct Palette {
            $($(#[$doc])* pub $name: Color32,)*
        }
        /// The site's colours (`legacy-web:frontend/src/index.css`).
        pub static LIGHT: Palette = Palette { $($name: $light,)* };
        pub static DARK: Palette = Palette { $($name: $dark,)* };
        /// The colours of the theme in use.
        pub struct Theme;
        impl Theme {
            $($(#[$doc])* pub fn $name() -> Color32 { palette().$name })*
        }
    };
}
const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
const fn wash(hex: u32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied_const((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, alpha)
}
palettes! {
    bg: rgb(0xffffff), rgb(0x161616);
    panel: rgb(0xffffff), rgb(0x161616);
    code_bg: rgb(0xffffff), rgb(0x161616);
    ink: rgb(0x111111), rgb(0xe6e6e6);
    ink_soft: rgb(0x555555), rgb(0xb0b0b0);
    /// Text on a chip filled with `ink` or `red`.
    on_ink: rgb(0xffffff), rgb(0x161616);
    /// The just-executed line and its arrow.
    green: rgb(0x2e8b3d), rgb(0x62c873);
    /// The next line's arrow and unresolved pointers.
    red: rgb(0xd6322a), rgb(0xff7d74);
    /// Resolved pointers and selection.
    blue: rgb(0x2452cc), rgb(0x82a8ff);
    /// Behind the current call, a hovered or a chosen row.
    blue_pale: rgb(0xdbe6ff), rgb(0x233766);
    /// The outline of a chosen node, stronger than `blue`.
    blue_deep: rgb(0x13276b), rgb(0xd0deff);
    /// The outline of the DP cells computed from the chosen one.
    dependent: rgb(0xdbe6ff), rgb(0x4a66ad);
    /// "Current": a changed value, the current code line, and the current
    /// call in the call *log* (the call tree marks it `blue_pale`). Text on
    /// it goes through [`on_yellow`].
    yellow: rgb(0xf2b100), rgb(0xf2b100);
    /// The line that just ran.
    just_executed: wash(0x2e8b3d, 31), wash(0x62c873, 41);
    error_line: wash(0xd6322a, 41), wash(0xff7d74, 51);
    /// The error banner.
    error_bg: wash(0xd6322a, 26), wash(0xff7d74, 36);
    /// Line numbers, a dimmed `ink_soft`.
    gutter: wash(0x555555, 140), wash(0xb0b0b0, 158);
    /// Behind a changed value.
    changed: wash(0xf2b100, 56), wash(0xf2b100, 56);
    /// Faint titles, and menu items that do not apply.
    stdout_title: rgb(0x9a9a9a), rgb(0x868686);
    notice: rgb(0xffef9f), rgb(0x443600);
    /// The editor's cursor line and its gutter.
    active_line: wash(0xf4c20d, 46), wash(0xf4c20d, 36);
    /// Over the window behind a dialog.
    backdrop: wash(0x1a1a1a, 89), wash(0x000000, 150);
    transparent: Color32::TRANSPARENT, Color32::TRANSPARENT;
    button_face: rgb(0xefefef), rgb(0x2c2c2c);
    button_ink: rgb(0x000000), rgb(0xe6e6e6);

    // Syntax (comments and preprocessor lines use `ink_soft`).
    /// Keywords, drawn bold.
    keyword: rgb(0x8250df), rgb(0xbd9cff);
    type_name: rgb(0x0e7490), rgb(0x63cbe0);
    number: rgb(0xb35900), rgb(0xf2a765);
    string: rgb(0x0a7d3c), rgb(0x86d49c);

    // The editor.
    selection: rgb(0xb2d2ed), rgb(0x264a73);
    caret: rgb(0x000000), rgb(0xffffff);
    matching_bracket: wash(0x328c82, 82), wash(0x5abeb4, 90);
    nonmatching_bracket: wash(0xbb5555, 68), wash(0xe66e6e, 90);
    /// Every match of the find bar ...
    find_match: rgb(0xffff00), rgb(0x544a00);
    /// ... and the current one.
    find_active: rgb(0xff9632), rgb(0x8a4300);
}

thread_local! {
    /// The interface draws on one thread, which owns its theme (so tests,
    /// each on its own, do not disturb each other).
    static CURRENT: std::cell::Cell<&'static Palette> = const { std::cell::Cell::new(&DARK) };
}
/// The colours in use.
pub fn palette() -> &'static Palette {
    CURRENT.get()
}
pub fn is_dark() -> bool {
    std::ptr::eq(palette(), &DARK)
}
/// What `color` is on a yellow fill: yellow is as bright in dark, so text
/// and lines on it keep light's colours.
pub fn on_yellow(color: Color32) -> Color32 {
    let p = palette();
    match color {
        c if c == p.ink => LIGHT.ink,
        c if c == p.ink_soft => LIGHT.ink_soft,
        c if c == p.blue => LIGHT.blue,
        c => c,
    }
}
/// egui's own style (tooltips, text fields, scroll bars) in both themes.
pub fn install(ctx: &Context) {
    for (theme, p) in [
        (eframe::egui::Theme::Light, &LIGHT),
        (eframe::egui::Theme::Dark, &DARK),
    ] {
        let mut style = Style {
            visuals: theme.default_visuals(),
            ..Default::default()
        };
        let v = &mut style.visuals;
        v.window_corner_radius = CornerRadius::ZERO;
        v.menu_corner_radius = CornerRadius::ZERO;
        v.override_text_color = Some(p.ink);
        if theme == eframe::egui::Theme::Dark {
            v.panel_fill = p.panel;
            v.window_fill = p.button_face;
            v.extreme_bg_color = p.panel;
            v.text_cursor.stroke.color = p.caret;
        }
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
            &mut v.widgets.noninteractive,
        ] {
            w.corner_radius = CornerRadius::ZERO
        }
        style.animation_time = 0.;
        style.scroll_animation = style::ScrollAnimation::none();
        ctx.set_style_of(theme, style);
    }
}
/// Draws from here on in the chosen theme. Called at the start of each
/// frame, so that a system changing its own takes the app along.
pub fn apply(ctx: &Context, choice: crate::settings::ThemeChoice) {
    use crate::settings::ThemeChoice as C;
    let preference = match choice {
        C::Dark => ThemePreference::Dark,
        C::Light => ThemePreference::Light,
        C::System => ThemePreference::System,
    };
    // The window's own frame and the system's dialogs follow.
    let id = Id::new("theme-choice");
    if ctx.data(|d| d.get_temp(id)) != Some(choice) {
        ctx.data_mut(|d| d.insert_temp(id, choice));
        ctx.set_theme(preference);
        ctx.send_viewport_cmd(ViewportCommand::SetTheme(match choice {
            C::Dark => SystemTheme::Dark,
            C::Light => SystemTheme::Light,
            C::System => SystemTheme::SystemDefault,
        }));
    }
    CURRENT.set(match ctx.theme() {
        eframe::egui::Theme::Dark => &DARK,
        eframe::egui::Theme::Light => &LIGHT,
    });
}

const REGULAR: &str = "JetBrainsMono-Regular";
const MEDIUM: &str = "JetBrainsMono-Medium";
const BOLD: &str = "JetBrainsMono-Bold";

/// JetBrains Mono 400/500/700 (Google Fonts' v2.211, the faces the site
/// loads) as the only face, in both egui families plus one named family per
/// heavier weight. egui's default faces stay behind it as glyph fallback only
/// (emoji in user code, symbols it lacks).
pub fn fonts() -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let fallback = defs.families[&FontFamily::Monospace].clone();
    for (name, bytes) in [
        (
            REGULAR,
            &include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf")[..],
        ),
        (
            MEDIUM,
            &include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf")[..],
        ),
        (
            BOLD,
            &include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf")[..],
        ),
    ] {
        defs.font_data.insert(
            name.into(),
            std::sync::Arc::new(FontData::from_static(bytes)),
        );
    }
    let chain = |face: &str| [vec![face.to_string()], fallback.clone()].concat();
    defs.families.insert(FontFamily::Monospace, chain(REGULAR));
    defs.families
        .insert(FontFamily::Proportional, chain(REGULAR));
    defs.families
        .insert(FontFamily::Name(MEDIUM.into()), chain(MEDIUM));
    defs.families
        .insert(FontFamily::Name(BOLD.into()), chain(BOLD));
    defs
}

/// The face for a CSS weight, snapped to the loaded 400/500/700 as a
/// browser does (600 draws 700).
pub fn font(size: f32, weight: u16) -> FontId {
    let family = match weight {
        0..=449 => FontFamily::Monospace,
        450..=500 => FontFamily::Name(MEDIUM.into()),
        _ => FontFamily::Name(BOLD.into()),
    };
    FontId::new(size, family)
}

pub fn dots(p: &Painter, a: Pos2, b: Pos2) {
    dots_in(p, a, b, Theme::ink())
}
fn dots_in(p: &Painter, a: Pos2, b: Pos2, color: Color32) {
    let clip = p.clip_rect().expand(1.);
    let (a, b) = if a.x == b.x {
        if a.x < clip.left() || a.x > clip.right() {
            return;
        }
        (
            pos2(a.x, a.y.max(clip.top())),
            pos2(b.x, b.y.min(clip.bottom())),
        )
    } else {
        if a.y < clip.top() || a.y > clip.bottom() {
            return;
        }
        (
            pos2(a.x.max(clip.left()), a.y),
            pos2(b.x.min(clip.right()), b.y),
        )
    };
    if b.x < a.x || b.y < a.y {
        return;
    }
    if a == b {
        return;
    }
    let step = (b - a).normalized() * 2.;
    let mut mesh = Mesh::default();
    let count = ((b - a).length() / 2.) as usize + 1;
    mesh.vertices.reserve(4 * count);
    mesh.indices.reserve(6 * count);
    for i in 0..count {
        mesh.add_colored_rect(
            Rect::from_min_size(a + step * i as f32, Vec2::splat(1.)),
            color,
        );
    }
    p.add(Shape::mesh(mesh));
}
pub fn dotted(p: &Painter, r: Rect) {
    dotted_in(p, r, Theme::ink())
}
/// [`dotted`] in another colour (a dimmed ink, say).
pub fn dotted_in(p: &Painter, r: Rect, color: Color32) {
    if !p.clip_rect().intersects(r) {
        return;
    }
    dots_in(p, r.left_top(), r.right_top(), color);
    dots_in(p, r.left_bottom(), r.right_bottom(), color);
    dots_in(p, r.left_top(), r.left_bottom(), color);
    dots_in(p, r.right_top(), r.right_bottom(), color);
}
/// Text as the site sets it: JetBrains Mono at `size`/`weight`, CSS
/// `letter-spacing` after every glyph, each line `line_h` high (the CSS line
/// box), wrapped at `wrap` when given.
/// Where to scroll the area `salt` in `ui`, which fills it, so that its
/// content from `top` to `bottom` shows; `None` when it does. egui's own
/// `scroll_to_rect` goes wrong when asked in two frames running.
pub fn scroll_into_view(
    ui: &Ui,
    salt: impl std::hash::Hash,
    (top, bottom): (f32, f32),
) -> Option<f32> {
    let id = ui.make_persistent_id(Id::new(salt));
    let at = scroll_area::State::load(ui.ctx(), id).map_or(0., |s| s.offset.y);
    let (gap, end) = (ui.spacing().item_spacing.y, at + ui.max_rect().height());
    if top < at && bottom < end {
        Some(at - (at - top + gap).min(end - bottom - gap))
    } else if bottom > end && top > at {
        Some(at + (bottom - end + gap).min(top - at - gap))
    } else {
        None
    }
}
pub fn css_galley(
    ctx: &Context,
    text: &str,
    font: crate::scene::FontSpec,
    spacing: f32,
    line_h: f32,
    color: Color32,
    wrap: Option<f32>,
) -> std::sync::Arc<Galley> {
    let mut job = text::LayoutJob::default();
    job.append(
        text,
        0.,
        TextFormat {
            font_id: font.id(),
            extra_letter_spacing: spacing,
            line_height: Some(line_h),
            color,
            valign: Align::Center,
            ..Default::default()
        },
    );
    if let Some(w) = wrap {
        job.wrap = text::TextWrapping::wrap_at_width(w);
    }
    ctx.fonts_mut(|f| f.layout_job(job))
}
/// Paints [`css_galley`] text with its first line box's top-left at `at`;
/// returns the galley's rect (line boxes, `line_h` per line).
#[allow(clippy::too_many_arguments)]
pub fn css_text(
    p: &Painter,
    at: Pos2,
    text: &str,
    font: crate::scene::FontSpec,
    spacing: f32,
    line_h: f32,
    color: Color32,
    wrap: Option<f32>,
) -> Rect {
    let g = css_galley(p.ctx(), text, font, spacing, line_h, color, wrap);
    let r = Rect::from_min_size(at, g.size());
    p.galley(at + vec2(0., half_leading(p.ctx(), font, line_h)), g, color);
    r
}
/// CSS centres the font's ascent + descent in each line box; egui puts the
/// glyphs at the top of a taller row. The offset that moves them to where
/// the browser draws them.
pub fn half_leading(ctx: &Context, font: crate::scene::FontSpec, line_h: f32) -> f32 {
    let natural = ctx.fonts_mut(|f| f.row_height(&font.id()));
    ((line_h - natural) / 2.).max(0.)
}
/// Paints left-centred monospace text; returns the text's rect.
pub fn text(p: &Painter, at: Pos2, s: &str, size: f32, color: Color32) -> Rect {
    p.text(at, Align2::LEFT_CENTER, s, FontId::monospace(size), color)
}
pub fn button(ui: &mut Ui, r: Rect, label: &str) -> bool {
    button_response(ui, r, label).clicked()
}
/// [`button`], returning the response (for its hover state).
pub fn button_response(ui: &mut Ui, r: Rect, label: &str) -> Response {
    let response = ui
        .interact(r, ui.make_persistent_id(label), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if response.hovered() {
        ui.painter().rect_filled(r, 0., Theme::blue_pale());
    }
    dotted(ui.painter(), r);
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::monospace(12.),
        Theme::ink(),
    );
    response
}
