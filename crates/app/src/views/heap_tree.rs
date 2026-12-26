//! The site's `HeapTreeOverlay`: a priority_queue's backing array as a
//! complete binary tree, in a dotted panel docked 8px from the window's
//! bottom-right with no backdrop (stepping continues while it is open). The
//! head has the queue's name, its min/max badge, the step and a ×; each node
//! is the element's cell (`.heap-node > .cell`), the top one outlined blue
//! with a yellow head. Never sort the children: they are the heap's array.
use super::node_detail::{close_button, CLOSE};
use crate::{
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    theme::{css_galley, dotted_in, half_leading, Theme as T},
};
use eframe::egui::*;
use engine::{
    analysis::heap_tree::heap_trees,
    diff::ChangedSet,
    model::{HeapKind, Kind, VisualMemory},
};
use layout::{heap_tree::layout_heap_tree, panels::step_number};

/// `z-index: 40`.
pub const Z: i32 = 40;
const EM: f32 = 7.2;
/// `line-height: normal` at 12px.
const LINE: f32 = 16.;

/// One node's cell head: name, type tag and value, with their widths.
pub struct NodeParts {
    pub name: String,
    pub ty: Option<String>,
    pub value: String,
}
impl NodeParts {
    fn type_w(&self) -> f32 {
        self.ty
            .as_ref()
            .map_or(0., |t| t.chars().count() as f32 * 6. + 10.)
    }
    /// The border box: `padding: 4px 6px`, 8px between the head's items.
    pub fn size(&self) -> Vec2 {
        let n = self.name.chars().count() as f32 * EM;
        let t = self.type_w();
        let v = self.value.chars().count() as f32 * EM;
        let gaps = 8. * (1 + self.ty.is_some() as usize) as f32;
        vec2(2. + 12. + n + t + v + gaps, 2. + 8. + LINE)
    }
}

fn style(s: NodeStyle<'_>) -> NodeStyle<'_> {
    s.z(Z)
}

fn parts(m: &VisualMemory, i: u32) -> NodeParts {
    let c = m.cells.cell(i);
    NodeParts {
        name: m.cells.get(c.name).to_owned(),
        ty: c
            .ty
            .map(|t| m.cells.get(t).to_owned())
            .filter(|_| !matches!(c.kind, Kind::Array | Kind::Container)),
        value: layout::value_text(m, c).0,
    }
}

/// Paints the popup for the queue whose cell id is `id`. Returns whether it
/// should close: its × was clicked, or the queue is gone from memory.
pub fn popup(
    ui: &mut Ui,
    window: Rect,
    m: &VisualMemory,
    changes: &ChangedSet,
    id: &str,
    step: usize,
    rec: &mut SceneRecorder,
) -> bool {
    let Some((index, heap)) = heap_trees(m)
        .into_iter()
        .find(|(i, _)| m.cells.get(m.cells.cell(*i as u32).id) == id)
    else {
        return true;
    };
    let pq = m.cells.cell(index as u32);
    let nodes: Vec<_> = heap.nodes.iter().map(|n| parts(m, n.cell as u32)).collect();
    let sizes: Vec<_> = nodes.iter().map(|p| (p.size().x, p.size().y)).collect();
    let g = layout_heap_tree(&sizes, 24., 48., 8.);
    let name = m.cells.get(pq.name).to_owned();
    let badge = match pq.heap_kind {
        Some(HeapKind::Min) => "min-heap",
        Some(HeapKind::Max) => "max-heap",
        _ => "heap",
    };
    let step_text = format!("step {}", step_number(step));
    let w = |s: &str| s.chars().count() as f32 * EM;
    let badge_w = w(badge) + 8. + 2.;
    let head_w = w(&name) + 8. + 6. + badge_w + 8. + w(&step_text) + 8. + CLOSE.x;
    // Shrink-to-fit, at most min(90vw, 480) wide and 70vh tall.
    let inner = head_w
        .max(g.width)
        .min((window.width() * 0.9).min(480.) - 22.);
    let head_h = CLOSE.y + 4. + 1.;
    let height = (1. + 8. + head_h + 6. + 4. + g.height + 4. + 8. + 1.).min(window.height() * 0.7);
    let r = Rect::from_min_size(
        window.right_bottom() - vec2(8. + inner + 22., 8. + height),
        vec2(inner + 22., height),
    );
    let mut closed = false;
    Area::new(Id::new("heap-tree"))
        .order(Order::Foreground)
        .fixed_pos(r.min)
        .show(ui.ctx(), |ui| {
            ui.set_clip_rect(r);
            ui.interact(r, Id::new("heap-tree-panel"), Sense::click());
            let p = ui.painter().clone();
            let ctx = ui.ctx().clone();
            p.rect_filled(r, 0., T::PANEL);
            dotted_in(&p, r, T::INK);
            rec.node(
                || "heaptree".into(),
                r,
                style(NodeStyle::new().fill(T::PANEL).border(Line::dotted(T::INK))),
            );
            let x = r.left() + 11.;
            let top = r.top() + 9.;
            let head = Rect::from_min_size(pos2(x, top), vec2(inner, head_h));
            crate::theme::dots(
                &p,
                head.left_bottom() - vec2(0., 1.),
                head.right_bottom() - vec2(0., 1.),
            );
            let none = Line::NONE;
            rec.node(
                || "heaptree.head".into(),
                head,
                style(NodeStyle::new().sides(none, none, Line::dotted(T::INK), none)),
            );
            let mid = top + CLOSE.y / 2.;
            let text = |rec: &mut SceneRecorder,
                        id: &'static str,
                        at: f32,
                        s: &str,
                        font: FontSpec,
                        color: Color32| {
                let tr = Rect::from_min_size(pos2(at, mid - LINE / 2.), vec2(w(s), LINE));
                let gl = css_galley(&ctx, s, font, 0., LINE, color, None);
                p.galley(tr.min + vec2(0., half_leading(&ctx, font, LINE)), gl, color);
                rec.node(|| id.into(), tr, NodeStyle::new().text(s, font, color).z(Z));
                tr
            };
            let t = text(
                rec,
                "heaptree.title",
                x,
                &name,
                FontSpec::new(12., 700),
                T::INK,
            );
            // `.heap-badge`: 6px margin, `padding: 0 4px`, a dotted border.
            let b = Rect::from_min_size(pos2(t.right() + 8. + 6., mid - 9.), vec2(badge_w, 18.));
            dotted_in(&p, b, T::INK);
            let gl = css_galley(&ctx, badge, FontSpec::mono(12.), 0., 16., T::INK_SOFT, None);
            p.galley(
                b.min + vec2(5., 1. + half_leading(&ctx, FontSpec::mono(12.), 16.)),
                gl,
                T::INK_SOFT,
            );
            rec.node(
                || "heaptree.badge".into(),
                b,
                style(NodeStyle::new().border(Line::dotted(T::INK)).text(
                    badge,
                    FontSpec::mono(12.),
                    T::INK_SOFT,
                )),
            );
            text(
                rec,
                "heaptree.step",
                b.right() + 8.,
                &step_text,
                FontSpec::mono(12.),
                T::INK_SOFT,
            );
            let close = Rect::from_min_size(pos2(head.right() - CLOSE.x, top), CLOSE);
            closed = close_button(ui, rec, "heaptree.close".into(), close, Z);
            // `.heap-tree { margin: 0 auto }` inside the 4px-padded scroller.
            let origin = pos2(
                x + ((inner - g.width) / 2.).max(0.),
                head.bottom() + 6. + 4.,
            );
            // Edges first: the nodes (`z-index: 1`) sit over them.
            for (i, [(x1, y1), (x2, y2)]) in g.edges.iter().enumerate() {
                let a = origin + vec2(*x1, *y1);
                let b = origin + vec2(*x2, *y2);
                p.line_segment([a, b], Stroke::new(1., T::BLUE));
                rec.node(
                    || format!("heaptree.edge[{i}]"),
                    Rect::from_two_pos(a, b),
                    style(NodeStyle::new().border(Line::solid(1., T::BLUE))),
                );
            }
            for (i, ((cx, ty), part)) in g.positions.iter().zip(&nodes).enumerate() {
                let size = part.size();
                let nr = Rect::from_min_size(origin + vec2(cx - size.x / 2., *ty), size);
                let cell = heap.nodes[i].cell as u32;
                let edge = if i == 0 { T::BLUE } else { T::INK };
                p.rect_filled(nr, 0., T::PANEL);
                let head_r = Rect::from_min_size(nr.min + vec2(7., 5.), vec2(size.x - 14., LINE));
                if i == 0 {
                    // `.heap-node-top > .cell > .cell-head`.
                    p.rect_filled(head_r, 0., T::YELLOW);
                }
                dotted_in(&p, nr, edge);
                let cid = format!("heaptree/[{i}]");
                rec.node(
                    || cid.clone(),
                    nr,
                    style(NodeStyle::new().fill(T::PANEL).border(Line::dotted(edge))),
                );
                if changes.cells.contains(&cell) || changes.headers.contains(&cell) {
                    // `.cell-changed`'s inset bar (the node's own white
                    // background wins over the wash).
                    let bar = Rect::from_min_size(nr.min, vec2(2., nr.height()));
                    p.rect_filled(bar, 0., T::YELLOW);
                    rec.node(
                        || format!("{cid}.inset"),
                        bar,
                        style(NodeStyle::new().fill(T::YELLOW)),
                    );
                }
                let bold = FontSpec::new(12., 700);
                let put = |rec: &mut SceneRecorder,
                           suffix: &str,
                           at: Pos2,
                           s: &str,
                           font: FontSpec,
                           color: Color32| {
                    let tr = Rect::from_min_size(
                        at,
                        vec2(s.chars().count() as f32 * 0.6 * font.size, LINE),
                    );
                    let gl = css_galley(&ctx, s, font, 0., LINE, color, None);
                    p.galley(tr.min + vec2(0., half_leading(&ctx, font, LINE)), gl, color);
                    rec.node(
                        || format!("{cid}/{suffix}"),
                        tr,
                        NodeStyle::new().text(s, font, color).z(Z),
                    );
                    tr
                };
                let n = put(rec, "label", head_r.min, &part.name, bold, T::INK);
                let mut vx = n.right() + 8.;
                if let Some(ty) = &part.ty {
                    let tr =
                        Rect::from_min_size(pos2(vx, head_r.top() + 0.5), vec2(part.type_w(), 15.));
                    dotted_in(&p, tr, T::INK);
                    let font = FontSpec::mono(10.);
                    let gl = css_galley(&ctx, ty, font, 0., 13., T::INK_SOFT, None);
                    p.galley(
                        tr.min + vec2(5., 1. + half_leading(&ctx, font, 13.)),
                        gl,
                        T::INK_SOFT,
                    );
                    rec.node(
                        || format!("{cid}/type"),
                        tr,
                        style(NodeStyle::new().border(Line::dotted(T::INK)).text(
                            ty,
                            font,
                            T::INK_SOFT,
                        )),
                    );
                    vx = tr.right() + 8.;
                }
                put(
                    rec,
                    "value",
                    pos2(vx, head_r.top()),
                    &part.value,
                    bold,
                    T::INK,
                );
            }
        });
    closed
}
