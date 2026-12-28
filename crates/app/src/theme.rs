use eframe::egui::*;
/// The site's colours (`legacy-web:frontend/src/index.css`): the `:root`
/// tokens under their CSS names, then the literal colours its rules use.
pub struct Theme;
impl Theme {
    pub const BG: Color32 = Color32::WHITE;
    pub const PANEL: Color32 = Color32::WHITE;
    pub const CODE_BG: Color32 = Color32::WHITE;
    pub const INK: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);
    pub const INK_SOFT: Color32 = Color32::from_rgb(0x55, 0x55, 0x55);
    /// The just-executed line and its arrow.
    pub const GREEN: Color32 = Color32::from_rgb(0x2e, 0x8b, 0x3d);
    /// The next line's arrow and unresolved pointers.
    pub const RED: Color32 = Color32::from_rgb(0xd6, 0x32, 0x2a);
    /// Resolved pointers and selection.
    pub const BLUE: Color32 = Color32::from_rgb(0x24, 0x52, 0xcc);
    pub const BLUE_PALE: Color32 = Color32::from_rgb(0xdb, 0xe6, 0xff);
    pub const BLUE_DEEP: Color32 = Color32::from_rgb(0x13, 0x27, 0x6b);
    /// "Current": a changed value, the current code line, and the current
    /// call in the call *log* (the call tree marks it `--blue-pale`).
    pub const YELLOW: Color32 = Color32::from_rgb(0xf2, 0xb1, 0x00);

    /// `.cm-line.cm-just-executed`: rgba(46, 139, 61, 0.12).
    pub const JUST_EXECUTED: Color32 = Color32::from_rgba_unmultiplied_const(46, 139, 61, 31);
    /// `.cm-line.cm-error-line`: rgba(214, 50, 42, 0.16).
    pub const ERROR_LINE: Color32 = Color32::from_rgba_unmultiplied_const(214, 50, 42, 41);
    /// `.error` banner: rgba(214, 50, 42, 0.1).
    pub const ERROR_BG: Color32 = Color32::from_rgba_unmultiplied_const(214, 50, 42, 26);
    /// Line numbers: rgba(85, 85, 85, 0.55), a dimmed `--ink-soft`.
    pub const GUTTER: Color32 = Color32::from_rgba_unmultiplied_const(85, 85, 85, 140);
    /// `.cell-changed`: rgba(242, 177, 0, 0.22) behind a changed value.
    pub const CHANGED: Color32 = Color32::from_rgba_unmultiplied_const(242, 177, 0, 56);
    /// `.stdout-title`.
    pub const STDOUT_TITLE: Color32 = Color32::from_rgb(0x9a, 0x9a, 0x9a);
    /// `.limit-notice`, `.bp-dead-notice`.
    pub const NOTICE: Color32 = Color32::from_rgb(0xff, 0xef, 0x9f);
    /// The editor's cursor line and its gutter: rgba(244, 194, 13, 0.18).
    pub const ACTIVE_LINE: Color32 = Color32::from_rgba_unmultiplied_const(244, 194, 13, 46);
    /// `.help-backdrop`: rgba(26, 26, 26, 0.35).
    pub const BACKDROP: Color32 = Color32::from_rgba_unmultiplied_const(26, 26, 26, 89);
    /// `.run:hover` text: `#fff`.
    pub const WHITE: Color32 = Color32::WHITE;
    /// CSS `transparent` (an unselected tab's bottom border).
    pub const TRANSPARENT: Color32 = Color32::TRANSPARENT;
    /// The browser's default button face (`.help-close` has no rule of its
    /// own, so Chrome draws it): `#efefef` …
    pub const BUTTON_FACE: Color32 = Color32::from_rgb(0xef, 0xef, 0xef);
    /// … with a 2px `#000000` border and black text.
    pub const BUTTON_INK: Color32 = Color32::BLACK;

    // Syntax colours: `cppHighlight` in `legacy-web:frontend/src/CodePanel.tsx`
    // (comments and preprocessor lines use `INK_SOFT`).
    /// Keywords, drawn bold.
    pub const KEYWORD: Color32 = Color32::from_rgb(0x82, 0x50, 0xdf);
    pub const TYPE: Color32 = Color32::from_rgb(0x0e, 0x74, 0x90);
    pub const NUMBER: Color32 = Color32::from_rgb(0xb3, 0x59, 0x00);
    pub const STRING: Color32 = Color32::from_rgb(0x0a, 0x7d, 0x3c);

    // The editor's own colours: CodeMirror's base theme and Chrome's.
    /// The native text selection (the site has no `drawSelection`):
    /// Chrome's focused `::selection`, rgb(178, 210, 237) opaque.
    pub const SELECTION: Color32 = Color32::from_rgb(178, 210, 237);
    /// The caret: `caret-color: black` in CodeMirror's base theme.
    pub const CARET: Color32 = Color32::BLACK;
    /// `.cm-matchingBracket`: #328c8252.
    pub const MATCHING_BRACKET: Color32 = Color32::from_rgba_unmultiplied_const(50, 140, 130, 82);
    /// `.cm-nonmatchingBracket`: #bb555544.
    pub const NONMATCHING_BRACKET: Color32 = Color32::from_rgba_unmultiplied_const(187, 85, 85, 68);
    /// Chrome's find-in-page: every match yellow …
    pub const FIND_MATCH: Color32 = Color32::from_rgb(255, 255, 0);
    /// … the current one orange.
    pub const FIND_ACTIVE: Color32 = Color32::from_rgb(255, 150, 50);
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

const INK: Color32 = Theme::INK;
pub fn dots(p: &Painter, a: Pos2, b: Pos2) {
    dots_in(p, a, b, INK)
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
    dotted_in(p, r, INK)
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
        ui.painter().rect_filled(r, 0., Theme::BLUE_PALE);
    }
    dotted(ui.painter(), r);
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::monospace(12.),
        INK,
    );
    response
}
