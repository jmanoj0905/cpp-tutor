use super::editor_pane::{line_height, Editor};
use crate::{
    run::RunState,
    scene::{FontSpec, Line, NodeStyle},
    settings::LineNumbers,
    state::AppState,
    theme::Theme as T,
};
use eframe::egui::*;
pub fn show(ui: &mut Ui, state: &mut AppState, editor: &mut Editor) {
    let size = state.settings.font_size.px() + 2.;
    let dy = line_height(size);
    let trace = state.trace();
    let lang = state.lang;
    let step = trace.then_some(state.player.index);
    let error = matches!(state.run, RunState::CompileError { .. })
        || state
            .run
            .session()
            .and_then(|session| session.error_at(state.player.index))
            .and_then(engine::ub::diagnose)
            .is_some();
    let line = match &state.run {
        RunState::CompileError { line, .. } => line.map(|l| l as i32),
        RunState::Ready(s) => Some(s.row(state.player.index).line),
        _ => None,
    };
    let follow = editor.last_line != line || editor.last_step != step;
    editor.last_line = line;
    editor.last_step = step;
    if trace && follow {
        super::memory_pane::reveal_active_on_next_paint(ui.ctx())
    }
    let area = ui.available_size();
    state.scene.node(
        || "code".into(),
        ui.max_rect(),
        NodeStyle::new().fill(T::PANEL),
    );
    ScrollArea::both()
        .id_salt(("code", trace))
        .auto_shrink([false, false])
        .show_viewport(ui, |ui, viewport| {
            let o = ui.cursor().min;
            let lines = state.source.bytes().filter(|&b| b == b'\n').count() + 1;
            let gutter = 59.;
            let x = o.x + gutter - 8.;
            let clip = ui.clip_rect();
            crate::theme::dots(ui.painter(), pos2(x, clip.top()), pos2(x, clip.bottom()));
            let outer = state.scene.clip(clip);
            state.scene.node(
                || "code.gutters".into(),
                Rect::from_min_max(pos2(clip.left(), clip.top()), pos2(x, clip.bottom())),
                NodeStyle::new().sides(Line::NONE, Line::dotted(T::INK), Line::NONE, Line::NONE),
            );
            let g = editor.galley(ui, lang, &state.source, size);
            let width = (g.size().x + gutter + 18.).max(area.x);
            let height = (g.size().y + 20.).max(area.y);
            let mut selected = None;
            let row = |i: i32| {
                Rect::from_min_size(o + vec2(0., 8. + dy * (i - 1) as f32), vec2(width, dy))
            };
            let previous = state
                .player
                .index
                .checked_sub(1)
                .and_then(|i| state.run.session().map(|s| s.row(i).line));
            // The site tints the just-executed line green, and the next
            // line only when execution stopped on it with an error.
            let fill = |i: i32| {
                if Some(i) == line && error {
                    Some(T::ERROR_LINE)
                } else if Some(i) == previous && Some(i) != line {
                    Some(T::JUST_EXECUTED)
                } else {
                    None
                }
            };
            if state.scene.recording() {
                // The source text row right of the gutter, as the galley
                // (or the editor, with the same margins) draws it.
                for (n, text) in state.source.split('\n').enumerate() {
                    let i = n as i32 + 1;
                    let r = row(i);
                    let r = Rect::from_min_max(pos2(r.left() + gutter, r.top()), r.max);
                    let mut style = NodeStyle::new();
                    style.fill = fill(i);
                    if !text.trim().is_empty() {
                        style = style.text(text, FontSpec::mono(size), T::INK);
                    }
                    state.scene.node(|| format!("code.line[{i}]"), r, style);
                }
            }
            for i in [previous, line].into_iter().flatten().filter(|&l| l > 0) {
                if let Some(color) = fill(i) {
                    ui.painter().rect_filled(row(i), 0., color);
                }
            }
            if let Some(l) = line.filter(|&l| l > 0) {
                let r = row(l);
                if follow {
                    ui.scroll_to_rect(
                        Rect::from_min_size(r.left_top() + vec2(gutter, 0.), vec2(1., dy)),
                        None,
                    );
                }
            }
            let first = (viewport.top() / dy).floor() as usize;
            let last = ((viewport.bottom() / dy).ceil() as usize + 2).min(lines);
            for n in first.max(1)..=last {
                let i = n as i32;
                let r = row(i);
                let bp = state.player.breakpoints.contains(&i);
                if trace {
                    let hit = ui
                        .interact(r, ui.id().with(i), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if hit.clicked() {
                        selected = Some(i)
                    }
                    if Some(i) == line || Some(i) == previous {
                        // `.exec-arrow`: a bold ▶, red on the next line,
                        // green on the just-executed one.
                        let color = if Some(i) == line { T::RED } else { T::GREEN };
                        let font = FontSpec::new(size - 3., 700);
                        let at = ui.painter().text(
                            pos2(o.x + 23., r.center().y),
                            Align2::CENTER_CENTER,
                            "▶",
                            font.id(),
                            color,
                        );
                        state.scene.node(
                            || {
                                if Some(i) == line {
                                    "code.marker.next"
                                } else {
                                    "code.marker.prev"
                                }
                                .into()
                            },
                            at,
                            NodeStyle::new().text("▶", font, color),
                        );
                    }
                    if bp || hit.hovered() {
                        let c = pos2(o.x + 12., r.center().y);
                        let filled = bp && state.player.visited(i);
                        if bp {
                            let style = if filled {
                                NodeStyle::new().fill(T::RED)
                            } else {
                                NodeStyle::new().border(Line::solid(1., T::RED))
                            };
                            state.scene.node(
                                || format!("code.breakpoint[{i}]"),
                                Rect::from_center_size(c, Vec2::splat(8.)),
                                style,
                            );
                        }
                        if filled {
                            ui.painter().circle_filled(c, 4., T::RED);
                        } else {
                            ui.painter().circle_stroke(
                                c,
                                4.,
                                Stroke::new(1., if bp { T::RED } else { T::INK_SOFT }),
                            );
                        }
                    }
                }
                let label = match line {
                    Some(l)
                        if l > 0
                            && trace
                            && i != l
                            && state.settings.line_numbers == LineNumbers::Relative =>
                    {
                        (i - l).abs()
                    }
                    _ => i,
                };
                // The site dims every line number alike, the current one too.
                let font = FontSpec::mono(size);
                let at = ui.painter().text(
                    pos2(o.x + gutter - 13., r.center().y),
                    Align2::RIGHT_CENTER,
                    label.to_string(),
                    font.id(),
                    T::GUTTER,
                );
                if state.scene.recording() {
                    let label = label.to_string();
                    state.scene.node(
                        || format!("code.gutter[{i}]"),
                        at,
                        NodeStyle::new().text(&label, font, T::GUTTER),
                    );
                }
            }
            if let Some(n) = selected {
                state.player.toggle_breakpoint(n)
            }
            if state.editable() {
                let mut layouter =
                    |ui: &Ui, t: &dyn TextBuffer, _: f32| editor.galley(ui, lang, t.as_str(), size);
                let response = ui.add(
                    TextEdit::multiline(&mut state.source)
                        .id(Id::new("source"))
                        .code_editor()
                        .font(FontId::monospace(size))
                        .frame(false)
                        .margin(Margin {
                            left: gutter as i8,
                            top: 8,
                            right: 10,
                            bottom: 8,
                        })
                        .desired_width(f32::INFINITY)
                        .min_size(vec2(width - gutter - 10., height - 16.))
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
                ui.allocate_space(vec2(width, height));
                ui.painter().galley(o + vec2(gutter, 8.), g, T::INK);
            }
            state.scene.clip(outer);
        });
}
