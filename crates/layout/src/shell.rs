//! The site's shell geometry, from `legacy-web:frontend/src/index.css`: the
//! top bar (this app's own), the workspace split
//! (`.workspace`, `.left-col`, `.divider`), the stdout region and the help
//! overlay. Pure numbers in CSS pixels (points); JetBrains Mono advances
//! every glyph 0.6 em.
use crate::Rect;

/// `.topbar`: 44 high including its 1px bottom border.
pub const TOPBAR_H: f32 = 44.;
/// `.topbar` horizontal padding.
pub const TOPBAR_PAD_X: f32 = 16.;
/// `.divider` and `.divider-h`: 6px.
pub const DIVIDER: f32 = 6.;
/// CSS `line-height: 1.5` from `:root`.
pub const LINE: f32 = 1.5;
/// `.help-panel` width (its `max-width`, which the table always reaches).
pub const HELP_W: f32 = 420.;

/// Width of `chars` glyphs at `px` with CSS `letter-spacing` (which the
/// browser adds after every glyph, the last included).
pub fn text_width(chars: usize, px: f32, spacing: f32) -> f32 {
    chars as f32 * (0.6 * px + spacing)
}

/// The top bar's content box: 4px padding inside the 43px above the border.
fn bar_centre_top(h: f32) -> f32 {
    (TOPBAR_H - 1. - h) / 2.
}

/// A button's width: 13px text, `pad` on each side, a 1px border.
pub fn button_width(label: &str, pad: f32) -> f32 {
    text_width(label.chars().count(), 13., 0.) + 2. * pad + 2.
}
/// The height of the top bar's buttons.
pub const BAR_BUTTON_H: f32 = 28.;
/// The space between two of its groups, and inside a group.
const BAR_GAP: f32 = 12.;
const BAR_NEAR: f32 = 6.;

/// The top bar: the file's name and the language on the left; Open, the help
/// and the run button on the right.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TopBar {
    /// As wide as the name, or as there is room for.
    pub name: Rect,
    /// C, then C++, sharing an edge.
    pub languages: [Rect; 2],
    /// What is left between the two sides, for a word about the recording.
    pub hint: Rect,
    pub open: Rect,
    pub help: Rect,
    pub run: Rect,
}
/// The least a long file name is cut to.
const NAME_MIN: f32 = 80.;

/// The bar in a window `window_w` wide, for a name of `name` characters at
/// 13px bold and the run button's `label`.
pub fn top_bar(window_w: f32, name: usize, label: &str) -> TopBar {
    let (top, bottom) = {
        let top = bar_centre_top(BAR_BUTTON_H);
        (top, top + BAR_BUTTON_H)
    };
    let mut right = window_w - TOPBAR_PAD_X;
    let mut from_right = |w: f32, gap: f32| {
        let r = Rect {
            left: right - w,
            top,
            right,
            bottom,
        };
        right = r.left - gap;
        r
    };
    let run = from_right(button_width(label, 14.), BAR_NEAR);
    let help = from_right(button_width("?", 10.), BAR_NEAR);
    let open = from_right(button_width("Open", 10.), BAR_GAP);
    let [c, cpp] = ["C", "C++"].map(|l| button_width(l, 8.));
    let room = right - TOPBAR_PAD_X - BAR_GAP - c - cpp + 1.;
    let name = text_width(name, 13., 0.).min(room.max(NAME_MIN));
    let at = |left: f32, w: f32| Rect {
        left,
        top,
        right: left + w,
        bottom,
    };
    let name = at(TOPBAR_PAD_X, name);
    let first = at(name.right + BAR_GAP, c);
    let second = at(first.right - 1., cpp);
    let left = second.right + BAR_GAP;
    TopBar {
        name,
        languages: [first, second],
        hint: at(left, (right - left).max(0.)),
        open,
        help,
        run,
    }
}

/// The workspace's three x positions: where the left column ends (its
/// dotted border is its last pixel), where the divider starts, and where
/// the right column starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Columns {
    pub left: f32,
    pub divider: f32,
    pub right: f32,
}

/// `.left-col { flex: 0 0 var(--split) }`, then the 6px divider.
pub fn columns(x: f32, width: f32, split: f32) -> Columns {
    let left = x + width * split;
    Columns {
        left,
        divider: left,
        right: left + DIVIDER,
    }
}

/// `.panes` in the memory region `width` wide: the stack pane is
/// `flex: 0 0 var(--mem-split, 50%)`, then the 6px divider, then the heap.
/// Offsets from the region's left edge.
pub fn panes(width: f32) -> Columns {
    columns(0., width, 0.5)
}

/// `divider.ts` splitFromPointer, as a fraction: the pointer's share of
/// the container along its axis, clamped to `[min, max]`; one half when
/// the container has no extent.
pub fn split_from_pointer(client: f32, start: f32, size: f32, min: f32, max: f32) -> f32 {
    let f = (client - start) / size;
    if !f.is_finite() {
        return 0.5;
    }
    f.clamp(min, max)
}

/// Content height of `.stdout-region` holding `lines` lines of output:
/// the title (8px top padding, 11px × 1.5), the 12px `pre` with 8px
/// padding, and the 1px bottom border.
pub fn stdout_content_height(lines: usize) -> f32 {
    8. + 11. * LINE + 2. * 8. + lines as f32 * 12. * LINE + 1.
}

/// The one line the region is until something prints.
pub const STDOUT_EMPTY_H: f32 = 30.;

/// `.stdout-region`: its content height, held between 10 % and 60 % of the
/// right column, or pinned to a dragged fraction.
pub fn stdout_height(content: f32, column: f32, pinned: Option<f32>) -> f32 {
    match pinned {
        Some(f) => column * f,
        None => content.clamp(column * 0.1, column * 0.6),
    }
}

/// `.help-table` rows from `top`, each `lines` lines of 12px text: 5px
/// padding above and below, dotted bottom borders collapsed (a shared border
/// counts half to each row; the last row has none). (top, height) each.
pub fn help_rows(top: f32, lines: &[usize]) -> Vec<(f32, f32)> {
    let n = lines.len();
    let mut y = top;
    lines
        .iter()
        .enumerate()
        .map(|(i, &l)| {
            let above = if i > 0 { 0.5 } else { 0. };
            let below = if i + 1 < n { 0.5 } else { 0. };
            let h = above + 10. + l as f32 * 12. * LINE + below;
            let row = (y, h);
            y += h;
            row
        })
        .collect()
}

/// `.help-panel` height: 2px border and 14px padding, the head (the 21px
/// close button) and its 8px margin, then the table.
pub fn help_panel_height(rows: &[(f32, f32)]) -> f32 {
    let table: f32 = rows.iter().map(|r| r.1).sum();
    2. * (2. + 14.) + HELP_HEAD_H + 8. + table
}

/// The help head's height: the UA-styled close button (2px border, 1px
/// padding, a 15px normal line at 13.33px).
pub const HELP_HEAD_H: f32 = 21.;

/// `.help-keys`: the longest key text (12px) plus the cell's 10px right
/// padding (table auto layout).
pub fn help_keys_width(longest: usize) -> f32 {
    text_width(longest, 12., 0.) + 10.
}

/// A `w` × `h` box centred in a window (the help backdrop's flex centring).
pub fn centred(window_w: f32, window_h: f32, w: f32, h: f32) -> Rect {
    let left = (window_w - w) / 2.;
    let top = (window_h - h) / 2.;
    Rect {
        left,
        top,
        right: left + w,
        bottom: top + h,
    }
}

/// One flex item along the main axis: its flex basis (content size), its
/// `flex-shrink`, and its minimum size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlexItem {
    pub basis: f32,
    pub shrink: f32,
    pub min: f32,
}

/// CSS flexbox's shrinking of items that overflow `available`: the
/// overflow is taken from each item in proportion to basis × shrink; an
/// item that would go under its minimum is frozen there and the rest is
/// shared again. Items that fit keep their bases.
pub fn flex_shrink(items: &[FlexItem], available: f32) -> Vec<f32> {
    let mut size: Vec<f32> = items.iter().map(|i| i.basis).collect();
    let mut frozen: Vec<bool> = items.iter().map(|i| i.shrink == 0.).collect();
    loop {
        let used: f32 = size.iter().sum();
        let overflow = used - available;
        let weight: f32 = items
            .iter()
            .zip(&frozen)
            .filter(|(_, f)| !**f)
            .map(|(i, _)| i.basis * i.shrink)
            .sum();
        if overflow <= 0. || weight <= 0. {
            return size;
        }
        // Shrink the unfrozen items from their bases by the free space left
        // after the frozen ones.
        let frozen_used: f32 = size
            .iter()
            .zip(&frozen)
            .filter(|(_, f)| **f)
            .map(|(s, _)| s)
            .sum();
        let open_basis: f32 = items
            .iter()
            .zip(&frozen)
            .filter(|(_, f)| !**f)
            .map(|(i, _)| i.basis)
            .sum();
        let deficit = frozen_used + open_basis - available;
        let mut clamped = false;
        for (k, item) in items.iter().enumerate() {
            if frozen[k] {
                continue;
            }
            let s = item.basis - deficit * item.basis * item.shrink / weight;
            if s < item.min {
                size[k] = item.min;
                frozen[k] = true;
                clamped = true;
            } else {
                size[k] = s;
            }
        }
        if !clamped {
            return size;
        }
    }
}

#[test]
fn the_top_bar_fits_every_window() {
    for w in [740., 1024., 1440., 2560.] {
        for name in [1, 8, 25, 200] {
            for label in ["Visualize", "Edit code", "Stopping…"] {
                let b = top_bar(w, name, label);
                let row = [
                    b.name,
                    b.languages[0],
                    b.languages[1],
                    b.hint,
                    b.open,
                    b.help,
                    b.run,
                ];
                assert_eq!(row[0].left, TOPBAR_PAD_X);
                assert_eq!(b.run.right, w - TOPBAR_PAD_X);
                for p in row.windows(2) {
                    assert!(p[0].right <= p[1].left + 1., "{w} {name} {label}: {p:?}");
                }
                assert!(
                    b.name.right - b.name.left >= text_width(name, 13., 0.).min(NAME_MIN) - 0.01
                );
            }
        }
    }
    // A short name takes what it needs, and the language follows it.
    let b = top_bar(1440., 11, "Visualize");
    assert!((b.name.right - 16. - 11. * 7.8).abs() < 0.01);
    assert_eq!(b.languages[0].left, b.name.right + 12.);
}
