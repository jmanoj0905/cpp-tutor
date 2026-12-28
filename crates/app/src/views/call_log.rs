//! The site's `CallLogPanel`: every call as a dotted row indented 16px per
//! depth, ▶/▼ folds (a subtree that returned before the current step folds
//! itself) with "(N calls inside)", future rows at 0.35, the current call yellow,
//! the selection outlined. The current row scrolls into view on each step.
//! Only the rows in view are looked up, so a frame costs the same however
//! many calls the program made.
use crate::{
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    theme::{css_galley, dotted_in, half_leading, Theme as T},
    views::call_tree::State,
};
use eframe::egui::*;
use engine::analysis::calls::{call_label, final_label, is_collapsed, CallTree, NodeState};

/// `.calllog-list`: 12px text on a 1.6 line.
pub const LINE: f32 = 12. * 1.6;
/// A row: the line, `padding: 2px`, a 1px border each side.
pub const ROW_H: f32 = LINE + 2. * 2. + 2.;
/// `.cl-node { margin-bottom: 2px }`.
pub const ROW_GAP: f32 = 2.;
const INDENT: f32 = 16.;
const EM: f32 = 7.2;

/// How the row of a call is filled, and its opacity.
pub fn row_look(state: NodeState) -> (Option<Color32>, f32) {
    match state {
        NodeState::Current => (Some(T::YELLOW), 1.),
        NodeState::Future => (None, 0.35),
        _ => (None, 1.),
    }
}

pub fn show(ui: &mut Ui, tree: &CallTree, step: usize, state: &mut State, rec: &mut SceneRecorder) {
    let area = ui.max_rect();
    rec.node(|| "log".into(), area, NodeStyle::new());
    rec.node(|| "log.list".into(), area, NodeStyle::new());
    let rows = tree.log_rows(step, &state.collapsed);
    let current = tree.current(step).and_then(|id| rows.find(id));
    let follow = state.followed != Some(step);
    state.followed = Some(step);
    let font = FontSpec::mono(12.);
    let ctx = ui.ctx().clone();
    let mut select = None;
    let mut fold = None;
    ScrollArea::both()
        .id_salt("call-log-list")
        .auto_shrink([false, false])
        .show_viewport(ui, |ui, viewport| {
            let pitch = ROW_H + ROW_GAP;
            let content = vec2(area.width(), 24. + rows.len() as f32 * pitch - ROW_GAP);
            let (outer, _) = ui.allocate_exact_size(content, Sense::hover());
            let clip = rec.clip(ui.clip_rect());
            let origin = outer.min + vec2(12., 12.);
            let width = area.width() - 24.;
            if follow {
                if let Some(i) = current {
                    let r = Rect::from_min_size(
                        origin + vec2(0., i as f32 * pitch),
                        vec2(width, ROW_H),
                    );
                    ui.scroll_to_rect(r, None);
                }
            }
            let first = ((viewport.min.y - 12.) / pitch).floor().max(0.) as usize;
            let last =
                (((viewport.max.y - 12.) / pitch).ceil().max(0.) as usize + 1).min(rows.len());
            let p = ui.painter().clone();
            for i in first..last {
                let Some((id, depth)) = rows.get(i) else {
                    break;
                };
                let n = &tree.nodes[id];
                let r =
                    Rect::from_min_size(origin + vec2(0., i as f32 * pitch), vec2(width, ROW_H));
                let st = tree.state(id, step);
                let (fill, opacity) = row_look(st);
                let mut rp = p.clone();
                rp.multiply_opacity(opacity);
                if let Some(fill) = fill {
                    rp.rect_filled(r, 0., fill);
                }
                dotted_in(&rp, r, T::INK);
                rec.node(
                    || format!("log.node[{}]", n.id),
                    r,
                    NodeStyle::new()
                        .fill_if(fill.is_some(), T::YELLOW)
                        .border(Line::dotted(T::INK))
                        .opacity(opacity),
                );
                let row = ui.interact(r, Id::new(("call-log-row", n.id)), Sense::click());
                if row.clicked() {
                    select = Some(n.id)
                }
                if state.selected == Some(n.id) {
                    // `outline: 2px solid var(--blue)` outside the border.
                    let o = r.expand(2.);
                    rp.rect_stroke(o, 0., Stroke::new(2., T::BLUE), StrokeKind::Inside);
                    rec.node(
                        || format!("log.node[{}].outline", n.id),
                        o,
                        NodeStyle::new()
                            .border(Line::solid(2., T::BLUE))
                            .opacity(opacity),
                    );
                }
                let mut x = r.left() + 1. + depth as f32 * INDENT;
                let y = r.top() + 3.;
                let lead = half_leading(&ctx, font, LINE);
                let mut put =
                    |rp: &Painter, id: &str, x: f32, text: &str, color: Color32| -> Rect {
                        let g = css_galley(&ctx, text, font, 0., LINE, color, None);
                        let tr = Rect::from_min_size(
                            pos2(x, y),
                            vec2(text.chars().count() as f32 * EM, LINE),
                        );
                        rp.galley(tr.min + vec2(0., lead), g, color);
                        rec.node(
                            || format!("log.node[{}].{id}", n.id),
                            tr,
                            NodeStyle::new().text(text, font, color).opacity(opacity),
                        );
                        tr
                    };
                let collapsed = is_collapsed(n, step, &state.collapsed);
                if !n.children.is_empty() {
                    let glyph = if collapsed { "▶" } else { "▼" };
                    let fr = put(&rp, "fold", x, glyph, T::INK_SOFT);
                    if ui
                        .interact(fr, Id::new(("call-log-fold", n.id)), Sense::click())
                        .clicked()
                    {
                        fold = Some((n.id, !collapsed));
                        select = None;
                    }
                    x = fr.right() + 6.;
                }
                let label = if st == NodeState::Returned {
                    final_label(n)
                } else {
                    call_label(n)
                };
                let lr = put(&rp, "label", x, &label, T::INK);
                if collapsed {
                    let inside = tree.descendants(id);
                    let count = format!(
                        "({inside} call{} inside)",
                        if inside == 1 { "" } else { "s" }
                    );
                    put(&rp, "count", lr.right() + 6., &count, T::INK_SOFT);
                }
            }
            rec.clip(clip);
        });
    if let Some((id, c)) = fold {
        state.collapsed.insert(id, c);
    } else if let Some(id) = select {
        state.select(id)
    }
}
