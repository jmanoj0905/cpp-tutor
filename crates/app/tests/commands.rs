use cpp_tutor_app::{commands::*, settings::Settings};
use runner::Lang;
#[test]
fn fuzzy_scores() {
    assert!(fuzzy("ab", "ba").is_none());
    assert_eq!(fuzzy("", "zyx"), Some(0));
    assert_eq!(fuzzy("aB", "axxb"), fuzzy("ab", "AXXB"));
    assert!(fuzzy("ab", "xxab") > fuzzy("ab", "axxb"));
    assert!(fuzzy("ab", "abc") > fuzzy("ab", "cab"));
}
#[test]
fn context_ranking_dynamic_jump_and_recents() {
    let mut s = Settings::default();
    for id in ["first", "ln-rel", "unknown", "next"] {
        s.remember(id);
    }
    let get = |t, q| {
        commands(t, &s, Lang::Cpp, q)
            .into_iter()
            .map(|c| c.id)
            .collect::<Vec<_>>()
    };
    // Recent first within each group, the groups in the site's order.
    assert_eq!(&get(true, "")[..3], &["next", "first", "prev"]);
    assert!(get(false, "").contains(&"visualize"));
    assert!(!get(false, "").contains(&"next"));
    assert!(!get(true, "").contains(&"visualize"));
    for q in ["5", "step 5", " Step 5 "] {
        assert_eq!(get(true, q)[0], "jump-step");
        assert!(!get(false, q).contains(&"jump-step"));
    }
    assert_eq!(get(true, "nxt")[0], "next");
    assert_eq!(get(false, "gutter").len(), 2);
    assert!(get(false, "nonsense").is_empty());
    assert_eq!(
        commands(false, &s, Lang::Cpp, "")
            .iter()
            .find(|c| c.id == "font-M")
            .unwrap()
            .hint,
        "✔"
    );
}
#[test]
fn analysis_commands_are_trace_only() {
    let settings = Settings::default();
    for id in ["toggle-tree", "call-log", "show-graph", "show-memory"] {
        assert!(
            commands(true, &settings, Lang::Cpp, "")
                .iter()
                .any(|c| c.id == id),
            "{id}"
        );
        assert!(!commands(false, &settings, Lang::Cpp, "")
            .iter()
            .any(|c| c.id == id));
    }
}

/// The palette hides "Graph and grid" while the trace has no Graph tab.
#[test]
fn graph_command_only_with_a_graph_tab() {
    use cpp_tutor_app::commands::palette_commands;
    let s = cpp_tutor_app::settings::Settings::default();
    let has = |graph| {
        palette_commands(true, graph, &s, Lang::Cpp, "")
            .iter()
            .any(|c| c.id == "show-graph")
    };
    assert!(has(true));
    assert!(!has(false));
}
