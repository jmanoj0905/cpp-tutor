use super::{
    ask, code_pane, divider, editor_pane::Editor, errors, help, input_pane, palette, start, topbar,
    vcr, window_menu,
};
use crate::{
    keymap::*,
    run::RunState,
    scene::{self, FontSpec, Line, NodeStyle, SceneRecorder},
    state::{AppState, View},
    theme::{css_galley, half_leading, Theme as T},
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
    if window_menu::is_open(ctx)
        && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, eframe::egui::Key::Escape))
    {
        window_menu::close(ctx)
    }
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
        loading: s.run.busy()
            || matches!(
                s.run,
                RunState::Streaming {
                    stopping: false,
                    ..
                }
            ),
    };
    let mut actions = vec![];
    let mut menu = None;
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
            if s.window_menus {
                if let Some(id) = menu_key(*key, m) {
                    if !repeat {
                        menu = Some(id)
                    }
                    return false;
                }
            }
            let (meta, ctrl) = held(m, !s.window_menus);
            let key = match key {
                Key::ArrowLeft => "ArrowLeft",
                Key::ArrowRight => "ArrowRight",
                Key::ArrowUp => "ArrowUp",
                Key::ArrowDown => "ArrowDown",
                Key::Escape => "Escape",
                Key::Enter => "Enter",
                Key::Home => "Home",
                Key::End => "End",
                Key::T => "t",
                Key::E => "e",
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
                meta,
                ctrl,
                shift: m.shift,
                alt: m.alt,
                repeat: *repeat,
                prevented: match key {
                    "Escape" => find || editor_escape,
                    "k" => source && m.shift && meta,
                    _ => false,
                },
            };
            if key == "Enter" && c.loading {
                c.loading = false
            }
            if let Some(a) = resolve_shortcut(&d, &c) {
                actions.push((a, key == "Escape"));
                false
            } else {
                true
            }
        })
    });
    if let Some(id) = menu.filter(|id| crate::menu::enabled(id, s)) {
        window_menu::close(ctx);
        s.menu(id)
    }
    for (a, escape) in actions {
        // Esc takes what is open first; ⌘E means the run.
        if escape && matches!(a, Action::Stop | Action::Dismiss) {
            if super::legend::is_open(ctx) {
                super::legend::set_open(ctx, false);
                continue;
            }
            let p = &mut s.panels;
            // An open inspector takes Esc before the recording does (`useEscape`).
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
    crate::theme::apply(ctx, s.settings.theme);
    if s.ask.is_some() {
        ask::keys(ctx, s)
    } else {
        s.take_paste();
        shortcuts(ctx, s, editor)
    }
    s.show_dialog();
    // It belongs to the run it was opened over.
    if !s.trace() && super::legend::is_open(ctx) {
        super::legend::set_open(ctx, false)
    }
    window_title(ctx, s);
    s.rendered = false;
    CentralPanel::default()
        .frame(Frame::NONE.fill(T::panel()))
        .show(ctx, |ui| {
            let r = ui.max_rect();
            if s.overlay() {
                // Inert under an overlay, but not faded: the overlay's
                // backdrop is the only dimming, as on the site.
                ui.style_mut().visuals.disabled_alpha = 1.;
                ui.disable();
            }
            topbar::show(ui, s, r);
            let mut area = Rect::from_min_max(r.min + vec2(0., shell::TOPBAR_H), r.max);
            if let Some(status) = s.env.as_ref().filter(|st| **st != EnvStatus::Ready) {
                let msg = format!("{}  {}", status.message(), status.action().unwrap_or(""));
                // A download is progress, not an error: there is nothing to retry.
                let waiting = matches!(status, EnvStatus::Downloading { .. });
                let (fill, ink) = if waiting {
                    (T::notice(), T::ink())
                } else {
                    (T::error_bg(), T::red())
                };
                let bar = Rect::from_min_size(area.min, vec2(area.width(), 45.));
                ui.painter().rect_filled(bar, 0., fill);
                let get = status.get_docker();
                let mut banner = pane(
                    ui,
                    Rect::from_min_max(
                        bar.min + vec2(14., 5.),
                        bar.max - vec2(if get.is_some() { 204. } else { 100. }, 2.),
                    ),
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
                if let Some(url) = get {
                    let at = Rect::from_min_size(bar.right_top() + vec2(-188., 7.), vec2(96., 30.));
                    let id = || "env.get".into();
                    if scene::button(ui, &mut s.scene, id, at, "Get Docker", None) {
                        ctx.open_url(OpenUrl::new_tab(url))
                    }
                }
                area.min.y += 45.;
            }
            area.min.y += errors::show(ui, s, area);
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
            }
            let input = input_pane::height(s, left.height());
            if input > 0. {
                let bar = Rect::from_min_max(pos2(left.left(), left.bottom() - input), left.max);
                left.max.y = bar.top();
                input_pane::show(&mut pane(ui, bar, "input-pane"), s)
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
                    let shown = body.label(RichText::new(stage).monospace().color(T::blue()));
                    rec.node(
                        id("status.title"),
                        shown.rect,
                        NodeStyle::new().text(kept.as_deref().unwrap_or(""), mono, T::blue()),
                    );
                    let hint = "Press Esc to cancel.";
                    let shown = body.label(hint);
                    rec.node(
                        id("status.hint"),
                        shown.rect,
                        NodeStyle::new().text(hint, FontSpec::ui_body(&body), T::ink()),
                    );
                } else {
                    start::show(&mut pane(ui, right, "start"), s, right)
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
    ask::show(ctx, s);
}
/// What the error banner says: why a run failed, or why something else did
/// not work (a file that would not open, say).
fn error_message(s: &AppState) -> Option<String> {
    // What went wrong last comes first: a file not saved after a failed run.
    s.error.clone().or(match &s.run {
        RunState::Failed(message) => Some(message.clone()),
        _ => None,
    })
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
        T::ink(),
        Some(width - 2. * pad),
    );
    // Line boxes of 19.5 (egui rounds a row to whole pixels).
    let lines = g.rows.len().max(1) as f32;
    let r = Rect::from_min_size(at, vec2(width, lines * 13. * shell::LINE + 2. * pad));
    let p = ui.painter();
    p.rect_filled(r, 0., T::error_bg());
    crate::theme::dotted_in(p, r, T::red());
    let lead = half_leading(ui.ctx(), font, 13. * shell::LINE);
    p.galley(at + vec2(pad, pad + lead), g, T::ink());
    rec.node(
        || "error".into(),
        r,
        NodeStyle::new()
            .fill(T::error_bg())
            .border(Line::dotted(T::red()))
            .text(msg, font, T::ink()),
    );
    r.height()
}

/// The window's title names the program.
fn window_title(ctx: &Context, s: &AppState) {
    let edited = if s.unsaved() { " — edited" } else { "" };
    let title = format!("{}{edited} — cpp-tutor", s.file_name());
    let id = Id::new("window-title");
    if ctx.data(|d| d.get_temp::<String>(id)).as_deref() != Some(title.as_str()) {
        ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
        ctx.data_mut(|d| d.insert_temp(id, title));
    }
}
