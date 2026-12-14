use super::editor_pane::{line_height, Editor};
use crate::{run::RunState, settings::LineNumbers, state::AppState, theme::Theme as T};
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
            if let Some(l) = line.filter(|&l| l > 0) {
                let r = row(l);
                ui.painter()
                    .rect_filled(r, 0., if error { T::ERROR } else { T::LINE });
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
                    let marker = pos2(o.x + 23., r.center().y);
                    if Some(i) == line || Some(i) == previous {
                        let color = if Some(i) == line { T::RED } else { T::GREEN };
                        ui.painter().add(Shape::convex_polygon(
                            vec![
                                marker + vec2(-3., -5.),
                                marker + vec2(4., 0.),
                                marker + vec2(-3., 5.),
                            ],
                            color,
                            Stroke::NONE,
                        ));
                    }
                    if bp || hit.hovered() {
                        let c = pos2(o.x + 12., r.center().y);
                        if bp && state.player.visited(i) {
                            ui.painter().circle_filled(c, 4., T::RED);
                        } else {
                            ui.painter().circle_stroke(
                                c,
                                4.,
                                Stroke::new(1., if bp { T::RED } else { T::SOFT }),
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
                let color = if Some(i) == line {
                    if error {
                        T::RED
                    } else {
                        T::INK
                    }
                } else {
                    T::QUIET
                };
                ui.painter().text(
                    pos2(o.x + gutter - 13., r.center().y),
                    Align2::RIGHT_CENTER,
                    label.to_string(),
                    FontId::monospace(size - 1.),
                    color,
                );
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
        });
}
