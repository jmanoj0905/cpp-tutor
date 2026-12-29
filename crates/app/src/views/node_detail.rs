//! The site's `NodeDetail` (`.ct-detail`), shared by the call tree and the
//! call log: docked 8px from the panel's bottom-right, 180–280 wide, the
//! final label and a ×, one row per argument (click to expand its decoded
//! value), "returns", then the called / returned steps.
use crate::{
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    theme::{css_galley, dotted_in, half_leading, Theme as T},
    views::call_tree::State,
};
use eframe::egui::*;
use engine::{
    analysis::calls::{
        final_label, inspect_variable, readable, settled_entry_step, CallResult, CallTreeNode,
        InspectedCell,
    },
    decode::stl::{pretty_type, write_short_type},
    Session,
};
use layout::{panels::step_number, value_lines};

const EM: f32 = 7.2;
/// `line-height: normal` at 12px.
const LINE: f32 = 16.;
/// The CloseButton: "×" at 12px on a 1.4 line, `padding: 0 6px`, 1px border.
pub const CLOSE: Vec2 = vec2(7.2 + 12. + 2., 12. * 1.4 + 2.);

fn w(s: &str) -> f32 {
    s.chars().count() as f32 * EM
}

/// The CloseButton at `r`; returns whether it was clicked.
pub fn close_button(ui: &mut Ui, rec: &mut SceneRecorder, id: String, r: Rect, z: i32) -> bool {
    let hit = ui
        .interact(r, Id::new(&id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let color = if hit.hovered() {
        T::ink()
    } else {
        T::ink_soft()
    };
    let p = ui.painter();
    p.rect_filled(r, 0., T::panel());
    dotted_in(p, r, T::ink());
    let font = FontSpec::mono(12.);
    let g = css_galley(ui.ctx(), "×", font, 0., r.height(), color, None);
    p.galley(r.center() - g.size() / 2., g, color);
    rec.node(
        || id,
        r,
        NodeStyle::new()
            .fill(T::panel())
            .border(Line::dotted(T::ink()))
            .text("×", font, color)
            .z(z),
    );
    hit.clicked()
}

struct Row {
    key: String,
    value: String,
    arg: bool,
}
impl Row {
    /// The name, marked where the value on its line is not all of it.
    fn head(&self, open: bool) -> String {
        let more = self.arg && (self.value.contains('…') || self.value.starts_with("0x"));
        match (more, open) {
            (false, _) => self.key.clone(),
            (_, false) => format!("▶ {}", self.key),
            (_, true) => format!("▼ {}", self.key),
        }
    }
}

fn inspected_lines(cell: &InspectedCell, depth: usize, out: &mut Vec<String>) {
    let ty = cell
        .ty
        .as_deref()
        .map(|t| {
            let mut short = String::from(" ");
            write_short_type(&mut short, &pretty_type(t));
            short
        })
        .unwrap_or_default();
    // `vector<int> · 3` after the type is only how many.
    let value = match (&cell.ty, cell.value.rsplit_once(" · ")) {
        (Some(_), Some((_, n))) if n == "1" => ", 1 item".to_owned(),
        (Some(_), Some((_, n))) if n.parse::<usize>().is_ok() => format!(", {n} items"),
        _ => format!(" {}", readable(&cell.value)),
    };
    out.push(format!(
        "{}{}{}{}",
        "  ".repeat(depth),
        cell.name,
        ty,
        value
    ));
    for c in &cell.children {
        inspected_lines(c, depth + 1, out)
    }
}

/// `line` in lines of `most` characters, those after the first further in.
fn wrapped(line: &str, most: usize) -> Vec<String> {
    let text = line.trim_start();
    let indent = line.len() - text.len();
    let mut out = Vec::new();
    for part in value_lines(text, most.saturating_sub(indent + 2).max(8)) {
        let more = if out.is_empty() { 0 } else { 2 };
        out.push(format!("{:1$}{part}", "", indent + more));
    }
    out
}

/// Draws the detail inside `area` (the panel). Returns whether it closed.
pub fn show(
    ui: &mut Ui,
    area: Rect,
    s: &Session,
    node: &CallTreeNode,
    state: &mut State,
    rec: &mut SceneRecorder,
) -> bool {
    let title = final_label(node);
    let mut rows: Vec<Row> = node
        .args
        .iter()
        .map(|a| Row {
            key: a.name.clone(),
            value: readable(&a.value),
            arg: true,
        })
        .collect();
    if !node.is_library() {
        rows.push(Row {
            key: "returns".into(),
            value: if node.exit_step.is_none() {
                "not returned yet".into()
            } else {
                match &node.result {
                    CallResult::Void => "nothing".into(),
                    CallResult::Value(v) => v.clone(),
                    CallResult::Unknown => "?".into(),
                }
            },
            arg: false,
        });
    }
    let steps = match node.exit_step {
        Some(e) => format!(
            "called at step {} · {} at step {}",
            step_number(node.enter_step),
            // One that threw did not return.
            if node.result == CallResult::Unknown {
                "left"
            } else {
                "returned"
            },
            step_number(e)
        ),
        None => format!("called at step {}", step_number(node.enter_step)),
    };
    // Expanded arguments: their decoded value as text lines.
    let mut expansions: Vec<Option<Vec<String>>> = Vec::new();
    for r in &rows {
        expansions.push((r.arg && state.expanded.contains(&r.key)).then(|| {
            let at = settled_entry_step(s, node);
            match inspect_variable(s, node, &r.key, at) {
                Some(v) => {
                    let mut lines = vec![format!(
                        "at step {}{}",
                        step_number(v.step),
                        if v.deref { " · dereferenced" } else { "" }
                    )];
                    inspected_lines(&v.cell, 0, &mut lines);
                    lines
                }
                None => vec!["not recoverable".into()],
            }
        }));
    }
    // Shrink-to-fit between `min-width: 180px` and `max-width: 280px`.
    let content = rows
        .iter()
        .map(|r| w(&r.head(false)) + 8. + w(&r.value))
        .chain([w(&title) + 8. + CLOSE.x, w(&steps)])
        .fold(0f32, f32::max);
    let width = (content + 2. * 10. + 2.).clamp(180., 280.);
    let inner = width - 22.;
    // What an argument holds, each line of it broken at the box's edge.
    let within = ((inner - 14.) / EM) as usize;
    for l in expansions.iter_mut().flatten() {
        let whole = std::mem::take(l);
        l.extend(whole.iter().flat_map(|t| wrapped(t, within)));
    }
    let per_line = (inner / EM).floor().max(1.);
    let lines = |t: &str| (t.chars().count() as f32 / per_line).ceil().max(1.);
    let row_h = |r: &Row, e: &Option<Vec<String>>| {
        let one = if w(&r.head(false)) + 8. + w(&r.value) > inner {
            1. + lines(&r.value)
        } else {
            1.
        } * LINE;
        one + e
            .as_ref()
            .map_or(0., |l| 4. + 6. + 12. + l.len() as f32 * LINE + 6.)
    };
    let ctx = ui.ctx().clone();
    let bold = FontSpec::new(12., 700);
    let title_w = inner - 8. - CLOSE.x;
    let heading = css_galley(&ctx, &title, bold, 0., LINE, T::ink(), Some(title_w + 0.5));
    let head = CLOSE.y.max(heading.size().y);
    let body: f32 = rows.iter().zip(&expansions).map(|(r, e)| row_h(r, e)).sum();
    let height = 1. + 8. + head + 4. + 1. + 6. + body + 6. + lines(&steps) * LINE + 8. + 1.;
    let r = Rect::from_min_size(
        area.right_bottom() - vec2(8. + width, 8. + height),
        vec2(width, height),
    );
    // Swallow clicks on the panel so the canvas beneath keeps its selection.
    ui.interact(r, Id::new("ct-detail"), Sense::click());
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    p.rect_filled(r, 0., T::panel());
    dotted_in(&p, r, T::ink());
    rec.node(
        || "detail".into(),
        r,
        NodeStyle::new()
            .fill(T::panel())
            .border(Line::dotted(T::ink())),
    );
    let x = r.left() + 11.;
    let top = r.top() + 9.;
    let text =
        |p: &Painter, at: Pos2, t: &str, font: FontSpec, color: Color32, wrap: Option<f32>| {
            let g = css_galley(&ctx, t, font, 0., LINE, color, wrap);
            p.galley(at + vec2(0., half_leading(&ctx, font, LINE)), g, color);
        };
    let plain = FontSpec::mono(12.);
    let title_h = heading.size().y;
    let tr = Rect::from_min_size(
        pos2(x, top + (head - title_h) / 2.),
        vec2(w(&title).min(title_w), title_h),
    );
    p.galley(
        tr.min + vec2(0., half_leading(&ctx, bold, LINE)),
        heading,
        T::ink(),
    );
    rec.node(
        || "detail.title".into(),
        tr,
        NodeStyle::new().text(&title, bold, T::ink()),
    );
    let close = Rect::from_min_size(pos2(r.right() - 11. - CLOSE.x, top), CLOSE);
    let closed = close_button(ui, rec, "detail.close".into(), close, 0);
    let rule = top + head + 4.;
    crate::theme::dots(&p, pos2(x, rule), pos2(x + inner, rule));
    let mut y = rule + 1. + 6.;
    for (row, e) in rows.iter().zip(&expansions) {
        let h = row_h(row, e);
        let rr = Rect::from_min_size(pos2(x, y), vec2(inner, h));
        let key = row.key.clone();
        rec.node(
            || format!("detail.row[{key}]"),
            Rect::from_min_size(rr.min, vec2(inner, h)),
            NodeStyle::new(),
        );
        let name = row.head(e.is_some());
        let clicked = row.arg
            && ui
                .interact(
                    Rect::from_min_size(rr.min, vec2(inner, LINE)),
                    Id::new(("ct-var", &key)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(if e.is_some() {
                    "Click to close"
                } else {
                    "Click to see all of it, as the call got it"
                })
                .clicked();
        if clicked && !state.expanded.remove(&key) {
            state.expanded.insert(key.clone());
        }
        let kr = Rect::from_min_size(rr.min, vec2(w(&name), LINE));
        text(&p, kr.min, &name, plain, T::ink_soft(), None);
        rec.node(
            || format!("detail.row[{key}].key"),
            kr,
            NodeStyle::new().text(&name, plain, T::ink_soft()),
        );
        let vw = w(&row.value).min(inner - w(&name) - 8.);
        let vr = if w(&name) + 8. + w(&row.value) > inner {
            Rect::from_min_size(pos2(x, y + LINE), vec2(inner, lines(&row.value) * LINE))
        } else {
            Rect::from_min_size(pos2(rr.right() - vw, y), vec2(vw, LINE))
        };
        let g = css_galley(
            &ctx,
            &row.value,
            bold,
            0.,
            LINE,
            T::ink(),
            Some(vr.width() + 0.5),
        );
        p.galley(
            vr.min + vec2(0., half_leading(&ctx, bold, LINE)),
            g,
            T::ink(),
        );
        rec.node(
            || format!("detail.row[{key}].value"),
            vr,
            NodeStyle::new().text(&row.value, bold, T::ink()),
        );
        if let Some(lines) = e {
            let ir = Rect::from_min_max(
                pos2(x, vr.bottom() + 4.),
                pos2(rr.right(), rr.bottom() - 6.),
            );
            p.rect_filled(ir, 0., T::panel());
            dotted_in(&p, ir, T::ink());
            rec.node(
                || format!("detail.row[{key}].expanded"),
                ir,
                NodeStyle::new()
                    .fill(T::panel())
                    .border(Line::dotted(T::ink()))
                    .text(&lines.join(" "), plain, T::ink()),
            );
            for (i, l) in lines.iter().enumerate() {
                let color = if i == 0 { T::ink_soft() } else { T::ink() };
                text(
                    &p,
                    ir.min + vec2(7., 7. + i as f32 * LINE),
                    l,
                    plain,
                    color,
                    None,
                );
            }
        }
        y += h;
    }
    let sr = Rect::from_min_size(pos2(x, y + 6.), vec2(inner, lines(&steps) * LINE));
    text(&p, sr.min, &steps, plain, T::ink_soft(), Some(inner + 0.5));
    rec.node(
        || "detail.steps".into(),
        sr,
        NodeStyle::new().text(&steps, plain, T::ink_soft()),
    );
    // Esc (`useEscape`) is handled with the other shortcuts in `root`.
    closed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_container_says_its_type_once() {
        let items = InspectedCell {
            name: "items".into(),
            ty: Some("vector<int, std::allocator<int> >".into()),
            value: "vector<int> · 3".into(),
            id: String::new(),
            kind: "container".into(),
            children: vec![],
        };
        let mut lines = vec![];
        inspected_lines(&items, 0, &mut lines);
        assert_eq!(lines, ["items vector<int>, 3 items"]);
    }

    #[test]
    fn a_long_line_continues_further_in() {
        assert_eq!(wrapped("  n int 4", 20), ["  n int 4"]);
        assert_eq!(
            wrapped("  items vector<pair<int, int>>", 24),
            ["  items", "    vector<pair<int,", "    int>>"]
        );
    }
}
