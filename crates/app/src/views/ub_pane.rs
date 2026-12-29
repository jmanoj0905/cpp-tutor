//! The site's `UbPanel`: on the faulting step, a white panel above memory
//! with a red left bar, the category, address and step, what happened, why
//! it is undefined, the raw memcheck line and the "execution stopped" note.
use crate::{
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    theme::{css_galley, dotted_in, Theme as T},
};
use eframe::egui::*;
use engine::ub::UbDiagnosis;
use layout::panels::{self, UbLayout, UbText, UB_STOPPED};

/// The diagnosis shown for an error message, if any (`diagnose`).
pub fn diagnose(error: &str) -> Option<UbDiagnosis> {
    engine::ub::diagnose(error)
}

fn texts<'a>(
    d: &'a UbDiagnosis,
    title: &'a str,
    address: Option<&'a str>,
    step: &'a str,
) -> UbText<'a> {
    UbText {
        title,
        address,
        step,
        meaning: &d.meaning,
        why: &d.why,
        detail: &d.detail,
        stopped: UB_STOPPED,
    }
}
fn address(d: &UbDiagnosis) -> Option<String> {
    d.address.as_ref().map(|a| match d.access_size {
        Some(n) => format!("at {a} · {n} bytes"),
        None => format!("at {a}"),
    })
}

/// The panel's layout `width` wide at the step with index `step`.
pub fn layout(d: &UbDiagnosis, width: f32, step: usize) -> UbLayout {
    let title = d.title.to_uppercase();
    let address = address(d);
    let step = format!("step {}", panels::step_number(step));
    panels::ub(width, &texts(d, &title, address.as_deref(), &step))
}

fn er(at: Pos2, r: layout::Rect) -> Rect {
    Rect::from_min_max(pos2(r.left, r.top), pos2(r.right, r.bottom)).translate(at.to_vec2())
}

/// Paints the panel into `rect` (its border box; the content scrolls when
/// `max-height: 40%` cuts it short).
pub fn show(ui: &mut Ui, rect: Rect, d: &UbDiagnosis, step: usize, rec: &mut SceneRecorder) {
    let l = layout(d, rect.width(), step);
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    p.rect_filled(rect, 0., T::panel());
    let red = Line::solid(3., T::red());
    let dot = Line::dotted(T::ink());
    rec.node(
        || "ub".into(),
        rect,
        NodeStyle::new().fill(T::panel()).sides(dot, dot, dot, red),
    );
    // `.ub-panel { overflow: auto }` once `max-height: 40%` cuts it short.
    let scroll = super::panels::scroll_offset(
        ui,
        rect.shrink(1.),
        vec2(rect.width() - 2., l.height - 2.),
        "ub-scroll",
    );
    let at = rect.min - vec2(0., scroll.y);
    let title = d.title.to_uppercase();
    let step_text = format!("step {}", panels::step_number(step));
    let address = address(d);
    let ctx = ui.ctx().clone();
    let inner = p.with_clip_rect(rect.shrink(1.).intersect(p.clip_rect()));
    let text = |rec: &mut SceneRecorder,
                id: &'static str,
                r: Rect,
                s: &str,
                font: FontSpec,
                spacing: f32,
                line: f32,
                color: Color32,
                wrap: bool| {
        let g = css_galley(
            &ctx,
            s,
            font,
            spacing,
            line,
            color,
            wrap.then_some(r.width() + 0.5),
        );
        let lead = crate::theme::half_leading(&ctx, font, line);
        inner.galley(r.min + vec2(0., lead), g, color);
        rec.node(|| id.into(), r, NodeStyle::new().text(s, font, color));
    };
    let bold = FontSpec::new(12., 700);
    text(
        rec,
        "ub.title",
        er(at, l.title),
        &title,
        bold,
        0.48,
        18.,
        T::red(),
        false,
    );
    if let (Some(a), Some(r)) = (address.as_deref(), l.address) {
        text(
            rec,
            "ub.address",
            er(at, r),
            a,
            FontSpec::mono(11.),
            0.,
            16.5,
            T::ink_soft(),
            false,
        );
    }
    text(
        rec,
        "ub.step",
        er(at, l.step),
        &step_text,
        FontSpec::mono(11.),
        0.,
        16.5,
        T::ink_soft(),
        false,
    );
    text(
        rec,
        "ub.meaning",
        er(at, l.meaning),
        &d.meaning,
        FontSpec::mono(12.),
        0.,
        12. * 1.45,
        T::ink(),
        true,
    );
    text(
        rec,
        "ub.why",
        er(at, l.why),
        &d.why,
        FontSpec::mono(12.),
        0.,
        12. * 1.45,
        T::ink_soft(),
        true,
    );
    let detail = er(at, l.detail);
    inner.rect_filled(detail, 0., T::code_bg());
    dotted_in(&inner, detail, T::ink());
    let g = css_galley(
        &ctx,
        &d.detail,
        FontSpec::mono(11.),
        0.,
        16.5,
        T::ink(),
        Some(detail.width() - 18.),
    );
    let lead = crate::theme::half_leading(&ctx, FontSpec::mono(11.), 16.5);
    inner.galley(detail.min + vec2(9., 6. + lead), g, T::ink());
    rec.node(
        || "ub.detail".into(),
        detail,
        NodeStyle::new()
            .fill(T::code_bg())
            .border(Line::dotted(T::ink()))
            .text(&d.detail, FontSpec::mono(11.), T::ink()),
    );
    text(
        rec,
        "ub.stopped",
        er(at, l.stopped),
        UB_STOPPED,
        FontSpec::mono(11.),
        0.,
        11. * 1.45,
        T::ink_soft(),
        true,
    );
    // The border over the content.
    dotted_in(&p, rect.shrink(0.), T::ink());
    p.rect_filled(
        Rect::from_min_size(rect.min, vec2(3., rect.height())),
        0.,
        T::red(),
    );
}
