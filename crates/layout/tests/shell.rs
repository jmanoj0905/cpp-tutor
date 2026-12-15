//! The site's shell geometry (`legacy-web:frontend/src/index.css` `.topbar`,
//! `.run`, `.workspace`, `.divider`, `.stdout-region`, `.help-*`), checked
//! against the web reference scenes in `~/.cache/cpp-tutor/ui-parity/web/`.
use layout::shell::*;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

/// `ub-invalid-read-5`: `topbar.run` "STOP" is [1350.8, 4, 73.2, 35];
/// `dp-compile-error`: "VISUALIZE EXECUTION" is 205.2 wide.
#[test]
fn run_button_matches_site() {
    let r = run_button(1440., "STOP");
    assert!(close(r.left, 1350.8) && close(r.top, 4.), "{r:?}");
    assert!(close(r.right - r.left, 73.2) && close(r.bottom - r.top, 35.));
    let r = run_button(1280., "VISUALIZE EXECUTION");
    assert!(close(r.right - r.left, 205.2), "{r:?}");
    assert!(close(r.right, 1280. - 16.));
}

/// `topbar.title` "CPP-TUTOR" (13px, letter-spacing 2px) is
/// [16, 11.75, 88.2, 19.5].
#[test]
fn title_matches_site() {
    let r = title("CPP-TUTOR");
    assert!(close(r.left, 16.) && close(r.top, 11.75), "{r:?}");
    assert!(close(r.right - r.left, 88.2) && close(r.bottom - r.top, 19.5));
}

/// `.workspace` at 50 %: the left column (with its dotted right border)
/// ends at 720, `divider` is [720, 44, 6, h], the right column starts at
/// 726. `stl-node-containers-narrow` after the -360 drag: 25.2 %.
#[test]
fn columns_split_like_the_workspace() {
    let c = columns(0., 1440., 0.5);
    assert_eq!((c.left, c.divider, c.right), (720., 720., 726.));
    let c = columns(0., 1280., 0.5);
    assert_eq!((c.left, c.divider, c.right), (640., 640., 646.));
}

/// `divider.ts` splitFromPointer: the pointer's share of the container,
/// clamped to [min, max]; 50 % when the container has no extent.
#[test]
fn split_from_pointer_clamps() {
    assert!(close(
        split_from_pointer(363., 0., 1440., 0.2, 0.8),
        363. / 1440.
    ));
    assert_eq!(split_from_pointer(100., 0., 1440., 0.2, 0.8), 0.2);
    assert_eq!(split_from_pointer(1400., 0., 1440., 0.2, 0.8), 0.8);
    assert_eq!(split_from_pointer(500., 500., 0., 0.2, 0.8), 0.5);
    assert!(close(split_from_pointer(150., 50., 200., 0.08, 0.6), 0.5));
}

/// `.stdout-region` grows with its content between 10 % and 60 % of the
/// right column; a drag pins both bounds to its value. `ub-invalid-read-5`
/// (one line, column 856 high): 85.59.
#[test]
fn stdout_region_clamps_content() {
    let one_line = stdout_content_height(1);
    assert!(close(one_line, 24.5 + 16. + 18. + 1.), "{one_line}");
    // The site records 85.59: Blink snaps 85.6 to a 1/64 px grid.
    assert!((stdout_height(one_line, 856., None) - 85.59).abs() < 0.02);
    assert!(close(stdout_height(10_000., 856., None), 513.6));
    assert!(close(stdout_height(200., 856., None), 200.));
    assert!(close(stdout_height(200., 856., Some(0.3)), 256.8));
}

/// `.help-panel` in `stl-node-containers-help`: 420 wide, centred, rows in a
/// collapsed-border table whose dotted bottom borders are shared half and
/// half, the Esc row on two lines.
#[test]
fn help_panel_matches_site() {
    let rows = help_rows(354.5, &[1, 1, 1, 2, 1, 1, 1]);
    let want = [
        (354.5, 28.5),
        (383., 29.),
        (412., 29.),
        (441., 47.),
        (488., 29.),
        (517., 29.),
        (546., 28.5),
    ];
    assert_eq!(rows.len(), want.len());
    for (r, (top, h)) in rows.iter().zip(want) {
        assert!(close(r.0, top) && close(r.1, h), "{r:?} vs {top} {h}");
    }
    let h = help_panel_height(&rows);
    assert!(close(h, 281.), "{h}");
    let p = centred(1440., 900., 420., h);
    assert!(close(p.left, 510.) && close(p.top, 309.5), "{p:?}");
    // The keys column is as wide as its longest entry plus 10px padding.
    assert!(close(help_keys_width(16), 125.2));
}

/// The right column is a flex column whose stdout region and memory region
/// both shrink (`flex-shrink: 1`, weighted by their content) when their
/// content overflows it. `graph-shortestPathDAG@1280`: seven lines of
/// output (167.5) over a memory region whose content is 732.1 high, in a
/// 756 column with the 6px divider between: stdout 139.64.
#[test]
fn column_shrinks_like_flexbox() {
    let items = [
        FlexItem {
            basis: 167.5,
            shrink: 1.,
            min: 75.6,
        },
        FlexItem {
            basis: 6.,
            shrink: 0.,
            min: 0.,
        },
        FlexItem {
            basis: 732.1,
            shrink: 1.,
            min: 0.,
        },
    ];
    let sizes = flex_shrink(&items, 756.);
    assert!((sizes[0] - 139.64).abs() < 0.02, "{sizes:?}");
    assert_eq!(sizes[1], 6.);
    assert!((sizes.iter().sum::<f32>() - 756.).abs() < 0.01);
    // Content that fits keeps its size.
    assert_eq!(flex_shrink(&items[..2], 756.), vec![167.5, 6.]);
    // An item that would shrink under its minimum stops there, and the
    // others take the rest.
    let tight = flex_shrink(&items, 300.);
    assert!((tight[0] - 75.6).abs() < 0.01, "{tight:?}");
    assert!((tight[2] - (300. - 75.6 - 6.)).abs() < 0.01, "{tight:?}");
}

/// `.panes`: the stack pane takes half the memory region (its dotted right
/// border included), then the 6px `divider.memory`, then the heap.
/// `stl-node-containers`: stack [726, 357 wide], divider at 1083, heap at
/// 1089, 351 wide.
#[test]
fn memory_panes_split_in_half() {
    let p = panes(714.);
    assert_eq!((p.left, p.divider, p.right), (357., 357., 363.));
}
