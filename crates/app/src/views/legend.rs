//! What the colours and lines of the view shown mean: a small button at the
//! end of the tabs opens one table per view. The samples are drawn with the
//! looks the views themselves use.
use super::{call_log, call_tree, connectors, graph_panel, node_detail::close_button};
use crate::{
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    state::{TreeMode, View},
    theme::{css_text, dotted_in, Theme as T},
};
use eframe::egui::*;
use engine::analysis::calls::NodeState;
use graph_panel::NodeCues;
use layout::scene::BorderStyle;

/// How an entry's sample is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Swatch {
    Box {
        fill: Color32,
        stroke: Line,
        opacity: f32,
    },
    /// A value that just changed: tinted, with a bar at its left.
    Changed,
    /// A node of the graph; `ring` is the inner ring of a finished word.
    Circle {
        fill: Color32,
        stroke: Stroke,
        opacity: f32,
        ring: bool,
    },
    Line {
        width: f32,
        color: Color32,
        opacity: f32,
        dashed: bool,
        /// The colour of its tip, when it has one.
        arrow: Option<Color32>,
    },
    Text(&'static str, Color32),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub swatch: Swatch,
    pub text: &'static str,
}
const fn entry(swatch: Swatch, text: &'static str) -> Entry {
    Entry { swatch, text }
}

/// The legend of a view: the Call Tree tab has one for each of its modes.
pub fn table(view: View, mode: TreeMode) -> Vec<Entry> {
    match (view, mode) {
        (View::Memory, _) => memory(),
        (View::CallTree, TreeMode::Tree) => tree(),
        (View::CallTree, TreeMode::Log) => log(),
        (View::Graph, _) => graph(),
    }
}

fn memory() -> Vec<Entry> {
    let arrow = |width, opacity| Swatch::Line {
        width,
        color: T::blue(),
        opacity,
        dashed: false,
        arrow: Some(T::blue()),
    };
    let thin = layout::CONNECTOR_W;
    vec![
        entry(Swatch::Changed, "changed at this step"),
        entry(
            outline(Line::solid(1., T::blue())),
            "the function running now",
        ),
        entry(outline(Line::solid(2., T::blue())), "selected"),
        entry(
            Swatch::Text("i", T::blue()),
            "over an array: where the variable points",
        ),
        entry(arrow(thin, 1.), "from a pointer to what it points to"),
        entry(
            arrow(thin, connectors::INACTIVE),
            "in a function that is waiting",
        ),
        entry(arrow(3., 1.), "from the selected pointer"),
        entry(
            Swatch::Line {
                width: thin,
                color: T::red(),
                opacity: 1.,
                dashed: true,
                arrow: None,
            },
            "leads to no memory the recording knows",
        ),
        entry(
            Swatch::Text("0x…", T::blue()),
            "a valid pointer: the address it holds",
        ),
        entry(
            Swatch::Text("0x0 null", T::ink()),
            "a null pointer: points to nothing",
        ),
        entry(
            Swatch::Text("freed", T::red()),
            "its memory was freed, at the step shown",
        ),
        entry(
            Swatch::Text("not set yet", T::gutter()),
            "not set yet: nothing was stored in it",
        ),
        entry(
            Swatch::Text("one past the end", T::blue()),
            "one past the end of an array: not to be read",
        ),
        entry(
            Swatch::Text("unknown", T::red()),
            "unknown: nothing recorded is at that address",
        ),
    ]
}

fn outline(stroke: Line) -> Swatch {
    Swatch::Box {
        fill: T::panel(),
        stroke,
        opacity: 1.,
    }
}

fn tree() -> Vec<Entry> {
    let call = |state, selected| {
        let l = call_tree::node_look(state, selected, false);
        Swatch::Box {
            fill: l.fill,
            stroke: l.stroke,
            opacity: l.opacity,
        }
    };
    let line = |state| {
        let (width, color, opacity) = call_tree::edge_look(state, false);
        Swatch::Line {
            width,
            color,
            opacity,
            dashed: false,
            arrow: None,
        }
    };
    vec![
        entry(call(NodeState::Current, false), "running now"),
        entry(
            call(NodeState::OnStack, false),
            "waiting for a call it made",
        ),
        entry(call(NodeState::Returned, false), "returned"),
        entry(call(NodeState::Future, false), "not called yet"),
        entry(call(NodeState::Returned, true), "selected"),
        entry(line(NodeState::Current), "the call running now"),
        entry(line(NodeState::Returned), "from a caller down to its call"),
        entry(Swatch::Text("→ 3", T::ink()), "what the call returned"),
        entry(
            Swatch::Text("→ ?", T::ink()),
            "no result known: it threw, or it was not recorded",
        ),
    ]
}

fn log() -> Vec<Entry> {
    let row = |state| {
        let (fill, opacity) = call_log::row_look(state);
        Swatch::Box {
            fill: fill.unwrap_or(T::panel()),
            stroke: Line::dotted(T::ink()),
            opacity,
        }
    };
    vec![
        entry(row(NodeState::Current), "running now"),
        entry(row(NodeState::Returned), "called: waiting or returned"),
        entry(row(NodeState::Future), "not called yet"),
        entry(outline(Line::solid(2., T::blue())), "selected"),
        entry(Swatch::Text("→ 3", T::ink()), "what the call returned"),
        entry(
            Swatch::Text("→ ?", T::ink()),
            "no result known: it threw, or it was not recorded",
        ),
        entry(
            Swatch::Text("(2 …)", T::ink()),
            "calls folded away under this one",
        ),
    ]
}

fn graph() -> Vec<Entry> {
    let node = |cues: NodeCues, ring| {
        let l = graph_panel::node_look(cues);
        Swatch::Circle {
            fill: l.fill,
            stroke: l.ring.unwrap_or(Stroke::new(1., T::ink())),
            opacity: l.opacity,
            ring,
        }
    };
    let edge = |on_path| {
        let l = graph_panel::edge_look(on_path, false);
        Swatch::Line {
            width: l.width,
            color: l.color,
            opacity: 1.,
            dashed: l.dashed,
            arrow: Some(T::ink()),
        }
    };
    let none = NodeCues::default();
    let reached = NodeCues {
        visited: true,
        ..none
    };
    vec![
        entry(
            node(
                NodeCues {
                    current: true,
                    ..none
                },
                false,
            ),
            "current, or just changed",
        ),
        entry(
            node(
                NodeCues {
                    frontier: true,
                    ..none
                },
                false,
            ),
            "waiting in the queue or stack",
        ),
        entry(node(reached, false), "reached"),
        entry(node(none, false), "not reached yet"),
        entry(
            node(
                NodeCues {
                    detached: true,
                    ..none
                },
                false,
            ),
            "no variable leads to it",
        ),
        entry(
            node(
                NodeCues {
                    selected: true,
                    ..reached
                },
                false,
            ),
            "selected",
        ),
        entry(node(reached, true), "a word ends here"),
        entry(edge(false), "an edge, and its direction"),
        entry(edge(true), "between two current nodes"),
        entry(
            {
                let l = graph_panel::edge_look(false, true);
                Swatch::Line {
                    width: l.width,
                    color: l.color,
                    opacity: 1.,
                    dashed: l.dashed,
                    arrow: None,
                }
            },
            "to a node that does not exist",
        ),
        entry(
            Swatch::Text("#2", T::ink()),
            "the order nodes were reached in",
        ),
        entry(
            Swatch::Text("dist 4", T::ink()),
            "the program's own value for a node",
        ),
    ]
}

const FONT: FontSpec = FontSpec::mono(12.);
const CHAR_W: f32 = 7.2;
const ROW_H: f32 = 20.;
const PAD: f32 = 10.;
/// The size of a sample that is not text.
const SAMPLE: Vec2 = vec2(28., 14.);
const CLOSE: f32 = 16.;

fn flag() -> Id {
    Id::new("legend-open")
}
pub fn is_open(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(flag()).unwrap_or(false))
}
pub fn set_open(ctx: &Context, open: bool) {
    ctx.data_mut(|d| d.insert_temp(flag(), open))
}

/// How wide the button is with this label.
pub fn button_width(label: &str) -> f32 {
    label.len() as f32 * CHAR_W + 16.
}

/// The button at the right end of `strip`, whose tabs end at `tabs_end`.
pub fn button(ui: &mut Ui, rec: &mut SceneRecorder, strip: Rect, tabs_end: f32) {
    let room = strip.right() - 8. - tabs_end;
    let label = if room >= button_width("Legend") + 8. {
        "Legend"
    } else {
        "?"
    };
    let r = Rect::from_min_size(
        pos2(strip.right() - 8. - button_width(label), strip.top() + 3.),
        vec2(button_width(label), 20.),
    );
    let open = is_open(ui.ctx());
    let tip = if open {
        "Close the legend"
    } else {
        "What the colours and lines in this view mean"
    };
    let hit = ui
        .interact(r, Id::new("tabs.legend"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip);
    let fill = if open { T::blue_pale() } else { T::panel() };
    let color = if open || hit.hovered() {
        T::ink()
    } else {
        T::ink_soft()
    };
    let p = ui.painter();
    p.rect_filled(r, 0., fill);
    dotted_in(p, r, T::ink());
    css_text(p, r.min + vec2(8., 0.), label, FONT, 0., 20., color, None);
    rec.node(
        || "tabs.legend".into(),
        r,
        NodeStyle::new()
            .fill(fill)
            .border(Line::dotted(T::ink()))
            .text(label, FONT, color),
    );
    if hit.clicked() {
        set_open(ui.ctx(), !open)
    }
}

/// The open legend, over the top right corner of `area`.
pub fn show(ctx: &Context, rec: &mut SceneRecorder, area: Rect, view: View, mode: TreeMode) {
    if !is_open(ctx) {
        return;
    }
    let rows = table(view, mode);
    let longest = rows.iter().map(|e| e.text.chars().count()).max();
    let samples = rows.iter().map(|e| match e.swatch {
        Swatch::Text(t, _) => t.chars().count() as f32 * CHAR_W,
        _ => SAMPLE.x,
    });
    let text_x = PAD + samples.fold(0., f32::max) + 14.;
    let size = vec2(
        text_x + longest.unwrap_or(0) as f32 * CHAR_W + PAD + CLOSE,
        rows.len() as f32 * ROW_H + 2. * PAD,
    );
    // Out over the code rather than out of the window.
    let window = ctx.content_rect().shrink(8.);
    let at = pos2(
        (area.right() - 8. - size.x).max(window.left()),
        area.top().min(window.bottom() - size.y).max(window.top()),
    );
    let r = Rect::from_min_size(at, size);
    Area::new(Id::new("legend"))
        .order(Order::Middle)
        .fixed_pos(at)
        .constrain(false)
        .show(ctx, |ui| {
            // It takes the clicks and the wheel meant for it.
            ui.allocate_rect(r, Sense::click_and_drag());
            let p = ui.painter().clone();
            p.rect_filled(r, 0., T::panel());
            dotted_in(&p, r, T::ink());
            rec.node(
                || "legend".into(),
                r,
                NodeStyle::new()
                    .fill(T::panel())
                    .border(Line::dotted(T::ink())),
            );
            for (i, e) in rows.iter().enumerate() {
                let top = r.min + vec2(PAD, PAD + i as f32 * ROW_H);
                let id = || format!("legend.row[{i}].swatch");
                let s = Rect::from_min_size(top + vec2(0., (ROW_H - SAMPLE.y) / 2.), SAMPLE);
                sample(&p, rec, id, s, e.swatch);
                let t = Rect::from_min_size(
                    pos2(r.left() + text_x, top.y),
                    vec2(e.text.chars().count() as f32 * CHAR_W, ROW_H),
                );
                css_text(&p, t.min, e.text, FONT, 0., ROW_H, T::ink(), None);
                rec.node(
                    || format!("legend.row[{i}].text"),
                    t,
                    NodeStyle::new().text(e.text, FONT, T::ink()),
                );
            }
            let close = Rect::from_min_size(
                pos2(r.right() - CLOSE - 4., r.top() + 4.),
                Vec2::splat(CLOSE),
            );
            if close_button(ui, rec, "legend.close".into(), close, 0) {
                set_open(ctx, false)
            }
        });
}

fn sample(
    p: &Painter,
    rec: &mut SceneRecorder,
    id: impl FnOnce() -> String,
    r: Rect,
    swatch: Swatch,
) {
    let mut p = p.clone();
    match swatch {
        Swatch::Box {
            fill,
            stroke,
            opacity,
        } => {
            p.multiply_opacity(opacity);
            p.rect_filled(r, 0., fill);
            if stroke.style == BorderStyle::Dotted {
                dotted_in(&p, r, stroke.color)
            } else {
                let s = Stroke::new(stroke.width, stroke.color);
                p.rect_stroke(r, 0., s, StrokeKind::Inside);
            }
            let style = NodeStyle::new().fill(fill).border(stroke);
            rec.node(id, r, style.opacity(opacity));
        }
        Swatch::Changed => {
            p.rect_filled(r, 0., T::changed());
            let bar = Rect::from_min_size(r.min, vec2(2., r.height()));
            p.rect_filled(bar, 0., T::yellow());
            rec.node(id, r, NodeStyle::new().fill(T::changed()));
        }
        Swatch::Circle {
            fill,
            stroke,
            opacity,
            ring,
        } => {
            p.multiply_opacity(opacity);
            let c = Rect::from_center_size(r.center(), Vec2::splat(r.height()));
            p.circle_filled(c.center(), c.width() / 2., fill);
            graph_panel::dotted_shape(&p, c, true, stroke.width, stroke.color);
            if ring {
                p.circle_stroke(c.center(), c.width() / 2. - 3., Stroke::new(1., T::ink()));
            }
            let border = Line {
                style: BorderStyle::Dotted,
                width: stroke.width,
                color: stroke.color,
            };
            rec.node(
                id,
                c,
                NodeStyle::new().fill(fill).border(border).opacity(opacity),
            );
        }
        Swatch::Line {
            width,
            color,
            opacity,
            dashed,
            arrow,
        } => {
            p.multiply_opacity(opacity);
            let (a, b) = (r.left_center(), r.right_center());
            let stroke = Stroke::new(width, color);
            if dashed {
                p.extend(Shape::dashed_line(&[a, b], stroke, 4., 3.));
            } else if let Some(tip) = arrow {
                let s = (4. * width).clamp(6., 10.);
                p.line_segment([a, b - vec2(s, 0.)], stroke);
                p.add(Shape::convex_polygon(
                    vec![b, b + vec2(-s, s * 0.45), b + vec2(-s, -s * 0.45)],
                    tip,
                    Stroke::NONE,
                ));
            } else {
                p.line_segment([a, b], stroke);
            }
            let line = if dashed {
                Line::dashed(width, color)
            } else {
                Line::solid(width, color)
            };
            rec.node(id, r, NodeStyle::new().border(line).opacity(opacity));
        }
        Swatch::Text(t, color) => {
            let at = pos2(r.left(), r.center().y - ROW_H / 2.);
            css_text(&p, at, t, FONT, 0., ROW_H, color, None);
            let w = t.chars().count() as f32 * CHAR_W;
            let tr = Rect::from_min_size(at, vec2(w, ROW_H));
            rec.node(id, tr, NodeStyle::new().text(t, FONT, color));
        }
    }
}
