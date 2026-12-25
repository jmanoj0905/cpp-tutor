use super::{code_pane, divider, editor_pane::Editor, files, help, palette, vcr};
use crate::{
    keymap::*,
    run::{reads_stdin, RunState},
    scene::{self, FontSpec, Line, NodeStyle, SceneRecorder},
    state::{AppState, FileRequest, View},
    theme::{css_galley, css_text, half_leading, text, Theme as T},
};
use eframe::egui::*;
use layout::shell;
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
fn shortcuts(ctx: &Context, s: &mut AppState, editor: &Editor) {
    // What the focused editor or find bar takes first, as CodeMirror's
    // keymap (and the browser's find bar) does before the window's
    // listener: Esc with a list open or text selected, Shift-Cmd-K
    // (`deleteLine`), and Esc in the find bar (which closes it).
    let source = ctx.memory(|m| m.has_focus(Id::new("source")));
    let find = ctx.memory(|m| m.has_focus(Id::new(super::editor_pane::FIND_ID)));
    let editor_escape =
        source && (editor.model.completion.is_some() || !editor.model.sel.is_empty());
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
                prevented: match key {
                    "Escape" => find || editor_escape,
                    "k" => source && m.shift && m.mac_cmd,
                    _ => false,
                },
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
            // An open inspector takes Esc before Stop does (`useEscape`).
            let closed = match p.view {
                View::CallTree => p.calls.close_detail(),
                View::Graph => p.graph.selected.take().is_some(),
                View::Memory => {
                    let dp = !s.frames.view_state().dp_ui.detail.is_empty();
                    s.frames.dp_ui(|u| u.detail.clear());
                    s.frames.select_shape(None) || dp
                }
            };
            if closed {
                continue;
            }
        }
        s.act(a)
    }
}
pub fn show(ctx: &Context, s: &mut AppState, editor: &mut Editor) {
    shortcuts(ctx, s, editor);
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
                // A download is progress, not an error: there is nothing to retry.
                let waiting = matches!(status, EnvStatus::Downloading { .. });
                let (fill, ink) = if waiting {
                    (T::NOTICE, T::INK)
                } else {
                    (T::ERROR_BG, T::RED)
                };
                let bar = Rect::from_min_size(area.min, vec2(area.width(), 45.));
                ui.painter().rect_filled(bar, 0., fill);
                let mut banner = pane(
                    ui,
                    Rect::from_min_max(bar.min + vec2(14., 5.), bar.max - vec2(100., 2.)),
                    "banner",
                );
                let font = FontSpec::ui_mono(&banner);
                let (msg, kept) = s.scene.keep(msg);
                let shown = banner.label(RichText::new(msg).monospace().color(ink));
                s.scene
                    .node(|| "env".into(), bar, NodeStyle::new().fill(fill));
                s.scene.node(
                    || "env.text".into(),
                    shown.rect,
                    NodeStyle::new().text(kept.as_deref().unwrap_or(""), font, ink),
                );
                if !waiting
                    && scene::button(
                        ui,
                        &mut s.scene,
                        || "env.retry".into(),
                        Rect::from_min_size(bar.right_top() + vec2(-84., 7.), vec2(70., 30.)),
                        "Retry",
                        None,
                    )
                {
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
                super::panels::right_column(ui, ctx, s, &session, right);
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
    let hint = match &s.run {
        RunState::Streaming { stopping: true, .. } => Some("Stopping…".to_owned()),
        RunState::Streaming { .. } if s.player.waiting() => {
            Some("Recording… waiting for a breakpoint".to_owned())
        }
        RunState::Streaming { .. } => Some(format!("Recording… {} steps", s.player.len)),
        _ if busy => Some("Tracing can take up to ~45s for heavy or looping code.".to_owned()),
        _ => None,
    };
    if let Some(hint) = hint.as_deref() {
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
