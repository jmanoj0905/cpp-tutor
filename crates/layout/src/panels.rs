//! The site's panel chrome as pure geometry (`legacy-web:frontend/src/
//! index.css`): the tab strips (`.tabs`, `.panel-tabs`, `.tab-dot`) and the
//! undefined-behaviour panel (`.ub-panel`). Points, JetBrains Mono at 0.6 em
//! per glyph; rects are relative to the origin the caller passes (or to the
//! panel's top-left).
use crate::{
    memory::{value_lines, wrap_lines},
    Rect,
};

/// `.tabs [role="tab"]`: 12px text, `padding: 4px 12px`, a 2px bottom
/// border; the label's line box is 16 tall.
pub const TAB_H: f32 = 26.;
pub const TAB_PAD_X: f32 = 12.;
/// A strip: its tabs plus the strip's 1px dotted bottom border.
pub const STRIP_H: f32 = 27.;
/// `.panel-tabs { margin-bottom: 8px }`: only the top-level strip.
pub const STRIP_GAP: f32 = 8.;
/// `.tab-dot`: 8px, after the tab's 6px flex gap.
pub const DOT: f32 = 8.;
pub const DOT_GAP: f32 = 6.;
const EM: f32 = 0.6;

/// The number a person knows the step at `index` by, as the player counts:
/// from 1. Every text that names a step goes through here.
pub fn step_number(index: usize) -> usize {
    index + 1
}

/// One tab's width: its label and, when `dot`, the recursion dot.
pub fn tab_width(label: &str, dot: bool) -> f32 {
    label.chars().count() as f32 * EM * 12. + 2. * TAB_PAD_X + if dot { DOT_GAP + DOT } else { 0. }
}

/// The tabs of a strip whose top-left is (`left`, `top`), side by side
/// (`gap: 0`). Each is `(label, dot)`.
pub fn tabs(left: f32, top: f32, items: &[(&str, bool)]) -> Vec<Rect> {
    let mut x = left;
    items
        .iter()
        .map(|(label, dot)| {
            let w = tab_width(label, *dot);
            let r = Rect {
                left: x,
                top,
                right: x + w,
                bottom: top + TAB_H,
            };
            x += w;
            r
        })
        .collect()
}

/// The recursion dot inside a tab: centred on the label's line box, after
/// the label.
pub fn tab_dot(tab: Rect, label: &str) -> Rect {
    let left = tab.left + TAB_PAD_X + label.chars().count() as f32 * EM * 12. + DOT_GAP;
    let top = tab.top + 4. + (16. - DOT) / 2.;
    Rect {
        left,
        top,
        right: left + DOT,
        bottom: top + DOT,
    }
}

/// `UbPanel.tsx`'s closing note, verbatim.
pub const UB_STOPPED: &str = "Execution stopped here. Past this point the program has no defined meaning, so continuing to trace it would show you a fiction.";

/// What the UB panel shows, already uppercased where the site's CSS does.
pub struct UbText<'a> {
    pub title: &'a str,
    pub address: Option<&'a str>,
    pub step: &'a str,
    pub meaning: &'a str,
    pub why: &'a str,
    pub detail: &'a str,
    pub stopped: &'a str,
}

/// The UB panel's parts, relative to its border box's top-left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UbLayout {
    /// The border box's content height (before `max-height: 40%`).
    pub height: f32,
    pub title: Rect,
    pub address: Option<Rect>,
    pub step: Rect,
    pub meaning: Rect,
    pub why: Rect,
    /// `.ub-detail`'s border box.
    pub detail: Rect,
    pub stopped: Rect,
}
/// `.ub-panel`: `padding: 10px 12px`, a dotted border with a 3px solid red
/// left side; `.ub-title` 12px bold with 0.04em letter-spacing; address and
/// step 11px (the step pushed right); paragraphs at line-height 1.45 with
/// 6px below each; `.ub-detail` an 11px `pre` with `padding: 5px 8px` and a
/// dotted border.
pub fn ub(width: f32, t: &UbText) -> UbLayout {
    const LEFT: f32 = 3. + 12.;
    let inner = width - LEFT - 12. - 1.;
    let row = |top: f32, h: f32| Rect {
        left: LEFT,
        top,
        right: LEFT + inner,
        bottom: top + h,
    };
    let lines = |text: &str, px: f32| wrap_lines(text, inner, px).len() as f32;
    let top = 1. + 10.;
    let title_w = t.title.chars().count() as f32 * (EM * 12. + 0.04 * 12.);
    let title = Rect {
        left: LEFT,
        top,
        right: LEFT + title_w,
        bottom: top + 18.,
    };
    // Baseline-aligned 11px text sits a point lower than the 12px title.
    let small = |left: f32, s: &str| Rect {
        left,
        top: top + 1.,
        right: left + s.chars().count() as f32 * EM * 11.,
        bottom: top + 1. + 16.5,
    };
    let address = t.address.map(|a| small(title.right + 8., a));
    let step_w = t.step.chars().count() as f32 * EM * 11.;
    let step = small(LEFT + inner - step_w, t.step);
    let mut y = top + 18. + 6.;
    let para = |y: &mut f32, text: &str, px: f32| {
        let r = row(*y, lines(text, px) * px * 1.45);
        *y = r.bottom + 6.;
        r
    };
    let meaning = para(&mut y, t.meaning, 12.);
    let why = para(&mut y, t.why, 12.);
    // Several lines as they come, and a signature too long for one broken.
    let per = ((inner - 2. * 8. - 2.) / (EM * 11.) + 0.01) as usize;
    let detail_lines: usize = t
        .detail
        .split('\n')
        .map(|l| value_lines(l, per).count())
        .sum();
    let detail = row(y, detail_lines as f32 * 11. * 1.5 + 2. * 5. + 2.);
    y = detail.bottom + 6.;
    let stopped = para(&mut y, t.stopped, 11.);
    UbLayout {
        height: y + 10. + 1.,
        title,
        address,
        step,
        meaning,
        why,
        detail,
        stopped,
    }
}
