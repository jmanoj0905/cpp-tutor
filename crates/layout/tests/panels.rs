//! The site's panel geometry (`legacy-web:frontend/src/index.css`): the tab
//! strips and the UB panel. Expected numbers were measured on the site
//! up to 0.1.0, named per assertion.
use layout::panels::*;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

#[test]
fn tabs_are_padded_12_with_a_dot_after_the_label() {
    // stl-deque: tabs.memory 67.2 wide, tabs.calltree 88.81 from x 793.2.
    let r = tabs(726., 135.59, &[("Memory", false), ("Call Tree", false)]);
    assert!(close(r[0].right - r[0].left, 67.2));
    assert!(close(r[1].left, 793.2) && close(r[1].right - r[1].left, 88.8));
    assert!(close(r[0].bottom - r[0].top, TAB_H));
    // `.tab-dot` is 8px after a 6px gap.
    let d = tabs(0., 0., &[("Call Tree", true)]);
    assert!(close(d[0].right, 88.8 + 14.));
    assert_eq!(STRIP_H, 27.);
    assert_eq!(STRIP_GAP, 8.);
}

#[test]
fn ub_panel_stacks_head_paragraphs_detail_and_note() {
    // ub-invalid-read-5 at 1440: the panel is 714 wide and 199.94 tall.
    let l = ub(
        714.,
        &UbText {
            title: "INVALID READ",
            address: Some("at 0x4e53080 · 4 bytes"),
            step: "step 4",
            meaning: "The program read memory it does not own — past the end of an allocation, or through a pointer whose memory was already freed.",
            why: "Freed or out-of-bounds memory often still holds its old contents, so this frequently returns a plausible-looking value and the bug hides until the allocator reuses the block.",
            detail: "Invalid read of size 4 @ 0x4e53080",
            stopped: UB_STOPPED,
        },
    );
    assert!((l.height - 199.94).abs() < 0.5, "{}", l.height);
    assert!(close(l.title.left, 15.) && close(l.title.top, 11.));
    assert!(close(l.title.right - l.title.left, 92.16));
    let a = l.address.unwrap();
    assert!(close(a.left, 115.17) && close(a.top, 12.));
    assert!(close(l.step.right, 701.) && close(l.step.right - l.step.left, 39.6));
    assert!(close(l.meaning.top, 35.) && close(l.meaning.right - l.meaning.left, 686.));
    assert!((l.why.top - 75.79).abs() < 0.1);
    assert!((l.detail.top - 116.57).abs() < 0.1);
    assert!(close(l.detail.bottom - l.detail.top, 28.5));
    assert!((l.stopped.top - 151.07).abs() < 0.1);
    assert!((l.stopped.bottom - l.stopped.top - 31.88).abs() < 0.1);
}

#[test]
fn ub_panel_wraps_narrower_at_1280() {
    // ub-invalid-read-5@1280: 634 wide, 217.33 tall (the paragraphs wrap to
    // more lines).
    let l = ub(
        634.,
        &UbText {
            title: "INVALID READ",
            address: Some("at 0x4e53080 · 4 bytes"),
            step: "step 4",
            meaning: "The program read memory it does not own — past the end of an allocation, or through a pointer whose memory was already freed.",
            why: "Freed or out-of-bounds memory often still holds its old contents, so this frequently returns a plausible-looking value and the bug hides until the allocator reuses the block.",
            detail: "Invalid read of size 4 @ 0x4e53080",
            stopped: UB_STOPPED,
        },
    );
    assert!((l.height - 217.33).abs() < 0.5, "{}", l.height);
}

/// Valgrind's own words come as a list of calls, a line each, and a long
/// signature wraps: the box holds every line of it.
#[test]
fn the_detail_box_holds_all_its_lines() {
    let height = |detail: &str| {
        let l = ub(
            400.,
            &UbText {
                title: "CRASH",
                address: None,
                step: "step 4",
                meaning: "",
                why: "",
                detail,
                stopped: UB_STOPPED,
            },
        );
        l.detail.bottom - l.detail.top
    };
    let one = height("one line");
    assert!(close(height("one\n   two\n   three"), one + 33.));
    // 354 px hold 53 characters: this signature has no space to break at.
    let long = format!("at\n{}", "x".repeat(60));
    assert!(close(height(&long), one + 33.));
}

/// `.dp-header` at 304 px: the coin-change table's mode and chips shrink by
/// their inner (content-box) bases, as Chrome does, and wrap.
#[test]
fn dp_header_shrinks_by_inner_basis() {
    use layout::{advance, flex_shrink, wrap_words};
    let chip = |t: &str| (advance(t) * 11. + 14., advance(t) * 11.);
    let (heat, heat_in) = chip("heat: writes");
    let (show, show_in) = chip("show: value");
    let (raw, raw_in) = chip("raw");
    let items = [
        (14.4, 14.4, 14.4),
        (64.8, 64.8, 50.4),
        (heat, heat_in, 53.6),
        (show, show_in, 47.),
        (raw, raw_in, raw),
    ];
    let w = flex_shrink(&items, 304. - 44.);
    for (got, want) in w.iter().zip([14.41, 54.98, 81.2, 75.59, 33.81]) {
        assert!((got - want).abs() < 0.05, "{w:?}");
    }
    assert_eq!(wrap_words("bottom-up", w[1], 12.), ["bottom-", "up"]);
    assert_eq!(
        wrap_words("heat: writes", w[2] - 14., 11.),
        ["heat:", "writes"]
    );
}
