//! The right column in trace mode, in the site's arrangement (`App.tsx`):
//! stdout, its divider, the UB panel on a faulting step, the `Memory |
//! Call Tree | Graph` strip, then the chosen panel. Shapes, DP tables and
//! the priority-queue tree are drawn inside Memory.
use super::{dp_panel::DpAction, memory_pane, shape_panel::ShapeAction, stdout_pane, ub_pane};
use crate::{
    output_rows::{OutputText as _, StepOutput},
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    state::{AppState, Notice, TreeMode, View},
    theme::{css_galley, half_leading, Theme as T},
};
use eframe::egui::*;
use engine::Session;
use layout::{panels as geo, shell, Chip, DpChip};
use memory_pane::MemoryAction;
use std::{sync::Arc, time::Instant};

pub(super) fn pane(ui: &mut Ui, r: Rect, id: &str) -> Ui {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(r)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(r.intersect(ui.clip_rect()));
    child
}

fn er(r: layout::Rect) -> Rect {
    Rect::from_min_max(pos2(r.left, r.top), pos2(r.right, r.bottom))
}

/// A tab: its id, label, whether it is chosen, whether it has a dot, and what
/// pointing at it says.
pub type Tab<'a> = (&'static str, &'a str, bool, bool, &'a str);

/// One tab strip, from `at`, the
/// strip `width` wide. Returns the index of a clicked tab.
pub fn strip(
    ui: &mut Ui,
    rec: &mut SceneRecorder,
    id: &'static str,
    at: Pos2,
    width: f32,
    items: &[Tab],
) -> Option<usize> {
    let r = Rect::from_min_size(at, vec2(width, geo::STRIP_H));
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    crate::theme::dots(
        &p,
        r.left_bottom() - vec2(0., 1.),
        r.right_bottom() - vec2(0., 1.),
    );
    let none = Line::NONE;
    rec.node(
        || id.into(),
        r,
        NodeStyle::new().sides(none, none, Line::dotted(T::ink()), none),
    );
    let pairs: Vec<_> = items.iter().map(|t| (t.1, t.3)).collect();
    let rects = geo::tabs(at.x, at.y, &pairs);
    let font = FontSpec::mono(12.);
    let mut clicked = None;
    for (i, ((tid, label, selected, dot, tip), tr)) in items.iter().zip(rects).enumerate() {
        let tab = er(tr);
        let response = ui
            .interact(tab, Id::new((id, i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(*tip);
        // `:hover` and `[aria-selected]` read ink; the rest ink-soft.
        let color = if *selected || response.hovered() {
            T::ink()
        } else {
            T::ink_soft()
        };
        let g = css_galley(ui.ctx(), label, font, 0., 16., color, None);
        let lead = half_leading(ui.ctx(), font, 16.);
        p.galley(tab.min + vec2(geo::TAB_PAD_X, 4. + lead), g, color);
        let edge = if *selected {
            T::blue()
        } else {
            T::transparent()
        };
        if *selected {
            p.rect_filled(
                Rect::from_min_max(pos2(tab.left(), tab.bottom() - 2.), tab.max),
                0.,
                T::blue(),
            );
        }
        rec.node(
            || (*tid).into(),
            tab,
            NodeStyle::new()
                .sides(Line::NONE, Line::NONE, Line::solid(2., edge), Line::NONE)
                .text(label, font, color),
        );
        if *dot {
            let d = er(geo::tab_dot(tr, label));
            p.circle_filled(d.center(), geo::DOT / 2., T::yellow());
            rec.node(
                || format!("{tid}.dot"),
                d,
                NodeStyle::new().fill(T::yellow()),
            );
        }
        if response.clicked() {
            clicked = Some(i)
        }
    }
    clicked
}

/// Says after the tabs that analyses are still out, or failed. Returns where
/// the strip's used part now ends. Left out where it would leave no room for
/// the legend's button.
fn notice(ui: &mut Ui, rec: &mut SceneRecorder, strip: Rect, tabs_end: f32, what: Notice) -> f32 {
    let (text, color, tip) = match what {
        Notice::Analysing => (
            "Analysing…",
            T::ink_soft(),
            "Looking for linked shapes, graphs and tables. You can step through the program meanwhile.",
        ),
        Notice::Failed => (
            "Analysis failed",
            T::red(),
            "Shapes, graphs and tables are not available for this run.",
        ),
    };
    let font = FontSpec::mono(12.);
    let g = css_galley(ui.ctx(), text, font, 0., 16., color, None);
    // The line box of the tabs' labels.
    let r = Rect::from_min_size(
        pos2(tabs_end + 12., strip.top() + 4.),
        vec2(g.size().x, 16.),
    );
    if r.right() > strip.right() - 8. - super::legend::button_width("?") - 8. {
        return tabs_end;
    }
    ui.interact(r, Id::new("tabs.analysis"), Sense::hover())
        .on_hover_text(tip);
    let lead = half_leading(ui.ctx(), font, 16.);
    ui.painter().galley(r.min + vec2(0., lead), g, color);
    rec.node(
        || "tabs.analysis".into(),
        r,
        NodeStyle::new().text(text, font, color),
    );
    r.right()
}

/// Why the recording ends before the program, in a column `width` wide.
fn limit_text(ctx: &Context, label: &str, width: f32) -> Arc<Galley> {
    let font = FontSpec::mono(12.);
    css_galley(ctx, label, font, 0., 18., T::ink(), Some(width - 24.))
}

/// Stdout, the UB panel, the tabs and the panel below them.
pub fn right_column(
    ui: &mut Ui,
    ctx: &Context,
    s: &mut AppState,
    session: &Arc<Session>,
    right: Rect,
) {
    let step = s.player.index;
    let font = s.settings.font_size.px();
    let diagnosis = session.error_at(step).and_then(ub_pane::diagnose);
    let label = session.label();
    // `.ub-panel { flex: 0 0 auto; max-height: 40% }`.
    let ub_h = diagnosis.as_ref().map(|d| {
        ub_pane::layout(d, right.width(), step)
            .height
            .min(right.height() * 0.4)
    });
    let output = &StepOutput::new(session, step);
    let limit_h = label.map_or(0., |l| limit_text(ctx, l, right.width()).size().y + 12.);
    let fixed = shell::DIVIDER + limit_h + ub_h.unwrap_or(0.);
    let output_h = stdout_pane::region_height(
        ctx,
        output,
        &StepOutput::new(session, session.rows() - 1),
        font,
        right.size(),
        s.settings.output_split,
        fixed,
    );
    let region = Rect::from_min_size(right.min, vec2(right.width(), output_h));
    stdout_pane::show(
        &mut pane(ui, region, "stdout-pane"),
        output,
        font,
        &mut s.output,
        &mut s.scene,
    );
    // `.divider-h` under it: drags the region between 8 % and 60 % of the
    // column; a double click returns it to auto.
    let grip = Rect::from_min_size(region.left_bottom(), vec2(right.width(), shell::DIVIDER));
    // Nothing to size until something prints.
    let (sense, cursor) = if output.is_empty() {
        (Sense::hover(), CursorIcon::Default)
    } else {
        (Sense::click_and_drag(), CursorIcon::ResizeVertical)
    };
    let drag = ui
        .interact(grip, Id::new("stdout-divider"), sense)
        .on_hover_cursor(cursor);
    if drag.double_clicked() {
        s.settings.output_split = None;
    } else if drag.dragged() {
        if let Some(at) = drag.interact_pointer_pos() {
            s.settings.output_split = Some(shell::split_from_pointer(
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
    let mut top = grip.bottom();
    if let Some(label) = label {
        // Not an error: the program may be right, and only long.
        let rect = Rect::from_min_size(pos2(right.left(), top), vec2(right.width(), limit_h));
        ui.painter().rect_filled(rect, 0., T::notice());
        let g = limit_text(ctx, label, right.width());
        ui.painter().galley(rect.min + vec2(12., 6.), g, T::ink());
        s.scene.node(
            || "limit".into(),
            rect,
            NodeStyle::new()
                .fill(T::notice())
                .text(label, FontSpec::mono(12.), T::ink()),
        );
        top = rect.bottom();
    }
    if let (Some(d), Some(h)) = (diagnosis.as_ref(), ub_h) {
        let rect = Rect::from_min_size(pos2(right.left(), top), vec2(right.width(), h));
        ub_pane::show(ui, rect, d, step, &mut s.scene);
        top = rect.bottom();
    }
    // `.panel-tabs`: Memory, Call Tree (with its recursion dot until first
    // opened), and Graph when the program is graph-shaped.
    let tabs = s.panels.tabs();
    let dot = s.panels.tree_dot();
    let items: Vec<_> = tabs
        .iter()
        .map(|v| match v {
            View::Memory => {
                let tip = "The variables of every function that is running, and the heap";
                ("tabs.memory", "Memory", *v == s.panels.view, false, tip)
            }
            View::CallTree => {
                let tip = if dot {
                    "Every call the program makes. The dot: this program calls itself"
                } else {
                    "Every call the program makes"
                };
                ("tabs.calltree", "Call Tree", *v == s.panels.view, dot, tip)
            }
            View::Graph => {
                let tip = "The program's linked nodes, graph or grid as a picture";
                ("tabs.graph", "Graph", *v == s.panels.view, false, tip)
            }
        })
        .collect();
    if let Some(i) = strip(
        ui,
        &mut s.scene,
        "tabs",
        pos2(right.left(), top),
        right.width(),
        &items,
    ) {
        s.panels.open(tabs[i]);
    }
    let labels: Vec<_> = items.iter().map(|t| (t.1, t.3)).collect();
    let mut tabs_end = geo::tabs(right.left(), top, &labels)
        .last()
        .map_or(right.left(), |r| r.right);
    let tab_strip = Rect::from_min_size(pos2(right.left(), top), vec2(right.width(), geo::STRIP_H));
    if let Some(what) = s.panels.notice(Instant::now()) {
        tabs_end = notice(ui, &mut s.scene, tab_strip, tabs_end, what);
    }
    super::legend::button(ui, &mut s.scene, tab_strip, tabs_end);
    top += geo::STRIP_H;
    let view = s.panels.view;
    // `.panel-tabs`' 8px margin, then the panel.
    top += geo::STRIP_GAP;
    // The panels below scroll, and egui snaps a scroll area's content to
    // whole pixels: start them on a whole point so a scene is the same at
    // every scale. The memory canvas then draws `nudge` lower, at the
    // site's exact offset.
    let floor = top.floor();
    let nudge = top - floor;
    let rect = Rect::from_min_max(pos2(right.left(), floor), right.max);
    let waiting = match view {
        // Memory shows without its shapes and tables until they are in.
        View::Memory => false,
        View::CallTree => !s.panels.calls_ready,
        View::Graph => !s.panels.ready,
    };
    match view {
        _ if waiting => {
            let mut body = pane(ui, rect.shrink(9.), "analysis");
            body.monospace(if s.panels.work.as_ref().is_some_and(|w| w.failed) {
                "Analysis failed"
            } else {
                "Updating…"
            });
        }
        View::Memory => memory(ui, ctx, s, session, step, font, rect, nudge),
        View::CallTree => {
            s.rendered = true;
            let mode = s.panels.tree_mode;
            let items = [
                (
                    "tabs.tree",
                    "tree",
                    mode == TreeMode::Tree,
                    false,
                    "Each call under the one that made it",
                ),
                (
                    "tabs.log",
                    "log",
                    mode == TreeMode::Log,
                    false,
                    "The calls as a list, in the order they were made",
                ),
            ];
            if let Some(i) = strip(
                ui,
                &mut s.scene,
                "tabs.mode",
                pos2(right.left(), top),
                right.width(),
                &items,
            ) {
                s.panels.tree_mode = [TreeMode::Tree, TreeMode::Log][i];
            }
            let body = Rect::from_min_max(pos2(right.left(), top + geo::STRIP_H), right.max);
            super::call_tree::show(
                &mut pane(ui, body, "calltree"),
                session,
                step,
                &mut s.panels.calls,
                s.panels.tree_mode == TreeMode::Log,
                &mut s.scene,
            );
        }
        View::Graph => {
            s.rendered = true;
            super::graph_panel::show(
                &mut pane(ui, rect, "graph"),
                session,
                step,
                &mut s.panels.graph,
                &mut s.scene,
            );
        }
    }
    // Under the buttons a view has in the same corner.
    let below = match (view, s.panels.tree_mode) {
        (View::Memory, _) => 0.,
        (View::CallTree, TreeMode::Tree) => geo::STRIP_H + 44.,
        _ => geo::STRIP_H + 8.,
    };
    let corner = Rect::from_min_max(pos2(right.left(), floor + below), right.max);
    super::legend::show(ctx, &mut s.scene, corner, view, s.panels.tree_mode);
}

#[allow(clippy::too_many_arguments)]
fn memory(
    ui: &mut Ui,
    ctx: &Context,
    s: &mut AppState,
    session: &Arc<Session>,
    step: usize,
    font: f32,
    rect: Rect,
    nudge: f32,
) {
    let panels = &mut s.panels;
    // Each tracked table's dp chip, once the analysis is in.
    let dp = if panels.ready {
        session
            .dp()
            .tables
            .keys()
            .filter_map(|id| {
                let on = s.frames.view_state().dp_on.contains(id);
                let chip = if on { DpChip::Demote } else { DpChip::Promote };
                session.dp().drawn.contains(id).then(|| (id.clone(), chip))
            })
            .collect()
    } else {
        Default::default()
    };
    s.frames.set_split(s.settings.heap_split);
    s.frames.set_marks(s.settings.index_marks);
    s.frames.set_internals(s.settings.show_internals);
    s.frames.set_dp(dp);
    s.frames.set_shapes(panels.ready);
    // A shape node is a heap cell at this step: stepping drops the
    // selection (the site drops it when the line changes).
    if panels.shape_step != Some(step) {
        panels.shape_step = Some(step);
        s.frames.select_shape(None);
    }
    let selected = s.frames.view_state().shape_selected.clone();
    let off_text = {
        let mut names: Vec<_> = s
            .frames
            .view_state()
            .shapes_off
            .iter()
            .map(String::as_str)
            .collect();
        names.sort();
        format!("▸ shape view off for {} — restore", names.join(", "))
    };

    let Some((frame, fresh)) = s.frames.show(ctx, session, step, rect.width(), font) else {
        return;
    };
    s.rendered = fresh;
    let steps = selected
        .as_ref()
        .and_then(|sel| {
            frame
                .shapes
                .iter()
                .flat_map(|sh| &sh.nodes)
                .find(|n| &n.id == sel)
        })
        .map(|n| match session.shape_info().first_seen.get(&n.address) {
            Some(at) => format!("allocated at step {}", geo::step_number(*at)),
            None => "allocation step unknown".to_owned(),
        })
        .unwrap_or_default();
    let clicked = memory_pane::paint_with(
        &mut pane(ui, rect, "memory"),
        &frame.model,
        &frame.geometry,
        step,
        nudge,
        &mut s.scene,
        &memory_pane::ShapeView {
            shapes: &frame.shapes,
            changes: Some(&frame.changes),
            selected: selected.as_deref(),
            steps,
            off: off_text,
            dp: &frame.dp,
        },
    );
    if let Some(action) = clicked {
        match action {
            MemoryAction::Chip(i, Chip::CharView(on)) => s.frames.show_chars(i, !on),
            MemoryAction::Chip(i, Chip::Tree(_)) => {
                let cell = frame.model.cells.cell(i);
                let id = frame.model.cells.get(cell.id).to_owned();
                s.frames.toggle_tree(id)
            }
            MemoryAction::Chip(i, Chip::Dp | Chip::Raw) => {
                let cell = frame.model.cells.cell(i);
                let id = frame.model.cells.get(cell.id).to_owned();
                s.frames.toggle_dp(id)
            }
            MemoryAction::CallerPage(page) => s.frames.set_caller_page(page),
            MemoryAction::Caller(id) => s.frames.toggle_caller(id),
            MemoryAction::Address(id) => s.frames.toggle_address(id),
            MemoryAction::Expand(id) => s.frames.expand(&id),
            MemoryAction::Internals(id) => s.frames.toggle_internals(&id),
            MemoryAction::Split(f) => s.settings.heap_split = f,
            MemoryAction::Shape(ShapeAction::Raw(t)) => s.frames.toggle_shape(&t),
            MemoryAction::Shape(ShapeAction::Select(id)) => {
                s.frames.select_shape(Some(id));
            }
            MemoryAction::Shape(ShapeAction::Close) => {
                s.frames.select_shape(None);
            }
            MemoryAction::Shape(ShapeAction::Restore) => s.frames.restore_shapes(),
            MemoryAction::Dp(a) => match a {
                DpAction::Heat(id) => s.frames.dp_ui(|u| {
                    if !u.reads.remove(&id) {
                        u.reads.insert(id);
                    }
                }),
                DpAction::Show(id) => s.frames.dp_ui(|u| {
                    if !u.order.remove(&id) {
                        u.order.insert(id);
                    }
                }),
                DpAction::Select(id, c) => s.frames.dp_ui(|u| {
                    u.detail.insert(id, c);
                }),
                DpAction::Close(id) => s.frames.dp_ui(|u| {
                    u.detail.remove(&id);
                }),
                DpAction::Raw(id) => s.frames.toggle_dp(id),
            },
        }
        ctx.request_repaint()
    }
}

/// `overflow: auto` over a box: a scroll area at `rect` whose content is
/// `content` big, painted by the caller at its returned offset (the boxes
/// here paint absolutely, so the scroll area only tracks the offset and
/// draws its bars). The wheel and the bars scroll it; a drag does not, so
/// clicks on what is drawn underneath still land. Zero when it all fits.
pub fn scroll_offset(ui: &mut Ui, rect: Rect, content: Vec2, salt: impl std::hash::Hash) -> Vec2 {
    scroll_offset_to(ui, rect, content, salt, None)
}
/// [`scroll_offset`], moved to `to` this frame when given (a programmatic
/// `scrollIntoView`).
pub fn scroll_offset_to(
    ui: &mut Ui,
    rect: Rect,
    content: Vec2,
    salt: impl std::hash::Hash,
    to: Option<Vec2>,
) -> Vec2 {
    if content.x <= rect.width() + 0.5 && content.y <= rect.height() + 0.5 {
        return Vec2::ZERO;
    }
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    let mut area = ScrollArea::new([
        content.x > rect.width() + 0.5,
        content.y > rect.height() + 0.5,
    ]);
    if let Some(to) = to {
        area = area.scroll_offset(to);
    }
    area.id_salt(salt)
        .auto_shrink([false, false])
        .scroll_source(scroll_area::ScrollSource {
            scroll_bar: true,
            drag: false,
            mouse_wheel: true,
        })
        .show_viewport(&mut child, |ui, _| {
            ui.allocate_exact_size(content, Sense::hover());
        })
        .state
        .offset
}
