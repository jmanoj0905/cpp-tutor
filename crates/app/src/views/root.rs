use super::{
    code_pane, divider, editor_pane::Editor, files, help, memory_pane, palette, stdout_pane,
    ub_pane, vcr,
};
use crate::{
    keymap::*,
    run::{reads_stdin, RunState},
    scene::{self, FontSpec, Line, NodeStyle, SceneRecorder},
    state::{AppState, FileRequest, View},
    theme::{css_galley, css_text, half_leading, text, Theme as T},
};
use eframe::egui::*;
use layout::{shell, Chip, DpChip};
use memory_pane::MemoryAction;
use runner::EnvStatus;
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
                Key::Plus => "+",
                Key::Equals => "=",
                Key::Minus => "-",
                Key::Num0 => "0",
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
    if let Some(request) = s.file_request.take() {
        files::choose(s, request == FileRequest::Save)
    }
    window_title(ctx, s);
    s.rendered = false;
    CentralPanel::default()
        .frame(Frame::NONE.fill(T::PANEL))
        .show(ctx, |ui| {
            let r = ui.max_rect();
            if s.palette.is_some() || s.help {
                // Inert under an overlay, but not faded: the overlay's
                // backdrop is the only dimming, as on the site.
                ui.style_mut().visuals.disabled_alpha = 1.;
                ui.disable();
            }
            toolbar(ui, s, r);
            let mut area = Rect::from_min_max(r.min + vec2(0., shell::TOPBAR_H), r.max);
            if let Some(status) = s.env.as_ref().filter(|st| **st != EnvStatus::Ready) {
                let msg = format!("{}  {}", status.message(), status.action().unwrap_or(""));
                let bar = Rect::from_min_size(area.min, vec2(area.width(), 45.));
                ui.painter().rect_filled(bar, 0., T::ERROR_BG);
                let mut banner = pane(
                    ui,
                    Rect::from_min_max(bar.min + vec2(14., 5.), bar.max - vec2(100., 2.)),
                    "banner",
                );
                let font = FontSpec::ui_mono(&banner);
                let (msg, kept) = s.scene.keep(msg);
                let shown = banner.label(RichText::new(msg).monospace().color(T::RED));
                s.scene
                    .node(|| "env".into(), bar, NodeStyle::new().fill(T::ERROR_BG));
                s.scene.node(
                    || "env.text".into(),
                    shown.rect,
                    NodeStyle::new().text(kept.as_deref().unwrap_or(""), font, T::RED),
                );
                if scene::button(
                    ui,
                    &mut s.scene,
                    || "env.retry".into(),
                    Rect::from_min_size(bar.right_top() + vec2(-84., 7.), vec2(70., 30.)),
                    "Retry",
                    None,
                ) {
                    s.retry()
                }
                area.min.y += 45.;
            }
            if let Some(msg) = error_message(s) {
                area.min.y += error_banner(ui, &mut s.scene, area.min, area.width(), &msg);
            }
            s.scene.node(|| "split".into(), area, NodeStyle::new());
            let (mut left, right) = divider::show(ui, area, s);
            if s.trace() {
                let bar = Rect::from_min_max(
                    pos2(left.left(), left.bottom() - vcr::height(s, left.width())),
                    left.max,
                );
                left.max.y = bar.top();
                vcr::show(&mut pane(ui, bar, "vcr"), s)
            } else if reads_stdin(&s.source) {
                left.max.y -= 30.;
                let hint = "stdin is empty when visualizing";
                let at = text(
                    ui.painter(),
                    left.left_bottom() + vec2(12., 14.),
                    hint,
                    11.,
                    T::INK_SOFT,
                );
                s.scene.node(
                    || "code.stdin".into(),
                    at,
                    NodeStyle::new().text(hint, FontSpec::mono(11.), T::INK_SOFT),
                );
            }
            code_pane::show(&mut pane(ui, left, "source-pane"), s, editor);
            if let Some(session) = s.run.session().cloned() {
                let step = s.player.index;
                let font = s.settings.font_size.px();
                let error = session.error_at(step);
                let label = session.label();
                let diagnosis_height = (right.height() * 0.32).min(185.);
                let output = session.stdout_at(step);
                let fixed = shell::DIVIDER
                    + if label.is_some() { 48. } else { 0. }
                    + if error.is_some() {
                        diagnosis_height + 11.
                    } else {
                        0.
                    };
                let output_h = stdout_pane::height(
                    stdout_pane::content_height(ctx, output, font, right.width()),
                    right.height(),
                    s.panels.stdout_fraction,
                    fixed,
                    s.panels.below,
                );
                let region = Rect::from_min_size(right.min, vec2(right.width(), output_h));
                stdout_pane::show(
                    &mut pane(ui, region, "stdout-pane"),
                    output,
                    font,
                    &mut s.scene,
                );
                // `.divider-h` under it: drags the region between 8 % and
                // 60 % of the column; a double click returns it to auto.
                let grip =
                    Rect::from_min_size(region.left_bottom(), vec2(right.width(), shell::DIVIDER));
                let drag = ui
                    .interact(grip, Id::new("stdout-divider"), Sense::click_and_drag())
                    .on_hover_cursor(CursorIcon::ResizeVertical);
                if drag.double_clicked() {
                    s.panels.stdout_fraction = None;
                } else if drag.dragged() {
                    if let Some(at) = drag.interact_pointer_pos() {
                        s.panels.stdout_fraction = Some(shell::split_from_pointer(
                            at.y,
                            right.top(),
                            right.height(),
                            0.08,
                            0.6,
                        ));
                    }
                }
                s.scene
                    .node(|| "divider.stdout".into(), grip, NodeStyle::new());
                // The panels below scroll, and egui snaps a scroll area's
                // content to whole pixels: start them on a whole point so a
                // scene is the same at every scale (the stdout region keeps
                // its exact, fractional height). The memory canvas then
                // draws `nudge` lower, at the site's exact offset.
                let mut top = grip.bottom().floor();
                let nudge = grip.bottom() - top;
                if let Some(label) = label {
                    let rect = Rect::from_min_size(
                        pos2(right.left() + 8., top + 4.),
                        vec2(right.width() - 16., 44.),
                    );
                    let mut limit = pane(ui, rect, "label");
                    let font = FontSpec::ui_body(&limit);
                    let shown = limit.label(RichText::new(label).color(T::RED));
                    s.scene.node(
                        || "limit".into(),
                        shown.rect,
                        NodeStyle::new().text(label, font, T::RED),
                    );
                    top = rect.bottom();
                }
                if let Some(error) = error {
                    let rect = Rect::from_min_size(
                        pos2(right.left() + 8., top + 6.),
                        vec2(right.width() - 16., diagnosis_height),
                    );
                    ub_pane::show(&mut pane(ui, rect, "diagnosis"), error, &mut s.scene);
                    top = rect.bottom() + 5.;
                }
                // `.panel-tabs`: 27 tall with an 8px bottom margin, so the
                // memory pane starts 35 below the stdout divider (the strip's
                // own look is Task 10's).
                let strip = Rect::from_min_size(
                    pos2(right.left() + 8., top),
                    vec2(right.width() - 16., 27.),
                );
                s.scene.node(|| "tabs".into(), strip, NodeStyle::new());
                ScrollArea::horizontal().id_salt("views").show(
                    &mut pane(ui, strip, "tabs"),
                    |ui| {
                        let viewport = s.scene.clip(ui.clip_rect());
                        ui.horizontal(|ui| {
                            for (view, title, id) in [
                                (View::Memory, "Memory", "tabs.memory"),
                                (View::Calls, "Call tree", "tabs.calltree"),
                                (View::Log, "Call log", "tabs.calllog"),
                                (View::Heap, "Heap", "tabs.heap"),
                                (View::Shapes, "Shapes", "tabs.shapes"),
                                (View::Graph, "Graph", "tabs.graph"),
                                (View::Dp, "DP", "tabs.dp"),
                            ] {
                                let (tab, _) = ui.allocate_exact_size(
                                    vec2(
                                        title.len() as f32
                                            * layout::Metrics::for_font_px(12.).char_w
                                            + 14.,
                                        24.,
                                    ),
                                    Sense::hover(),
                                );
                                let current = view == s.panels.view;
                                if current {
                                    ui.painter().rect_filled(tab, 0., T::YELLOW);
                                }
                                if scene::button(
                                    ui,
                                    &mut s.scene,
                                    || id.into(),
                                    tab,
                                    title,
                                    current.then_some(T::YELLOW),
                                ) {
                                    s.panels.view = view;
                                }
                            }
                        });
                        s.scene.clip(viewport);
                    },
                );
                let rect = Rect::from_min_max(pos2(right.left(), strip.bottom() + 8.), right.max);
                let mut body = pane(ui, rect.shrink(9.), "analysis");
                let panels = &mut s.panels;
                match panels.view {
                    View::Memory | View::Heap => {
                        // Each tracked table's dp chip, once the analysis is in.
                        let dp = if panels.ready {
                            session
                                .dp()
                                .tables
                                .keys()
                                .filter_map(|id| {
                                    let chip = match s.chips.label(&session, id)? {
                                        "dp" => DpChip::Promote,
                                        _ => DpChip::Demote,
                                    };
                                    Some((id.clone(), chip))
                                })
                                .collect()
                        } else {
                            Default::default()
                        };
                        s.frames.set_dp(dp);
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
                                panels.below =
                                    Some(rect.top() - top + frame.geometry.content_size.1);
                                let clicked = memory_pane::paint(
                                    &mut pane(ui, rect, "memory"),
                                    &frame.model,
                                    &frame.geometry,
                                    step,
                                    nudge,
                                    &mut s.scene,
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
                                if let Some(action) = clicked {
                                    match action {
                                        MemoryAction::Chip(i, Chip::CharView(_)) => {
                                            s.frames.toggle(i)
                                        }
                                        MemoryAction::Chip(i, Chip::Tree) => {
                                            let cell = frame.model.cells.cell(i);
                                            panels.heap =
                                                Some(frame.model.cells.get(cell.id).to_owned());
                                        }
                                        MemoryAction::Chip(i, Chip::Dp | Chip::Raw) => {
                                            let cell = frame.model.cells.cell(i);
                                            let id = frame.model.cells.get(cell.id).to_owned();
                                            match s.chips.toggle(&session, &id, s.automated) {
                                                Ok(true) => {
                                                    panels.dp.table = Some(id);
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
                                        MemoryAction::Expand(id) => s.frames.expand(&id),
                                        MemoryAction::Internals(id) => {
                                            s.frames.toggle_internals(&id)
                                        }
                                        MemoryAction::Split(f) => s.frames.set_split(f),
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
                let rec = &mut s.scene;
                let id = |id: &'static str| move || id.to_owned();
                if s.run.busy() {
                    let mut body = pane(ui, right.shrink(20.), "status");
                    let mono = FontSpec::ui_mono(&body);
                    let stage = format!(
                        "{}   {:.1} s",
                        s.run.stage(),
                        s.elapsed.at(Instant::now()).as_secs_f32()
                    );
                    rec.node(id("status"), body.max_rect(), NodeStyle::new());
                    let (stage, kept) = rec.keep(stage);
                    let shown = body.label(RichText::new(stage).monospace().color(T::BLUE));
                    rec.node(
                        id("status.title"),
                        shown.rect,
                        NodeStyle::new().text(kept.as_deref().unwrap_or(""), mono, T::BLUE),
                    );
                    let hint = "Press Esc to cancel.";
                    let shown = body.label(hint);
                    rec.node(
                        id("status.hint"),
                        shown.rect,
                        NodeStyle::new().text(hint, FontSpec::ui_body(&body), T::INK),
                    );
                } else {
                    // `.empty-state`: one centred 12px ink-soft line.
                    let text = "Click Visualize Execution to trace your code.";
                    let font = FontSpec::mono(12.);
                    let g = css_galley(ctx, text, font, 0., 12. * shell::LINE, T::INK_SOFT, None);
                    let at = right.center() - g.size() / 2.;
                    let lead = half_leading(ctx, font, 12. * shell::LINE);
                    ui.painter().galley(at + vec2(0., lead), g, T::INK_SOFT);
                    rec.node(
                        id("empty"),
                        right,
                        NodeStyle::new().text(text, font, T::INK_SOFT),
                    );
                }
                s.rendered = true;
            }
        });
    if s.help && s.palette.is_none() && help::show(ctx, &mut s.scene) {
        s.act(Action::CloseHelp)
    }
    if s.palette.is_some() {
        palette::show(ctx, s)
    }
}
/// The message the site's `.error` banner shows: a compile error, a failed
/// run, or a desktop error (a file that would not open, say).
fn error_message(s: &AppState) -> Option<String> {
    match &s.run {
        RunState::CompileError { message, .. } | RunState::Failed(message) => Some(message.clone()),
        _ => s.error.clone(),
    }
}

/// `pre.error` under the top bar: 13px ink on a pale red wash, a dotted red
/// border, 16px padding, wrapped. Returns its height.
fn error_banner(ui: &mut Ui, rec: &mut SceneRecorder, at: Pos2, width: f32, msg: &str) -> f32 {
    let font = FontSpec::mono(13.);
    let pad = 16. + 1.;
    let g = css_galley(
        ui.ctx(),
        msg.trim_end_matches('\n'),
        font,
        0.,
        13. * shell::LINE,
        T::INK,
        Some(width - 2. * pad),
    );
    // Line boxes of 19.5 (egui rounds a row to whole pixels).
    let lines = g.rows.len().max(1) as f32;
    let r = Rect::from_min_size(at, vec2(width, lines * 13. * shell::LINE + 2. * pad));
    let p = ui.painter();
    p.rect_filled(r, 0., T::ERROR_BG);
    crate::theme::dotted_in(p, r, T::RED);
    let lead = half_leading(ui.ctx(), font, 13. * shell::LINE);
    p.galley(at + vec2(pad, pad + lead), g, T::INK);
    rec.node(
        || "error".into(),
        r,
        NodeStyle::new()
            .fill(T::ERROR_BG)
            .border(Line::dotted(T::RED))
            .text(msg, font, T::INK),
    );
    r.height()
}

/// The window's title names the open file; the site shows none in the page.
fn window_title(ctx: &Context, s: &AppState) {
    let name = s.path.as_ref().and_then(|p| p.file_name());
    let title = match name {
        Some(n) => format!("{} — cpp-tutor", n.to_string_lossy()),
        None => "cpp-tutor".to_owned(),
    };
    let id = Id::new("window-title");
    if ctx.data(|d| d.get_temp::<String>(id)).as_deref() != Some(title.as_str()) {
        ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
        ctx.data_mut(|d| d.insert_temp(id, title));
    }
}

/// The site's top bar: the title, the trace hint while recording, and the
/// Visualize / Stop button. Files, the language and the palette are in the
/// menu bar and the palette (`menu.rs`).
fn toolbar(ui: &mut Ui, s: &mut AppState, r: Rect) {
    let bar = Rect::from_min_size(r.min, vec2(r.width(), shell::TOPBAR_H));
    ui.painter()
        .hline(r.x_range(), bar.bottom() - 0.5, Stroke::new(1., T::INK));
    s.scene.node(
        || "topbar".into(),
        bar,
        NodeStyle::new().fill(T::PANEL).sides(
            Line::NONE,
            Line::NONE,
            Line::solid(1., T::INK),
            Line::NONE,
        ),
    );
    let er = |b: layout::Rect| {
        Rect::from_min_max(pos2(b.left, b.top), pos2(b.right, b.bottom)).translate(r.min.to_vec2())
    };
    let title = "CPP-TUTOR";
    let font = FontSpec::new(13., 500);
    let at = er(shell::title(title));
    css_text(
        ui.painter(),
        at.min,
        title,
        font,
        2.,
        at.height(),
        T::INK,
        None,
    );
    s.scene.node(
        || "topbar.title".into(),
        at,
        NodeStyle::new().text(title, font, T::INK),
    );
    let busy = s.run.busy();
    let label = if s.trace() {
        "STOP".to_owned()
    } else if busy {
        format!("VISUALIZING… {}S", s.elapsed.at(Instant::now()).as_secs())
    } else {
        "VISUALIZE EXECUTION".to_owned()
    };
    let button = er(shell::run_button(r.width(), &label));
    if busy {
        let hint = "Tracing can take up to ~45s for heavy or looping code.";
        let at = er(shell::trace_hint(
            shell::run_button(r.width(), &label),
            hint,
        ));
        let font = FontSpec::mono(12.);
        css_text(
            ui.painter(),
            at.min,
            hint,
            font,
            0.,
            at.height(),
            T::INK_SOFT,
            None,
        );
        s.scene.node(
            || "topbar.hint".into(),
            at,
            NodeStyle::new().text(hint, font, T::INK_SOFT),
        );
    }
    // `.run`: white with a solid ink border; inverted on hover; ink-soft
    // and inert while recording.
    let response = ui
        .interact(
            button,
            Id::new("run"),
            if busy { Sense::hover() } else { Sense::click() },
        )
        .on_hover_cursor(if busy {
            CursorIcon::Default
        } else {
            CursorIcon::PointingHand
        });
    let hover = response.hovered() && !busy;
    let (fill, ink, edge) = if hover {
        (T::INK, T::WHITE, T::INK)
    } else if busy {
        (T::PANEL, T::INK_SOFT, T::INK_SOFT)
    } else {
        (T::PANEL, T::INK, T::INK)
    };
    let p = ui.painter();
    p.rect_filled(button, 0., fill);
    p.rect_stroke(
        button.shrink(0.5),
        0.,
        Stroke::new(1., edge),
        StrokeKind::Middle,
    );
    let font = FontSpec::new(13., 500);
    let g = css_galley(ui.ctx(), &label, font, 1., 17., ink, None);
    p.galley(button.center() - g.size() / 2., g, ink);
    s.scene.node(
        || "topbar.run".into(),
        button,
        NodeStyle::new()
            .fill(fill)
            .border(Line::solid(1., edge))
            .text(&label, font, ink),
    );
    if response.clicked() {
        if s.editable() {
            s.act(Action::Visualize)
        } else {
            s.act(Action::Stop)
        }
    }
}
