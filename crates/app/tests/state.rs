use cpp_tutor_app::state::Generation;
#[test]
fn stale_results_cannot_replace_a_new_or_cancelled_run() {
    let mut g = Generation::default();
    let first = g.begin();
    let next = g.begin();
    assert!(!g.accepts(first));
    assert!(g.accepts(next));
    g.cancel();
    assert!(!g.accepts(next));
}

#[test]
fn first_step_never_waits_for_analyses() {
    use cpp_tutor_app::state::Background;
    use std::time::{Duration, Instant};
    let (tx, rx) = std::sync::mpsc::channel();
    let now = Instant::now();
    let mut task = Background::start(move || {
        rx.recv_timeout(Duration::from_millis(500)).ok();
        42
    });
    assert!(task.poll().is_none());
    assert!(now.elapsed() < Duration::from_millis(250));
    tx.send(()).unwrap();
    while task.poll().is_none() {
        assert!(now.elapsed() < Duration::from_secs(2));
        std::thread::yield_now();
    }
    assert_eq!(task.poll(), Some(&42));
}

#[test]
#[ignore = "requires a recording"]
fn enter_trace_paints_memory_while_analysis_is_blocked() {
    if std::env::var_os("CPP_TUTOR_DOCKER").is_none() {
        return;
    }
    use cpp_tutor_app::{
        keymap::Action,
        run::{RunEvent, RunState},
        state::{AppState, Background, View},
        views::{editor_pane::Editor, root},
    };
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };
    let ctx = eframe::egui::Context::default();
    let mut state = AppState::new(&ctx, true);
    state.source = include_str!("../../../tests/fixtures/recursion/fib.cpp").into();
    let rec = runner::record_compat(&state.source, runner::Lang::Cpp, "").unwrap();
    let session = Arc::new(engine::Session::open(&rec).unwrap());
    state.run = RunState::Indexing;
    state.dispatch(RunEvent::Indexed(Ok(session)));
    let (tx, rx) = std::sync::mpsc::channel();
    state.panels.work = Some(Background::start(move || {
        rx.recv_timeout(Duration::from_millis(500)).ok();
    }));
    let mut editor = Editor::default();
    let start = Instant::now();
    while !state.rendered {
        let _ = ctx.run(Default::default(), |ctx| {
            state.poll(ctx);
            root::show(ctx, &mut state, &mut editor);
        });
        assert!(start.elapsed() < Duration::from_millis(400));
    }
    assert_eq!(state.player.index, 0);
    assert!(!state.panels.ready);
    state.act(Action::ToggleTree);
    assert_eq!(state.panels.view, View::Calls);
    state.act(Action::ToggleTree);
    assert_eq!(state.panels.view, View::Memory);
    for id in [
        "call-log",
        "show-shapes",
        "show-graph",
        "show-dp",
        "show-heap",
    ] {
        state.command(id, None);
        assert_eq!(state.player.index, 0);
    }
    state.act(Action::Stop);
    tx.send(()).unwrap();
    assert!(state.panels.work.is_none());
    assert!(!state.trace());
}

// ---- Shell (UI parity Task 7) -------------------------------------------

mod shell {
    use cpp_tutor_app::{
        commands::{commands, GROUP_ORDER},
        keymap::Action,
        menu::{self, MENUS},
        run::RunState,
        scene::SceneRecorder,
        settings::FontSize,
        state::{AppState, FileRequest},
        views::{editor_pane::Editor, root},
    };
    use eframe::egui::{
        pos2, vec2, Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect,
    };
    use layout::scene::Node;
    use runner::Lang;

    const W: f32 = 1440.;
    const H: f32 = 900.;

    fn app() -> (Context, AppState, Editor) {
        let ctx = Context::default();
        let s = AppState::new(&ctx, true);
        (ctx, s, Editor::default())
    }
    /// One frame with these events; the scene it drew.
    fn frame(ctx: &Context, s: &mut AppState, e: &mut Editor, events: Vec<Event>) -> Vec<Node> {
        s.scene = SceneRecorder::on();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(W, H))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| root::show(ctx, s, e));
        s.scene.take()
    }
    fn node<'a>(nodes: &'a [Node], id: &str) -> &'a Node {
        nodes
            .iter()
            .find(|n| n.id == id)
            .unwrap_or_else(|| panic!("no {id}"))
    }
    fn centre(n: &Node) -> Pos2 {
        pos2(n.rect[0] + n.rect[2] / 2., n.rect[1] + n.rect[3] / 2.)
    }
    fn click(ctx: &Context, s: &mut AppState, e: &mut Editor, at: Pos2, count: usize) {
        frame(ctx, s, e, vec![Event::PointerMoved(at)]);
        for _ in 0..count {
            for pressed in [true, false] {
                frame(
                    ctx,
                    s,
                    e,
                    vec![Event::PointerButton {
                        pos: at,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
        }
        frame(ctx, s, e, vec![]);
    }
    fn chord(key: Key, shift: bool) -> Vec<Event> {
        let modifiers = Modifiers {
            mac_cmd: true,
            command: true,
            shift,
            ..Default::default()
        };
        [true, false]
            .map(|pressed| Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers,
            })
            .into()
    }

    /// The top bar holds what the site's does: the title, the trace hint
    /// while recording, and Visualize / Stop. The file name, the language,
    /// Open, Save, Commands and the help button are gone from it.
    #[test]
    fn topbar_has_only_title_hint_and_run() {
        let (ctx, mut s, mut e) = app();
        s.path = Some("/tmp/somewhere/main.cpp".into());
        frame(&ctx, &mut s, &mut e, vec![]);
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        let ids = |nodes: &[Node]| {
            nodes
                .iter()
                .filter(|n| n.id.starts_with("topbar"))
                .map(|n| n.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&nodes), ["topbar", "topbar.title", "topbar.run"]);
        let run = node(&nodes, "topbar.run");
        assert_eq!(run.text.as_deref(), Some("VISUALIZE EXECUTION"));
        let want = layout::shell::run_button(W, "VISUALIZE EXECUTION");
        assert_eq!(run.rect[0], (want.left * 100.).round() / 100.);
        assert_eq!(
            node(&nodes, "topbar.title").text.as_deref(),
            Some("CPP-TUTOR")
        );
        // Recording: the hint appears and the button counts, inert.
        s.run = RunState::Recording;
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        assert_eq!(
            ids(&nodes),
            ["topbar", "topbar.title", "topbar.hint", "topbar.run"]
        );
        let run = node(&nodes, "topbar.run");
        assert!(
            run.text.as_deref().unwrap().starts_with("VISUALIZING… "),
            "{:?}",
            run.text
        );
        assert_eq!(run.color.as_deref(), Some("#555555"));
        let at = centre(run);
        click(&ctx, &mut s, &mut e, at, 1);
        assert!(s.run.busy(), "the button is inert while recording");
    }

    /// Open, Save and the language are reachable from both the menu bar
    /// and the palette, and both run the same action.
    #[test]
    fn language_and_files_reachable_from_menu_and_palette() {
        let (_ctx, mut s, _e) = app();
        let menu_ids: Vec<&str> = MENUS
            .iter()
            .flat_map(|(_, items)| items.iter().flatten().map(|i| i.id))
            .collect();
        let palette = |s: &AppState, trace| {
            commands(trace, &s.settings, s.lang, "")
                .into_iter()
                .map(|c| c.id)
                .collect::<Vec<_>>()
        };
        for id in ["open", "save", "lang-c", "lang-cpp"] {
            assert!(menu_ids.contains(&id), "{id} not in the menu bar");
            assert!(palette(&s, false).contains(&id), "{id} not in the palette");
            assert!(!palette(&s, true).contains(&id), "{id} only while editing");
        }
        // Every menu item is a palette command or one of its own shortcuts.
        for id in &menu_ids {
            assert!(
                palette(&s, false).contains(id)
                    || ["palette", "font-bigger", "font-smaller", "font-reset"].contains(id),
                "{id}"
            );
        }
        assert_eq!(s.lang, Lang::Cpp);
        assert!(menu::checked("lang-cpp", &s) && !menu::checked("lang-c", &s));
        s.menu("lang-c");
        assert_eq!(s.lang, Lang::C);
        assert!(menu::checked("lang-c", &s));
        let tick = |s: &AppState, id| {
            commands(false, &s.settings, s.lang, "")
                .into_iter()
                .find(|c| c.id == id)
                .unwrap()
                .hint
        };
        assert_eq!((tick(&s, "lang-c"), tick(&s, "lang-cpp")), ("✔", ""));
        s.act(Action::TogglePalette);
        s.command("lang-cpp", None);
        assert_eq!(s.lang, Lang::Cpp);
        assert!(s.palette.is_none(), "running a command closes the palette");
        assert_eq!(
            s.settings.recent.first().map(String::as_str),
            Some("lang-cpp")
        );
        // Files: the request waits for the frame loop's dialog.
        s.menu("open");
        assert_eq!(s.file_request.take(), Some(FileRequest::Open));
        s.command("save", None);
        assert_eq!(s.file_request.take(), Some(FileRequest::Save));
        // Not while a run is in progress.
        s.run = RunState::Recording;
        s.menu("open");
        s.menu("lang-c");
        assert_eq!((s.file_request, s.lang), (None, Lang::Cpp));
        assert!(!menu::enabled("open", &s) && menu::enabled("palette", &s));
        // The menu's Commands item toggles the palette.
        s.menu("palette");
        assert!(s.palette.is_some());
        s.menu("palette");
        assert!(s.palette.is_none());
    }

    /// The palette lists the site's commands (`commands.ts`) in the site's
    /// order: on an empty query grouped Navigation, Actions, View,
    /// Settings, Help with recent commands first in their group; while
    /// typing, ranked by the fuzzy score with ties in declared order.
    #[test]
    fn palette_filter_matches_site_order() {
        let (_ctx, mut s, _e) = app();
        // The desktop adds commands of its own; compare the site's.
        const SITE: [&str; 17] = [
            "visualize",
            "stop",
            "clear-bp",
            "paste",
            "next",
            "prev",
            "first",
            "last",
            "toggle-tree",
            "font-S",
            "font-M",
            "font-L",
            "ln-rel",
            "ln-abs",
            "pb-show",
            "pb-hide",
            "help",
        ];
        let ids = |s: &AppState, trace, q| {
            commands(trace, &s.settings, s.lang, q)
                .into_iter()
                .filter(|c| SITE.contains(&c.id) || c.id == "jump-step")
                .map(|c| c.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(&s, true, ""),
            [
                "next",
                "prev",
                "first",
                "last",
                "stop",
                "clear-bp",
                "toggle-tree",
                "font-S",
                "font-M",
                "font-L",
                "ln-rel",
                "ln-abs",
                "help"
            ]
        );
        assert_eq!(
            ids(&s, false, ""),
            [
                "visualize",
                "font-S",
                "font-M",
                "font-L",
                "ln-rel",
                "ln-abs",
                "help"
            ]
        );
        // The groups come in the site's order.
        let groups: Vec<_> = commands(true, &s.settings, s.lang, "")
            .iter()
            .map(|c| GROUP_ORDER.iter().position(|g| *g == c.group).unwrap())
            .collect();
        assert!(groups.windows(2).all(|w| w[0] <= w[1]), "{groups:?}");
        // Recent first, within its group (the site's emptyOrder, grouped).
        s.settings.remember("last");
        s.settings.remember("ln-abs");
        assert_eq!(&ids(&s, true, "")[..2], ["last", "next"]);
        assert_eq!(&ids(&s, true, "")[7..10], ["ln-abs", "font-S", "font-M"]);
        // Typing: a flat ranked list; equal scores keep declared order.
        assert_eq!(ids(&s, false, "line"), ["ln-abs", "ln-rel"]);
        // "Font size: Small" and "…: Large" score alike; "Medium" is longer.
        assert_eq!(ids(&s, false, "font"), ["font-S", "font-L", "font-M"]);
        assert_eq!(ids(&s, true, "step 12"), ["jump-step"]);
        assert!(
            ids(&s, false, "12").is_empty(),
            "jump-to-step is trace only"
        );
        // Check marks on the current settings (`✔`: the font has no `✓`).
        let hint = |id| {
            commands(false, &s.settings, s.lang, "")
                .into_iter()
                .find(|c| c.id == id)
                .unwrap()
                .hint
        };
        assert_eq!(
            (hint("font-M"), hint("font-S"), hint("ln-rel")),
            ("✔", "", "✔")
        );
    }

    /// Cmd/Ctrl + (`=`, `+`, keypad plus) and − step the font size
    /// S ↔ M ↔ L, stopping at the ends; Cmd/Ctrl 0 resets to M. They change
    /// the setting, not egui's whole-UI zoom.
    #[test]
    fn font_keys_step_the_setting() {
        let (ctx, mut s, mut e) = app();
        let mut press = |key, shift| {
            frame(&ctx, &mut s, &mut e, chord(key, shift));
            s.settings.font_size
        };
        assert_eq!(press(Key::Equals, false), FontSize::L);
        assert_eq!(press(Key::Plus, true), FontSize::L, "clamped at L");
        assert_eq!(press(Key::Minus, false), FontSize::M);
        assert_eq!(press(Key::Minus, false), FontSize::S);
        assert_eq!(press(Key::Minus, false), FontSize::S, "clamped at S");
        assert_eq!(press(Key::Plus, false), FontSize::M);
        assert_eq!(press(Key::Plus, false), FontSize::L);
        assert_eq!(press(Key::Num0, false), FontSize::M);
        assert_eq!(ctx.zoom_factor(), 1., "egui's keyboard zoom is off");
        // The menu's items are the same actions.
        for (id, want) in [
            ("font-smaller", FontSize::S),
            ("font-bigger", FontSize::M),
            ("font-bigger", FontSize::L),
            ("font-reset", FontSize::M),
        ] {
            s.menu(id);
            assert_eq!(s.settings.font_size, want, "{id}");
        }
    }

    /// The help overlay: its × and the backdrop close it, a click on the
    /// panel does not; it lists the site's SHORTCUT_TABLE.
    #[test]
    fn help_closes_from_its_button_and_backdrop_only() {
        let (ctx, mut s, mut e) = app();
        s.focus = false;
        frame(&ctx, &mut s, &mut e, vec![]);
        s.act(Action::ToggleHelp);
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        assert!(s.help);
        let rows: Vec<_> = nodes
            .iter()
            .filter(|n| n.id.starts_with("help.row[") && n.id.ends_with(".keys"))
            .map(|n| n.text.clone().unwrap())
            .collect();
        assert_eq!(
            rows,
            [
                "Ctrl/Cmd+Enter",
                "← / →",
                "Home / End",
                "Esc",
                "T",
                "?",
                "Cmd/Ctrl+Shift+K"
            ]
        );
        let panel = centre(node(&nodes, "help"));
        let close = centre(node(&nodes, "help.close"));
        click(&ctx, &mut s, &mut e, panel, 1);
        assert!(s.help, "a click on the panel keeps it open");
        click(&ctx, &mut s, &mut e, close, 1);
        assert!(!s.help, "× closes");
        s.act(Action::ToggleHelp);
        click(&ctx, &mut s, &mut e, pos2(20., H - 20.), 1);
        assert!(!s.help, "the backdrop closes");
    }

    /// The workspace divider: a drag moves the split, clamped to 20–80 %;
    /// a double click puts it back at 50 %. The empty state fills the right
    /// column with the site's line.
    #[test]
    fn divider_drags_clamped_and_double_click_resets() {
        let (ctx, mut s, mut e) = app();
        s.focus = false;
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        let d = node(&nodes, "divider");
        assert_eq!(d.rect, [720., 44., 6., 856.]);
        let empty = node(&nodes, "empty");
        assert_eq!(empty.rect, [726., 44., 714., 856.]);
        assert_eq!(
            empty.text.as_deref(),
            Some("Click Visualize Execution to trace your code.")
        );
        let drag = |ctx: &Context, s: &mut AppState, e: &mut Editor, to: Pos2| {
            let nodes = frame(ctx, s, e, vec![]);
            let from = centre(node(&nodes, "divider"));
            frame(ctx, s, e, vec![Event::PointerMoved(from)]);
            frame(
                ctx,
                s,
                e,
                vec![Event::PointerButton {
                    pos: from,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                }],
            );
            for t in [0.5, 1.] {
                frame(ctx, s, e, vec![Event::PointerMoved(from + (to - from) * t)]);
            }
            frame(
                ctx,
                s,
                e,
                vec![Event::PointerButton {
                    pos: to,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
            );
        };
        drag(&ctx, &mut s, &mut e, pos2(363., 400.));
        assert!(
            (s.settings.split - 363. / W).abs() < 1e-3,
            "{}",
            s.settings.split
        );
        drag(&ctx, &mut s, &mut e, pos2(10., 400.));
        assert_eq!(s.settings.split, 0.2);
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        let at = centre(node(&nodes, "divider"));
        click(&ctx, &mut s, &mut e, at, 2);
        assert_eq!(s.settings.split, 0.5);
    }

    /// A compile error is the site's banner across the window under the top
    /// bar, the workspace below it, and the empty state on the right.
    #[test]
    fn compile_error_is_a_banner_above_the_workspace() {
        let (ctx, mut s, mut e) = app();
        s.focus = false;
        s.run = RunState::CompileError {
            message: "error: ‘INT_MAX’ was not declared in this scope".into(),
            line: Some(12),
        };
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        let banner = node(&nodes, "error");
        assert_eq!(banner.rect, [0., 44., 1440., 53.5]);
        let wash = cpp_tutor_app::scene::css(cpp_tutor_app::theme::Theme::ERROR_BG);
        assert_eq!(banner.fill, Some(wash));
        assert_eq!(node(&nodes, "split").rect, [0., 97.5, 1440., 802.5]);
        assert_eq!(node(&nodes, "empty").rect, [726., 97.5, 714., 802.5]);
        assert!(!nodes.iter().any(|n| n.id.starts_with("error.")));
    }

    /// The palette, driven by keys and the pointer: typing filters, ↑/↓
    /// move the one highlighted row (wrapping), entering a row with the
    /// pointer selects it, Enter runs it and closes; Esc and the backdrop
    /// close; closing hands the focus back to the editor.
    #[test]
    fn palette_keys_pointer_and_backdrop() {
        let (ctx, mut s, mut e) = app();
        let key = |key| -> Vec<Event> {
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .into()
        };
        let selected = |nodes: &[Node]| -> Vec<String> {
            nodes
                .iter()
                .filter(|n| n.id.starts_with("palette.row[") && n.fill.is_some())
                .map(|n| n.text.clone().unwrap())
                .collect()
        };
        frame(&ctx, &mut s, &mut e, vec![]);
        s.act(Action::TogglePalette);
        assert!(!s.focus);
        frame(&ctx, &mut s, &mut e, vec![]);
        frame(&ctx, &mut s, &mut e, vec![Event::Text("numbers".into())]);
        assert_eq!(s.palette.as_ref().unwrap().query, "numbers");
        // The list follows the query from the next frame.
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        assert_eq!(selected(&nodes), ["Line numbers: Absolute"]);
        assert!(!nodes.iter().any(|n| n.id.starts_with("palette.group")));
        let nodes = frame(&ctx, &mut s, &mut e, key(Key::ArrowDown));
        assert_eq!(selected(&nodes), ["Line numbers: Relative"]);
        let nodes = frame(&ctx, &mut s, &mut e, key(Key::ArrowDown));
        assert_eq!(selected(&nodes), ["Line numbers: Absolute"], "wraps");
        // Pointing at the other row selects it; Enter runs it.
        let other = centre(node(&nodes, "palette.row[1]"));
        frame(&ctx, &mut s, &mut e, vec![Event::PointerMoved(other)]);
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        assert_eq!(selected(&nodes), ["Line numbers: Relative"]);
        s.settings.line_numbers = cpp_tutor_app::settings::LineNumbers::Absolute;
        frame(&ctx, &mut s, &mut e, key(Key::Enter));
        assert!(s.palette.is_none());
        assert_eq!(
            s.settings.line_numbers,
            cpp_tutor_app::settings::LineNumbers::Relative
        );
        assert!(s.focus, "closing gives the editor its focus back");
        // No match: the empty state.
        s.act(Action::TogglePalette);
        frame(&ctx, &mut s, &mut e, vec![]);
        frame(&ctx, &mut s, &mut e, vec![Event::Text("zzzq".into())]);
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        assert_eq!(
            node(&nodes, "palette.empty").text.as_deref(),
            Some("No matching commands")
        );
        // Esc closes; so does a click on the backdrop.
        frame(&ctx, &mut s, &mut e, key(Key::Escape));
        assert!(s.palette.is_none());
        s.act(Action::TogglePalette);
        frame(&ctx, &mut s, &mut e, vec![]);
        click(&ctx, &mut s, &mut e, pos2(20., H - 20.), 1);
        assert!(s.palette.is_none(), "the backdrop closes");
    }

    /// A pointer resting over the list never selects: rows that open or
    /// move under it stay unselected (the site's `onMouseEnter` fires only
    /// when the pointer moves), so the selection is row 0 after opening and
    /// after typing. Moving onto a row still selects it.
    #[test]
    fn resting_pointer_does_not_select_palette_rows() {
        let (ctx, mut s, mut e) = app();
        let selected = |nodes: &[Node]| -> Vec<String> {
            nodes
                .iter()
                .filter(|n| n.id.starts_with("palette.row[") && n.fill.is_some())
                .map(|n| n.id.clone())
                .collect()
        };
        frame(&ctx, &mut s, &mut e, vec![]);
        s.act(Action::TogglePalette);
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        let row2 = centre(node(&nodes, "palette.row[2]"));
        // Put the pointer on row 2, then close and reopen under it.
        frame(&ctx, &mut s, &mut e, vec![Event::PointerMoved(row2)]);
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        assert_eq!(
            selected(&nodes),
            ["palette.row[2]"],
            "moving onto a row selects it"
        );
        s.act(Action::ClosePalette);
        frame(&ctx, &mut s, &mut e, vec![]);
        s.act(Action::TogglePalette);
        frame(&ctx, &mut s, &mut e, vec![]);
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        assert_eq!(
            selected(&nodes),
            ["palette.row[0]"],
            "opening under a resting pointer"
        );
        // Typing: the list changes under the resting pointer.
        frame(&ctx, &mut s, &mut e, vec![Event::Text("e".into())]);
        frame(&ctx, &mut s, &mut e, vec![]);
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        assert_eq!(
            selected(&nodes),
            ["palette.row[0]"],
            "typing under a resting pointer"
        );
        // The next move, even within the row now under the pointer, enters it.
        let under = nodes
            .iter()
            .find(|n| {
                n.id.starts_with("palette.row[")
                    && (n.rect[1]..n.rect[1] + n.rect[3]).contains(&row2.y)
            })
            .map(|n| n.id.clone())
            .unwrap();
        frame(
            &ctx,
            &mut s,
            &mut e,
            vec![Event::PointerMoved(row2 + vec2(3., 0.))],
        );
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        assert_eq!(selected(&nodes), [under]);
        // Moving onto another row selects it.
        let row1 = centre(node(&nodes, "palette.row[1]"));
        frame(&ctx, &mut s, &mut e, vec![Event::PointerMoved(row1)]);
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        assert_eq!(selected(&nodes), ["palette.row[1]"]);
    }
}
