//! The step controls under the code: the slider, a notice, and the buttons. Pure numbers in CSS pixels (points);
//! JetBrains Mono advances every glyph 0.6 em.
use crate::Rect;

/// `STEP_MARK_LIMIT`: past this many steps the marks blur into a solid
/// line, so none are drawn.
pub const STEP_MARK_LIMIT: usize = 60;
/// The slider thumb's width and height (`::-webkit-slider-thumb`).
pub const THUMB: f32 = 11.;
/// The step buttons, in order.
pub const STEPS: [&str; 6] = ["First", "◂ Back", "Step ▸", "Over", "Out", "Last"];
/// The breakpoint buttons, on a row of their own while breakpoints are set.
pub const BREAKPOINTS: [&str; 3] = ["◂ Breakpoint", "Breakpoint ▸", "Clear"];
/// `.vcr` padding: 8px 12px, plus its 1px dotted top border.
const PAD_X: f32 = 12.;
const PAD_Y: f32 = 8.;
const BORDER: f32 = 1.;
/// `.vcr` and `.timeline` gaps.
const GAP: f32 = 8.;
const TIMELINE_GAP: f32 = 10.;
/// The range input's height.
const SLIDER_H: f32 = 18.;
/// `.counter` and `.bp-dead-notice`: 12px text.
const SMALL: f32 = 12. * 0.6;
/// `.bp-dead-notice`: margin-top 6, padding 4px 8px, line-height 1.5 × 12.
const NOTICE_MARGIN: f32 = 6.;
const NOTICE_PAD: (f32, f32) = (8., 4.);
const NOTICE_LINE: f32 = 18.;
/// A button: 13px text, 5px 10px padding, a 1px border, a 17px line; gaps
/// of 6. The side padding gives way before a row breaks.
const BUTTON_CHAR: f32 = 13. * 0.6;
const BUTTON_PAD: (f32, f32) = (4., 10.);
const BUTTON_H: f32 = 17. + 2. * 5. + 2.;
const BUTTON_GAP: f32 = 6.;

/// `markLeft`: the centre x of `step` of `n` on a track `w` wide at `left`.
/// The thumb's centre only travels `[THUMB / 2, w - THUMB / 2]`.
pub fn mark_x(step: usize, n: usize, left: f32, w: f32) -> f32 {
    let max = n.saturating_sub(1);
    let t = if max == 0 {
        0.
    } else {
        step as f32 / max as f32
    };
    left + THUMB / 2. + (w - THUMB) * t
}

/// One step mark per step (centre x), none for a single step or past
/// [`STEP_MARK_LIMIT`].
pub fn marks(n: usize, left: f32, w: f32) -> Vec<f32> {
    if n <= 1 || n > STEP_MARK_LIMIT {
        return Vec::new();
    }
    (0..n).map(|s| mark_x(s, n, left, w)).collect()
}

/// `.step-mark`: 1 × 7, centred on the track's middle.
pub fn mark(step: usize, n: usize, slider: Rect) -> Rect {
    centred(
        mark_x(step, n, slider.left, slider.right - slider.left),
        mid(slider),
        1.,
        7.,
    )
}

/// `.tick` (a step on a breakpoint line): 2 × 12, centred on the track's
/// middle; `slider` is the track's left and width.
pub fn tick(step: usize, n: usize, left: f32, w: f32) -> Rect {
    centred(mark_x(step, n, left, w), 0., 2., 12.)
}

/// [`tick`] on a slider rect.
pub fn tick_on(step: usize, n: usize, slider: Rect) -> Rect {
    let t = tick(step, n, slider.left, slider.right - slider.left);
    Rect {
        top: t.top + mid(slider),
        bottom: t.bottom + mid(slider),
        ..t
    }
}

/// The thumb: an 11 × 11 square on the current step.
pub fn thumb(step: usize, n: usize, slider: Rect) -> Rect {
    let x = mark_x(step, n, slider.left, slider.right - slider.left);
    centred(x, mid(slider), THUMB, THUMB)
}

/// The step a pointer at `x` scrubs to (the inverse of [`mark_x`], rounded
/// and clamped).
pub fn step_at(x: f32, n: usize, slider: Rect) -> usize {
    let max = n.saturating_sub(1);
    let travel = (slider.right - slider.left - THUMB).max(1.);
    let t = ((x - slider.left - THUMB / 2.) / travel).clamp(0., 1.);
    (t * max as f32).round() as usize
}

fn mid(r: Rect) -> f32 {
    (r.top + r.bottom) / 2.
}

fn centred(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect {
        left: x - w / 2.,
        top: y - h / 2.,
        right: x + w / 2.,
        bottom: y + h / 2.,
    }
}

/// `.counter`: "Step N of M" (`index` is 0-based), "M+" when the program goes
/// on after the last step there is.
pub fn counter_text(index: usize, n: usize, more: bool) -> String {
    format!("Step {} of {n}{}", index + 1, if more { "+" } else { "" })
}

/// `deadLinesMsg`: names the breakpoint lines the trace never reaches.
pub fn notice_text(lines: &[i32]) -> Option<String> {
    match lines {
        [] => None,
        [one] => Some(format!(
            "Breakpoint on line {one} is never reached in this trace."
        )),
        _ => Some(format!(
            "Breakpoints on lines {} are never reached in this trace.",
            lines
                .iter()
                .map(i32::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// Greedy word wrap of monospace `text` at `max` chars a line: the line
/// count the browser's wrapping gives.
fn wrapped_lines(text: &str, max: usize) -> usize {
    let max = max.max(1);
    let mut lines = 1;
    let mut used = 0;
    for word in text.split(' ') {
        let n = word.chars().count();
        if used == 0 {
            used = n;
        } else if used + 1 + n <= max {
            used += 1 + n;
        } else {
            lines += 1;
            used = n;
        }
    }
    lines
}

fn notice_h(width: f32, notice: &str) -> f32 {
    let inner = width - 2. * PAD_X - 2. * NOTICE_PAD.0;
    let per_line = (inner / SMALL + 1e-3).floor() as usize;
    2. * NOTICE_PAD.1 + NOTICE_LINE * wrapped_lines(notice, per_line) as f32
}

/// The bar's parts: the slider and counter on the timeline row, the
/// dead-breakpoint notice, and the button row.
#[derive(Debug, Clone, PartialEq)]
pub struct Vcr {
    pub slider: Rect,
    pub counter: Rect,
    pub notice: Option<Rect>,
    /// [`STEPS`], then [`BREAKPOINTS`] when they are shown.
    pub buttons: Vec<Rect>,
}

/// Centred rows of buttons in `left..left + width`, from `top`. They get
/// narrower to stay on one row, and break onto more when that is not enough.
fn rows(left: f32, top: f32, width: f32, labels: &[&str], out: &mut Vec<Rect>) {
    let avail = width - 2. * PAD_X;
    let text = |l: &str| l.chars().count() as f32 * BUTTON_CHAR;
    let n = labels.len() as f32;
    let bare = labels.iter().map(|l| text(l)).sum::<f32>() + 2. * n + BUTTON_GAP * (n - 1.);
    let pad = ((avail - bare) / (2. * n))
        .floor()
        .clamp(BUTTON_PAD.0, BUTTON_PAD.1);
    let full = |l: &str| text(l) + 2. * pad + 2.;
    let (mut top, mut at) = (top, 0);
    while at < labels.len() {
        let mut used = full(labels[at]);
        let mut end = at + 1;
        while end < labels.len() && used + BUTTON_GAP + full(labels[end]) <= avail + 0.01 {
            used += BUTTON_GAP + full(labels[end]);
            end += 1;
        }
        let mut x = left + PAD_X + ((avail - used) / 2.).max(0.);
        for l in &labels[at..end] {
            let right = x + full(l);
            out.push(Rect {
                left: x,
                top,
                right,
                bottom: top + BUTTON_H,
            });
            x = right + BUTTON_GAP;
        }
        top += BUTTON_H + BUTTON_GAP;
        at = end;
    }
}

/// The bar's height for a column `width` wide.
pub fn height(width: f32, notice: Option<&str>, breakpoints: bool) -> f32 {
    let v = layout(0., 0., width, "", notice, breakpoints);
    v.buttons[STEPS.len() - 1].bottom + PAD_Y
}

/// Lays the bar out in a column `width` wide whose bar starts (its top
/// border) at `top`. `counter` is the counter's text.
pub fn layout(
    left: f32,
    top: f32,
    width: f32,
    counter: &str,
    notice: Option<&str>,
    breakpoints: bool,
) -> Vcr {
    let row = top + BORDER + PAD_Y;
    let cw = counter.chars().count() as f32 * SMALL;
    let right = left + width - PAD_X;
    let counter = Rect {
        left: right - cw,
        top: row,
        right,
        bottom: row + SLIDER_H,
    };
    let slider = Rect {
        left: left + PAD_X,
        top: row,
        right: counter.left - TIMELINE_GAP,
        bottom: row + SLIDER_H,
    };
    let mut y = slider.bottom + GAP;
    let notice = notice.map(|n| {
        let top = y + NOTICE_MARGIN;
        let r = Rect {
            left: left + PAD_X,
            top,
            right,
            bottom: top + notice_h(width, n),
        };
        y = r.bottom + GAP;
        r
    });
    let mut buttons = Vec::with_capacity(STEPS.len() + BREAKPOINTS.len());
    // The step buttons stay at the bottom, where the pointer is, when the
    // breakpoints' own come and go above them.
    let mut above = Vec::new();
    if breakpoints {
        rows(left, y, width, &BREAKPOINTS, &mut above);
        y = above[BREAKPOINTS.len() - 1].bottom + BUTTON_GAP;
    }
    rows(left, y, width, &STEPS, &mut buttons);
    buttons.append(&mut above);
    Vcr {
        slider,
        counter,
        notice,
        buttons,
    }
}

/// Marks and ticks sit on the thumb's travel range (`markLeft`): the
/// thumb's centre only travels `[THUMB / 2, w - THUMB / 2]`.
#[test]
fn ticks_match_site() {
    // stl-node-containers at 1440x900: 17 steps on a track at x 12, 591.38
    // wide; the site draws each 1px mark centred on markLeft.
    let web = [
        17., 53.27, 89.55, 125.81, 162.09, 198.36, 234.63, 270.91, 307.18, 343.45, 379.72, 416.,
        452.27, 488.54, 524.82, 561.09, 597.38,
    ];
    let got = marks(17, 12., 591.38);
    assert_eq!(got.len(), 17);
    for (x, w) in got.iter().zip(web) {
        assert!((x - 0.5 - w).abs() < 0.02, "{x} vs {w}");
    }
    // Past 60 steps the marks blur into a line: none.
    assert!(marks_for(60).len() == 60 && marks_for(61).is_empty());
    assert!(marks(253, 0., 500.).is_empty() && marks(2000, 0., 500.).is_empty());
    assert!(marks(1, 0., 500.).is_empty());
    // Ticks use the same formula at any length: calc(5.5px + (100% - 11px) * s / max).
    for (n, s) in [
        (253, 0),
        (253, 126),
        (253, 252),
        (2000, 0),
        (2000, 1234),
        (2000, 1999),
    ] {
        let w = 598.58;
        let css = 12. + 5.5 + (w - 11.) * s as f32 / (n - 1) as f32;
        assert!((mark_x(s, n, 12., w) - css).abs() < 1e-3, "{n} {s}");
    }
    // stl-vector-bool-breakpoint: 10 steps, a hit on step 5, the 2px tick.
    let t = tick(5, 10, 12., 598.58);
    assert!((t.left - 342.92).abs() < 0.02 && (t.right - t.left - 2.).abs() < 1e-4);
    // A one-step trace keeps the thumb at the start (max 0).
    assert_eq!(mark_x(0, 1, 12., 100.), 17.5);
}

#[cfg(test)]
fn marks_for(n: usize) -> Vec<f32> {
    marks(n, 0., 600.)
}

/// The slider and the counter keep the site's places; the buttons under them
/// are the app's own.
#[test]
fn bar_matches_site() {
    // stl-node-containers at 1440x900: the left column is 719 wide.
    let v = layout(0., 828., 719., "Step 16 of 17", None, false);
    near(v.slider, rect(12., 837., 591.38, 18.));
    near(v.counter, rect(613.38, 837., 93.63, 18.));
}

#[test]
fn the_bar_is_one_row_until_breakpoints_are_set() {
    let v = layout(0., 828., 719., "Step 16 of 17", None, false);
    assert_eq!(height(719., None, false), 72.);
    assert_eq!(v.buttons.len(), 6);
    assert!(v.buttons.iter().all(|b| (b.top, b.bottom) == (863., 892.)));
    // "Step ▸": six characters, 10px a side.
    assert!((v.buttons[2].right - v.buttons[2].left - 68.8).abs() < 0.01);
    let (l, r) = (v.buttons[0].left - 12., 707. - v.buttons[5].right);
    assert!((l - r).abs() < 0.01, "centred: {l} and {r}");
    // The breakpoint buttons come over them, and the bar grows upwards, so
    // none of the six moves.
    assert_eq!(height(719., None, true), 107.);
    let b = layout(0., 828. - 35., 719., "Step 16 of 17", None, true);
    assert_eq!(b.buttons[..6], v.buttons);
    assert_eq!(b.buttons.len(), 9);
    assert!(b.buttons[6..].iter().all(|b| b.top == 828.));
}

#[test]
fn a_dead_breakpoint_is_named_above_the_buttons() {
    let notice = notice_text(&[2]).unwrap();
    assert_eq!(
        notice,
        "Breakpoint on line 2 is never reached in this trace."
    );
    assert_eq!(
        notice_text(&[2, 5]).unwrap(),
        "Breakpoints on lines 2, 5 are never reached in this trace."
    );
    assert_eq!(notice_text(&[]), None);
    let v = layout(0., 788., 719., "Step 9 of 10", Some(&notice), true);
    near(v.notice.unwrap(), rect(12., 829., 695., 26.));
    assert_eq!(v.buttons[6].top, 863.);
    assert_eq!(v.buttons[0].top, 898.);
}

#[test]
fn a_narrow_bar_keeps_every_button_inside() {
    for breakpoints in [false, true] {
        for w in 140..720 {
            let w = w as f32;
            let v = layout(5., 0., w, "Step 16 of 17", None, breakpoints);
            for b in &v.buttons {
                assert!(
                    b.left >= 5. + 11.9 && b.right <= 5. + w - 11.9,
                    "{w}: {b:?}"
                );
            }
            for (k, a) in v.buttons.iter().enumerate() {
                let clear = |b: &Rect| {
                    b.top > a.bottom || a.top > b.bottom || b.left > a.right || a.left > b.right
                };
                assert!(v.buttons[k + 1..].iter().all(clear), "{w}: {a:?}");
            }
        }
    }
    // Half of the narrowest window: all six step buttons still share a row.
    let v = layout(0., 0., 369., "Step 16 of 17", None, true);
    assert_eq!(v.buttons[0].top, v.buttons[5].top);
    assert_eq!(v.buttons[6].top, v.buttons[8].top);
}

#[test]
fn counter_reads_step_k_of_n() {
    assert_eq!(counter_text(0, 17, false), "Step 1 of 17");
    assert_eq!(counter_text(15, 17, false), "Step 16 of 17");
    assert_eq!(counter_text(0, 200_000, true), "Step 1 of 200000+");
}

/// Within the 0.05 the site's rounding to 1/64 px and to 2 decimals leaves.
#[cfg(test)]
fn near(a: crate::Rect, b: crate::Rect) {
    let d = [
        a.left - b.left,
        a.top - b.top,
        a.right - b.right,
        a.bottom - b.bottom,
    ];
    assert!(d.iter().all(|d| d.abs() < 0.05), "{a:?} vs {b:?}");
}

#[cfg(test)]
fn rect(x: f32, y: f32, w: f32, h: f32) -> crate::Rect {
    crate::Rect {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
