use super::{
    code_pane, divider, editor_pane::Editor, files, help, memory_pane, palette, stdout_pane,
    ub_pane, vcr,
};
use crate::{
    keymap::*,
    run::{reads_stdin, RunState},
    state::{AppState, View},
    theme::{button, dots, text, Theme as T},
};
use eframe::egui::*;
use runner::{EnvStatus, Lang};
use std::time::Instant;
fn pane(ui: &mut Ui, r: Rect, id: &str) -> Ui {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(r)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(r.intersect(ui.clip_rect()));
    child
}
fn shortcuts(ctx: &Context, s: &mut AppState) {
    let mut c = ShortcutContext {
        trace: s.trace(),
        editable: ctx.wants_keyboard_input(),
        palette: s.palette.is_some(),
        help: s.help,
        heap: s.panels.heap.is_some(),
        loading: s.run.busy(),
    };
    let mut actions = vec![];
    ctx.input_mut(|i| {
        i.events.retain(|e| {
            let Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers: m,
                ..
            } = e
            else {
                return true;
            };
            let key = match key {
                Key::ArrowLeft => "ArrowLeft",
                Key::ArrowRight => "ArrowRight",
                Key::Escape => "Escape",
                Key::Enter => "Enter",
                Key::Home => "Home",
                Key::End => "End",
                Key::T => "t",
                Key::K => "k",
                Key::Questionmark => "?",
                Key::Slash if m.shift => "?",
                _ => return true,
            };
            let d = KeyDescriptor {
                key,
                meta: m.mac_cmd,
                ctrl: m.ctrl,
                shift: m.shift,
                alt: m.alt,
                repeat: *repeat,
                prevented: false,
            };
            if key == "Enter" && c.loading {
                c.loading = false
            }
            let hit = if c.trace
                && !c.heap
                && !c.help
                && !c.palette
                && m.shift
                && !m.alt
                && !m.ctrl
                && !m.mac_cmd
            {
                match key {
                    "ArrowLeft" => Some(Action::PrevHit),
                    "ArrowRight" => Some(Action::NextHit),
                    _ => None,
                }
            } else {
                None
            };
            if let Some(a) = hit.or_else(|| resolve_shortcut(&d, &c)) {
                actions.push(a);
                false
            } else {
                true
            }
        })
    });
    for a in actions {
        if a == Action::Stop {
            let p = &mut s.panels;
            let closed = match p.view {
                View::Calls | View::Log => p.calls.close_detail(),
                View::Graph => p.graph.selected.take().is_some(),
                View::Shapes => p.shapes.selected.take().is_some(),
                View::Dp => p.dp.selected.take().is_some(),
                _ => false,
            };
            if closed {
                continue;
            }
        }
        s.act(a)
    }
}
pub fn show(ctx: &Context, s: &mut AppState, editor: &mut Editor) {
    shortcuts(ctx, s);
    s.rendered = false;
    CentralPanel::default()
        .frame(Frame::NONE.fill(T::WHITE))
        .show(ctx, |ui| {
            let r = ui.max_rect();
            if s.palette.is_some() || s.help {
                ui.disable();
            }
            toolbar(ui, s, r);
            let mut area = Rect::from_min_max(r.min + vec2(0., 45.), r.max);
            if let Some(status) = s.env.as_ref().filter(|st| **st != EnvStatus::Ready) {
                let msg = format!("{}  {}", status.message(), status.action().unwrap_or(""));
                let bar = Rect::from_min_size(area.min, vec2(area.width(), 45.));
                ui.painter().rect_filled(bar, 0., T::ERROR);
                pane(
                    ui,
                    Rect::from_min_max(bar.min + vec2(14., 5.), bar.max - vec2(100., 2.)),
                    "banner",
                )
                .label(RichText::new(msg).monospace().color(T::RED));
                if button(
                    ui,
                    Rect::from_min_size(bar.right_top() + vec2(-84., 7.), vec2(70., 30.)),
                    "Retry",
                ) {
                    s.retry()
                }
                area.min.y += 45.;
            }
            let (mut left, right) = divider::show(ui, area, s);
            if s.trace() {
                let bar =
                    Rect::from_min_max(pos2(left.left(), left.bottom() - vcr::height(s)), left.max);
                left.max.y = bar.top();
                vcr::show(&mut pane(ui, bar, "vcr"), s)
            } else if reads_stdin(&s.source) {
                left.max.y -= 30.;
                text(
                    ui.painter(),
                    left.left_bottom() + vec2(12., 14.),
                    "stdin is empty when visualizing",
                    11.,
                    T::SOFT,
                );
            }
            code_pane::show(&mut pane(ui, left, "source-pane"), s, editor);
            if let Some(session) = s.run.session().cloned() {
                let step = s.player.index;
                let font = s.settings.font_size.px();
                let error = session.error_at(step);
                let label = session.label();
                let diagnosis_height = (right.height() * 0.32).min(185.);
                let diagnostics = if label.is_some() { 48. } else { 0. }
                    + if error.is_some() {
                        diagnosis_height + 11.
                    } else {
                        0.
                    };
                let output = Rect::from_min_size(
                    right.min + vec2(12., 10.),
                    vec2(
                        right.width() - 24.,
                        stdout_pane::height(s.panels.stdout_fraction, right.height(), diagnostics),
                    ),
                );
                stdout_pane::show(
                    &mut pane(ui, output, "stdout-pane"),
                    session.stdout_at(step),
                    font,
                );
                let mut top = output.bottom() + 8.;
                let grip =
                    Rect::from_center_size(pos2(right.center().x, top), vec2(right.width(), 9.));
                let drag = ui
                    .interact(grip, Id::new("stdout-divider"), Sense::click_and_drag())
                    .on_hover_cursor(CursorIcon::ResizeVertical);
                if drag.double_clicked() {
                    s.panels.stdout_fraction = None;
                } else if drag.dragged() {
                    if let Some(at) = drag.interact_pointer_pos() {
                        s.panels.stdout_fraction =
                            Some((at.y - output.top() - 8.) / right.height());
                    }
                }
                if drag.hovered() || drag.dragged() {
                    ui.painter()
                        .hline(right.x_range(), top, Stroke::new(2., T::BLUE));
                } else {
                    dots(ui.painter(), grip.left_center(), grip.right_center());
                }
                if let Some(label) = label {
                    let rect = Rect::from_min_size(
                        pos2(right.left() + 8., top + 4.),
                        vec2(right.width() - 16., 44.),
                    );
                    pane(ui, rect, "label").label(RichText::new(label).color(T::RED));
                    top = rect.bottom();
                }
                if let Some(error) = error {
                    let rect = Rect::from_min_size(
                        pos2(right.left() + 8., top + 6.),
                        vec2(right.width() - 16., diagnosis_height),
                    );
                    ub_pane::show(&mut pane(ui, rect, "diagnosis"), error);
                    top = rect.bottom() + 5.;
                }
                let strip = Rect::from_min_size(
                    pos2(right.left() + 8., top + 5.),
                    vec2(right.width() - 16., 34.),
                );
                ScrollArea::horizontal().id_salt("views").show(
                    &mut pane(ui, strip, "tabs"),
                    |ui| {
                        ui.horizontal(|ui| {
                            for (view, title) in [
                                (View::Memory, "Memory"),
                                (View::Calls, "Call tree"),
                                (View::Log, "Call log"),
                                (View::Heap, "Heap"),
                                (View::Shapes, "Shapes"),
                                (View::Graph, "Graph"),
                                (View::Dp, "DP"),
                            ] {
                                let (tab, _) = ui.allocate_exact_size(
                                    vec2(title.len() as f32 * 7.5 + 14., 24.),
                                    Sense::hover(),
                                );
                                if view == s.panels.view {
                                    ui.painter().rect_filled(tab, 0., T::YELLOW);
                                }
                                if button(ui, tab, title) {
                                    s.panels.view = view;
                                }
                            }
                        });
                    },
                );
                let rect = Rect::from_min_max(pos2(right.left(), strip.bottom()), right.max);
                let mut body = pane(ui, rect.shrink(9.), "analysis");
                let panels = &mut s.panels;
                match panels.view {
                    View::Memory | View::Heap => {
                        if let Some(frame) = s.frames.show(ctx, &session, step, rect.width(), font)
                        {
                            s.rendered = true;
                            if panels.view == View::Heap {
                                super::heap_tree::show(
                                    &mut body,
                                    &frame.model,
                                    &frame.changes,
                                    None,
                                );
                            } else {
                                let clicked = memory_pane::paint(
                                    &mut pane(ui, rect, "memory"),
                                    &frame.model,
                                    &frame.geometry,
                                    &frame.changes,
                                    &frame.toggles,
                                    font,
                                    |id| {
                                        if panels.ready {
                                            s.chips.label(&session, id)
                                        } else {
                                            None
                                        }
                                    },
                                );
                                if let Some(id) = panels.heap.as_ref() {
                                    if super::heap_tree::popup(
                                        ctx,
                                        &frame.model,
                                        &frame.changes,
                                        id,
                                    ) {
                                        panels.heap = None;
                                    }
                                }
                                if let Some(i) = clicked {
                                    let cell = frame.model.cells.cell(i);
                                    let id = frame.model.cells.get(cell.id);
                                    if frame.toggles.contains_key(&i) {
                                        s.frames.toggle(i);
                                    } else if cell.container_kind.is_some_and(|k| {
                                        frame.model.cells.get(k) == "priority_queue"
                                    }) {
                                        panels.heap = Some(id.to_owned());
                                    } else {
                                        match s.chips.toggle(&session, id, s.automated) {
                                            Ok(true) => {
                                                panels.dp.table = Some(id.to_owned());
                                                panels.dp.selected = None;
                                                panels.view = View::Dp;
                                            }
                                            Ok(false) => {}
                                            Err(e) => {
                                                s.error = Some(format!(
                                                    "Saving table preference failed · {e}"
                                                ))
                                            }
                                        }
                                    }
                                    ctx.request_repaint()
                                }
                            }
                        }
                    }
                    _ if !panels.ready => {
                        body.monospace(if panels.work.as_ref().is_some_and(|w| w.failed) {
                            "Analysis failed"
                        } else {
                            "Updating…"
                        });
                    }
                    view => {
                        s.rendered = true;
                        match view {
                            View::Calls | View::Log => super::call_tree::show(
                                &mut body,
                                &session,
                                step,
                                &mut panels.calls,
                                view == View::Log,
                            ),
                            View::Shapes => super::shape_panel::show(
                                &mut body,
                                &session,
                                step,
                                &mut panels.shapes,
                            ),
                            View::Graph => super::graph_panel::show(
                                &mut body,
                                &session,
                                step,
                                &mut panels.graph,
                            ),
                            View::Dp => super::dp_panel::show(
                                &mut body,
                                &session,
                                step,
                                &mut panels.dp,
                                &s.chips,
                                s.automated,
                            ),
                            _ => unreachable!(),
                        }
                    }
                }
            } else {
                let mut body = pane(ui, right.shrink(20.), "status");
                let msg = match &s.run {
                    RunState::CompileError { message, .. } | RunState::Failed(message) => {
                        Some(message)
                    }
                    _ => s.error.as_ref(),
                };
                if let Some(msg) = msg {
                    body.label(
                        RichText::new(s.run.stage().to_uppercase())
                            .monospace()
                            .color(T::RED),
                    );
                    body.add_space(10.);
                    ScrollArea::both().show(&mut body, |ui| {
                        ui.add(
                            Label::new(RichText::new(msg).monospace().color(T::INK))
                                .extend()
                                .selectable(true),
                        );
                    });
                } else if s.run.busy() {
                    body.label(
                        RichText::new(format!(
                            "{}   {:.1} s",
                            s.run.stage(),
                            s.elapsed.at(Instant::now()).as_secs_f32()
                        ))
                        .monospace()
                        .color(T::BLUE),
                    );
                    body.label("Press Esc to cancel.");
                } else {
                    body.label(RichText::new("EXECUTION").monospace().color(T::SOFT));
                    body.add_space(14.);
                    body.label(
                        RichText::new("Press Cmd + Enter to visualize your program.")
                            .monospace()
                            .color(T::INK),
                    );
                    body.label(
                        "Step through the source to inspect variables, pointers and output.",
                    );
                }
                s.rendered = true;
            }
        });
    if s.help && s.palette.is_none() && help::show(ctx) {
        s.act(Action::CloseHelp)
    }
    if s.palette.is_some() {
        palette::show(ctx, s)
    }
}
fn toolbar(ui: &mut Ui, s: &mut AppState, r: Rect) {
    text(
        ui.painter(),
        r.min + vec2(15., 22.),
        "CPP-TUTOR",
        15.,
        T::INK,
    );
    ui.painter()
        .hline(r.x_range(), r.top() + 44., Stroke::new(1., T::INK));
    let b = |x: f32, w: f32| Rect::from_min_size(r.min + vec2(x, 7.), vec2(w, 30.));
    if s.editable() {
        if button(ui, b(122., 55.), "Open") {
            files::choose(s, false)
        }
        if button(ui, b(185., 55.), "Save") {
            files::choose(s, true)
        }
        if button(
            ui,
            b(248., 53.),
            if s.lang == Lang::Cpp { "C++" } else { "C" },
        ) {
            s.lang = if s.lang == Lang::Cpp {
                Lang::C
            } else {
                Lang::Cpp
            };
            s.run = RunState::Idle;
        }
    } else {
        text(
            ui.painter(),
            r.min + vec2(126., 22.),
            if s.lang == Lang::Cpp { "C++" } else { "C" },
            13.,
            T::SOFT,
        );
    }
    if let Some(name) = s.path.as_ref().and_then(|p| p.file_name()) {
        let clip = Rect::from_min_max(
            r.min + vec2(312., 0.),
            pos2(r.right() - 320., r.top() + 42.),
        );
        text(
            &ui.painter_at(clip),
            clip.left_center(),
            &name.to_string_lossy(),
            12.,
            T::SOFT,
        );
    }
    let w = r.width();
    if button(ui, b(w - 312., 107.), "Commands") {
        s.act(Action::TogglePalette)
    }
    if button(ui, b(w - 197., 34.), "?") {
        s.act(Action::ToggleHelp)
    }
    let label = if s.trace() {
        "STOP"
    } else if s.run.busy() {
        "CANCEL"
    } else {
        "VISUALIZE"
    };
    if button(ui, b(w - 155., 140.), label) {
        if s.editable() {
            s.act(Action::Visualize)
        } else {
            s.act(Action::Stop)
        }
    }
}
