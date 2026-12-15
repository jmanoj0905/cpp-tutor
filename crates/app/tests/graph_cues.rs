use cpp_tutor_app::{
    theme::Theme,
    views::{
        graph_panel::{node_look, NodeCues},
        shape_panel::node_border,
    },
};
use eframe::egui::Stroke;

/// The site's `.graph-node` rules: dimmed to 0.4 until visited, current and
/// flashed nodes yellow, a 2px blue frontier ring, a 2px deep-blue selection
/// ring, detached nodes at 0.25 with their text at 0.4.
#[test]
fn graph_node_state_cues_follow_the_site() {
    let plain = node_look(NodeCues::default());
    assert_eq!(
        (plain.fill, plain.opacity, plain.ring),
        (Theme::PANEL, 0.4, None)
    );
    let visited = node_look(NodeCues {
        visited: true,
        ..Default::default()
    });
    assert_eq!(visited.opacity, 1.);
    assert_ne!(plain, visited, "visited must differ from unvisited");
    let current = node_look(NodeCues {
        current: true,
        ..Default::default()
    });
    assert_eq!((current.fill, current.opacity), (Theme::YELLOW, 1.));
    let flashed = node_look(NodeCues {
        flashed: true,
        visited: true,
        ..Default::default()
    });
    assert_eq!(flashed.fill, Theme::YELLOW);
    let frontier = node_look(NodeCues {
        frontier: true,
        ..Default::default()
    });
    assert_eq!(
        (frontier.opacity, frontier.ring),
        (1., Some(Stroke::new(2., Theme::BLUE)))
    );
    let selected = node_look(NodeCues {
        selected: true,
        frontier: true,
        visited: true,
        ..Default::default()
    });
    assert_eq!(selected.ring, Some(Stroke::new(2., Theme::BLUE_DEEP)));
    let detached = node_look(NodeCues {
        detached: true,
        visited: true,
        ..Default::default()
    });
    assert_eq!(detached.opacity, 0.25);
    assert_eq!(detached.text, Theme::INK.gamma_multiply(0.4));
}

/// `.shape-node-terminal`: a double blue border; other nodes keep the dotted
/// ink one (None).
#[test]
fn shape_terminal_node_has_a_double_blue_border() {
    assert_eq!(node_border(true), Some(Theme::BLUE));
    assert_eq!(node_border(false), None);
}
