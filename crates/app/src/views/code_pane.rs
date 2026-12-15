//! The code pane as the site's `CodePanel` draws it: CodeMirror's gutters
//! (exec arrows or the error cross, line numbers, fold markers) stuck to
//! the left edge above the text, which scrolls under them; the
//! just-executed tint, the error tint, the breakpoint bars and, while
//! editing, the active line. Geometry is `layout::code`.
use super::editor_pane::Editor;
use crate::{
    run::RunState,
    scene::{FontSpec, Line, NodeStyle},
    settings::LineNumbers,
    state::AppState,
    theme::{css_text, dots, Theme as T},
};
use eframe::egui::*;
use layout::code::{self as geo, Gutter};

/// What the gutter and the line decorations show.
struct Marks {
    trace: bool,
    /// The line about to run (red arrow).
    next: Option<i32>,
    /// The line that just ran (green arrow and tint).
    just: Option<i32>,
    /// A compile error's line, or the line a UB fault stopped on.
    error: Option<i32>,
    /// The editor's cursor line, while editing.
    cursor: Option<i32>,
    relative: bool,
}

impl Marks {
    fn current(&self) -> Option<i32> {
        if self.trace {
            geo::current_line(self.just, self.next)
        } else {
            self.cursor
        }
    }
    /// `.cm-activeLine` (editing) over `.cm-error-line` over
    /// `.cm-just-executed`, as the cascade orders them.
    fn fill(&self, i: i32) -> Option<Color32> {
        if !self.trace && self.cursor == Some(i) {
            Some(T::ACTIVE_LINE)
        } else if self.error == Some(i) {
            Some(T::ERROR_LINE)
        } else if self.trace && self.just == Some(i) {
            Some(T::JUST_EXECUTED)
        } else {
            None
        }
    }
}

/// The 1-based line of char index `at` in `src`.
fn line_of(src: &str, at: usize) -> i32 {
    1 + src.chars().take(at).filter(|&c| c == '\n').count() as i32
}

pub fn show(ui: &mut Ui, state: &mut AppState, editor: &mut Editor) {
    let px = state.settings.font_size.px() + 2.;
    let lh = geo::line_h(px);
    let trace = state.trace();
    let lang = state.lang;
    let step = trace.then_some(state.player.index);
    let index = state.player.index;
    let ub = state
        .run
        .session()
        .and_then(|session| session.error_at(index))
        .and_then(engine::ub::diagnose)
        .is_some();
    let next = match &state.run {
        RunState::Ready(s) => Some(s.row(index).line),
        _ => None,
    };
    let source_id = Id::new("source");
    let cursor = (!trace).then(|| {
        let at = text_edit::TextEditState::load(ui.ctx(), source_id)
            .and_then(|t| t.cursor.char_range())
            .map_or(0, |c| c.primary.index);
        line_of(&state.source, at)
    });
    let marks = Marks {
        trace,
        next: next.filter(|_| trace),
        just: index
            .checked_sub(1)
            .and_then(|i| state.run.session().map(|s| s.row(i).line))
            .filter(|_| trace),
        error: match &state.run {
            RunState::CompileError { line, .. } => line.map(|l| l as i32),
            _ if ub => next,
            _ => None,
        },
        cursor,
        relative: state.settings.line_numbers == LineNumbers::Relative,
    };
    // The site never scrolls the code to the current line (ruling in the
    // Task 8 report); a step change only reveals the active memory frame.
    let line = marks.error.or(marks.next);
    let follow = editor.last_line != line || editor.last_step != step;
    editor.last_line = line;
    editor.last_step = step;
    if trace && follow {
        super::memory_pane::reveal_active_on_next_paint(ui.ctx())
    }
    let pane = ui.max_rect();
    state
        .scene
        .node(|| "code".into(), pane, NodeStyle::new().fill(T::PANEL));
    let lines = state.source.split('\n').count();
    let g = geo::gutter(px, lines);
    let folds = geo::fold_lines(&state.source);
    ScrollArea::both()
        .id_salt(("code", trace))
        .auto_shrink([false, false])
        .show_viewport(ui, |ui, viewport| {
            let o = ui.cursor().min;
            let clip = ui.clip_rect();
            let outer = state.scene.clip(clip);
            let text_x = g.width + geo::LINE_PAD_LEFT;
            let galley = editor.galley(ui, lang, &state.source, px);
            let width = (galley.size().x + text_x + 2.).max(pane.width());
            let height = (lines as f32 * lh + 2. * geo::PAD_Y).max(pane.height());
            let top = |i: i32| geo::line_top(o.y, i, px);
            // The line box right of the gutter (it scrolls sideways under it).
            let row = |i: i32| {
                Rect::from_min_size(pos2(o.x + g.width, top(i)), vec2(width - g.width, lh))
            };
            let first = ((viewport.top() - geo::PAD_Y) / lh).floor().max(0.) as i32 + 1;
            let last =
                (((viewport.bottom() - geo::PAD_Y) / lh).ceil() as i32 + 1).min(lines as i32);

            // Under the text: the line tints.
            for i in first..=last {
                if let Some(c) = marks.fill(i) {
                    ui.painter().rect_filled(row(i), 0., c);
                }
            }

            // The text: the editor while editing, else the read-only galley.
            let text_at = pos2(o.x + text_x, o.y + geo::PAD_Y);
            if state.editable() {
                let mut layouter =
                    |ui: &Ui, t: &dyn TextBuffer, _: f32| editor.galley(ui, lang, t.as_str(), px);
                let size = vec2(width - text_x, height - 2. * geo::PAD_Y);
                let response = ui.put(
                    Rect::from_min_size(text_at, size),
                    TextEdit::multiline(&mut state.source)
                        .id(source_id)
                        .code_editor()
                        .font(FontId::monospace(px))
                        .frame(false)
                        .margin(Margin::ZERO)
                        // CodeMirror starts with the cursor at the top.
                        .cursor_at_end(false)
                        .desired_width(f32::INFINITY)
                        .min_size(size)
                        .layouter(&mut layouter),
                );
                if state.focus && state.palette.is_none() && !state.help {
                    response.request_focus();
                    state.focus = false;
                }
                if response.changed() {
                    state.run = RunState::Idle;
                    state.edited()
                }
            } else {
                ui.allocate_rect(Rect::from_min_size(o, vec2(width, height)), Sense::hover());
                ui.painter().galley(text_at, galley, T::INK);
            }

            // Over the text: breakpoint bars and the dead line's dimming.
            // The site draws breakpoints in edit mode too; only a trace can
            // make one dead (edit mode passes no dead lines).
            let dead = if trace {
                state.player.dead_breakpoint_lines()
            } else {
                Vec::new()
            };
            let bar = |i: i32| Rect::from_min_size(row(i).min, vec2(geo::BAR_W, lh));
            for i in first..=last {
                let p = ui.painter();
                if marks.error == Some(i) {
                    p.rect_filled(bar(i), 0., T::RED);
                } else if state.player.breakpoints.contains(&i) {
                    if dead.contains(&i) {
                        // `opacity: 0.75` over the white pane.
                        p.rect_filled(row(i), 0., T::PANEL.gamma_multiply(0.25));
                        p.rect_filled(bar(i), 0., T::INK_SOFT.gamma_multiply(0.75));
                    } else {
                        p.rect_filled(bar(i), 0., T::RED);
                    }
                }
            }
            if state.scene.recording() {
                for (n, text) in state.source.split('\n').enumerate() {
                    let i = n as i32 + 1;
                    let mut style = NodeStyle::new();
                    style.fill = marks.fill(i);
                    if !text.trim().is_empty() {
                        style = style.text(text, FontSpec::mono(px), T::INK);
                    }
                    let is_dead = dead.contains(&i);
                    if is_dead {
                        style.opacity = 0.75;
                    }
                    state
                        .scene
                        .node(|| format!("code.line[{i}]"), row(i), style);
                    if marks.error == Some(i) {
                        state.scene.node(
                            || format!("code.line[{i}].inset"),
                            bar(i),
                            NodeStyle::new().fill(T::RED),
                        );
                    } else if is_dead {
                        let mut style = NodeStyle::new().fill(T::INK_SOFT);
                        style.opacity = 0.75;
                        state
                            .scene
                            .node(|| format!("code.dead[{i}]"), bar(i), style);
                    } else if state.player.breakpoints.contains(&i) {
                        state.scene.node(
                            || format!("code.breakpoint[{i}]"),
                            bar(i),
                            NodeStyle::new().fill(T::RED),
                        );
                    }
                }
            }

            // The gutter, stuck to the pane's left edge above the text.
            let left = clip.left();
            let strip =
                Rect::from_min_max(pos2(left, clip.top()), pos2(left + g.width, clip.bottom()));
            ui.painter()
                .rect_filled(strip.with_max_x(strip.right() - 1.), 0., T::CODE_BG);
            dots(
                ui.painter(),
                pos2(strip.right() - 1., strip.top()),
                pos2(strip.right() - 1., strip.bottom()),
            );
            state.scene.node(
                || "code.gutters".into(),
                // As tall as the document (CodeMirror's gutters scroll with it).
                Rect::from_min_size(pos2(pane.left(), o.y), vec2(g.width, height)),
                NodeStyle::new().fill(T::CODE_BG).sides(
                    Line::NONE,
                    Line::dotted(T::INK),
                    Line::NONE,
                    Line::NONE,
                ),
            );
            let mut toggled = None;
            for i in first..=last {
                gutter_row(ui, state, &marks, &g, &folds, left, top(i), i, px);
                // In trace mode a click anywhere on a line (or its gutter)
                // toggles a breakpoint there, and never moves the cursor.
                if trace {
                    let hit =
                        Rect::from_min_max(pos2(left, top(i)), pos2(clip.right(), top(i) + lh));
                    if ui
                        .interact(hit, ui.id().with(("line", i)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        toggled = Some(i)
                    }
                }
            }
            if let Some(i) = toggled {
                state.player.toggle_breakpoint(i)
            }
            state.scene.clip(outer);
        });
}

/// One line's gutter cells: the exec marker, the number and the fold
/// marker (drawn only: folding is the editor's).
#[allow(clippy::too_many_arguments)]
fn gutter_row(
    ui: &Ui,
    state: &mut AppState,
    marks: &Marks,
    g: &Gutter,
    folds: &[usize],
    left: f32,
    top: f32,
    i: i32,
    px: f32,
) {
    let lh = geo::line_h(px);
    let p = ui.painter();
    if !marks.trace && marks.cursor == Some(i) {
        // `.cm-activeLineGutter` on every gutter cell of the cursor line.
        p.rect_filled(
            Rect::from_min_size(pos2(left, top), vec2(g.width - 1., lh)),
            0.,
            T::ACTIVE_LINE,
        );
    }
    // The exec gutter: the error cross wins, then the red next-line arrow,
    // then the green just-executed one.
    if marks.error == Some(i) {
        let font = FontSpec::new(px, 700);
        let r = Rect::from_min_size(pos2(left, top), vec2(0.6 * px, 18.));
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            geo::CROSS,
            font.id(),
            T::RED,
        );
        state.scene.node(
            || "code.marker.error".into(),
            r,
            NodeStyle::new().text(geo::CROSS, font, T::RED),
        );
    } else if marks.trace && (marks.next == Some(i) || marks.just == Some(i)) {
        let (id, color) = if marks.next == Some(i) {
            ("code.marker.next", T::RED)
        } else {
            ("code.marker.prev", T::GREEN)
        };
        let font = FontSpec::new(geo::ARROW_PX, 700);
        let (x, y, w, h) = geo::arrow_box(left, top, px);
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            geo::ARROW,
            font.id(),
            color,
        );
        state.scene.node(
            || id.into(),
            r,
            NodeStyle::new().text(geo::ARROW, font, color),
        );
    }
    let (label, current) = geo::line_label(i, marks.current(), marks.relative);
    let (font, color) = if current {
        (FontSpec::new(px, 700), T::INK)
    } else {
        (FontSpec::mono(px), T::GUTTER)
    };
    let cell = Rect::from_min_size(pos2(left + g.exec, top), vec2(g.numbers, lh));
    // Right-aligned inside the padding 0 4px 0 6px.
    let w = label.chars().count() as f32 * 0.6 * px;
    css_text(
        p,
        pos2(cell.right() - 4. - w, top),
        &label,
        font,
        0.,
        lh,
        color,
        None,
    );
    if state.scene.recording() {
        let mut style = NodeStyle::new().text(&label, font, color);
        if !marks.trace && marks.cursor == Some(i) {
            style.fill = Some(T::ACTIVE_LINE)
        }
        state
            .scene
            .node(|| format!("code.gutter[{i}]"), cell, style);
    }
    if folds.binary_search(&(i as usize)).is_ok() {
        let font = FontSpec::mono(px);
        let r = Rect::from_min_size(pos2(cell.right(), top), vec2(g.fold, lh));
        css_text(
            p,
            pos2(r.left() + 1., top),
            geo::FOLD,
            font,
            0.,
            lh,
            T::INK_SOFT,
            None,
        );
        state.scene.node(
            || format!("code.fold[{i}]"),
            r,
            NodeStyle::new().text(geo::FOLD, font, T::INK_SOFT),
        );
    }
}
