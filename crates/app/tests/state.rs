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
        Default::default()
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
    assert_eq!(state.panels.view, View::CallTree);
    state.act(Action::ToggleTree);
    assert_eq!(state.panels.view, View::Memory);
    for id in ["call-log", "show-graph", "show-memory"] {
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

// ---- Panels in the site's arrangement (UI parity Task 10) ---------------

mod panels {
    use cpp_tutor_app::{
        keymap::{resolve_shortcut, Action, KeyDescriptor, ShortcutContext},
        state::{AppState, Found, Panels, TreeMode, View},
    };

    /// `App.tsx`: the strip is Memory | Call Tree, Memory selected, and a
    /// click on a tab switches the panel.
    #[test]
    fn tabs_are_memory_and_call_tree() {
        let mut p = Panels::default();
        assert_eq!(p.tabs(), vec![View::Memory, View::CallTree]);
        assert_eq!(p.view, View::Memory);
        p.open(View::CallTree);
        assert_eq!(p.view, View::CallTree);
        assert_eq!(p.tree_mode, TreeMode::Tree);
    }

    /// `graphAvailable`: the Graph tab exists only for a graph-shaped
    /// program; without it, asking for Graph changes nothing.
    #[test]
    fn graph_tab_only_when_graph_detected() {
        let mut p = Panels::default();
        p.open(View::Graph);
        assert_eq!(p.view, View::Memory);
        p.found = Found {
            graph: true,
            recursion: false,
        };
        assert_eq!(p.tabs(), vec![View::Memory, View::CallTree, View::Graph]);
        p.open(View::Graph);
        assert_eq!(p.view, View::Graph);
    }

    /// The yellow `tab-dot` marks Call Tree on a recursive trace until the
    /// tab is first opened, and never comes back.
    #[test]
    fn tree_dot_until_call_tree_seen() {
        let mut p = Panels::default();
        assert!(!p.tree_dot(), "no dot on a non-recursive trace");
        p.found.recursion = true;
        assert!(p.tree_dot());
        p.open(View::CallTree);
        assert!(!p.tree_dot());
        p.open(View::Memory);
        assert!(!p.tree_dot());
    }

    /// `shortcuts/keymap.ts`: plain `t` (no repeat, no modifiers, not while
    /// typing) in trace mode is `toggleTree`, which opens Call Tree from
    /// Memory and returns to Memory from any other tab.
    #[test]
    fn t_follows_site_keymap() {
        let trace = ShortcutContext {
            trace: true,
            ..Default::default()
        };
        let t = KeyDescriptor {
            key: "t",
            ..Default::default()
        };
        assert_eq!(resolve_shortcut(&t, &trace), Some(Action::ToggleTree));
        for (k, c) in [
            (KeyDescriptor { repeat: true, ..t }, trace),
            (KeyDescriptor { shift: true, ..t }, trace),
            (KeyDescriptor { meta: true, ..t }, trace),
            (t, ShortcutContext::default()),
            (
                t,
                ShortcutContext {
                    editable: true,
                    ..trace
                },
            ),
        ] {
            assert_eq!(resolve_shortcut(&k, &c), None);
        }
        let ctx = eframe::egui::Context::default();
        let mut s = AppState::new(&ctx, true);
        s.act(Action::ToggleTree);
        assert_eq!(s.panels.view, View::CallTree);
        s.act(Action::ToggleTree);
        assert_eq!(s.panels.view, View::Memory);
        s.panels.found.graph = true;
        s.panels.open(View::Graph);
        s.act(Action::ToggleTree);
        assert_eq!(s.panels.view, View::Memory, "Graph returns to Memory");
    }
}

/// Panels drawn over a real recording (Docker): one frame's scene at
/// 1440 × 900 with the trace at a chosen step.
mod traced {
    use cpp_tutor_app::{
        keymap::Action,
        run::{RunEvent, RunState},
        scene::SceneRecorder,
        state::{AppState, View},
        views::{editor_pane::Editor, root},
    };
    use eframe::egui::{pos2, vec2, Context, Event, Key, Modifiers, PointerButton, RawInput, Rect};
    use layout::scene::Node;
    use std::{sync::Arc, time::Instant};

    fn docker() -> bool {
        std::env::var_os("CPP_TUTOR_DOCKER").is_some()
    }
    struct App {
        ctx: Context,
        s: AppState,
        e: Editor,
        size: eframe::egui::Vec2,
    }
    impl App {
        fn open(fixture: &str) -> App {
            Self::open_path(&format!(
                "{}/../../tests/fixtures/{fixture}.cpp",
                env!("CARGO_MANIFEST_DIR")
            ))
        }
        fn open_path(path: &str) -> App {
            let ctx = Context::default();
            let mut s = AppState::new(&ctx, true);
            s.source = std::fs::read_to_string(path).unwrap();
            let rec = runner::record_compat(&s.source, runner::Lang::Cpp, "").unwrap();
            let session = Arc::new(engine::Session::open(&rec).unwrap());
            s.run = RunState::Indexing;
            s.dispatch(RunEvent::Indexed(Ok(session)));
            let mut app = App {
                ctx,
                s,
                e: Editor::default(),
                size: vec2(1440., 900.),
            };
            let t = Instant::now();
            while !app.s.panels.ready {
                app.frame(vec![]);
                assert!(t.elapsed().as_secs() < 60, "analysis never finished");
            }
            app
        }
        fn session(&self) -> Arc<engine::Session> {
            self.s.run.session().unwrap().clone()
        }
        fn frame(&mut self, events: Vec<Event>) -> Vec<Node> {
            self.s.scene = SceneRecorder::on();
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), self.size)),
                events,
                ..Default::default()
            };
            let (s, e) = (&mut self.s, &mut self.e);
            let _ = self.ctx.run(input, |ctx| {
                s.poll(ctx);
                root::show(ctx, s, e)
            });
            self.s.scene.take()
        }
        /// Frames until the scene settles (background decodes).
        fn settle(&mut self) -> Vec<Node> {
            let mut last = vec![];
            for _ in 0..12 {
                last = self.frame(vec![]);
            }
            last
        }
        fn click(&mut self, id: &str) -> Vec<Node> {
            let nodes = self.settle();
            let n = node(&nodes, id);
            let at = pos2(n.rect[0] + n.rect[2] / 2., n.rect[1] + n.rect[3] / 2.);
            self.frame(vec![Event::PointerMoved(at)]);
            for pressed in [true, false] {
                self.frame(vec![Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
            self.settle()
        }
        /// Wheels over `id`'s centre, `delta` in points (content moves by
        /// it), and lets the smoothing finish.
        fn wheel(&mut self, id: &str, delta: eframe::egui::Vec2) -> Vec<Node> {
            let nodes = self.settle();
            let n = node(&nodes, id);
            let at = pos2(n.rect[0] + n.rect[2] / 2., n.rect[1] + n.rect[3] / 2.);
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![Event::MouseWheel {
                unit: eframe::egui::MouseWheelUnit::Point,
                delta,
                modifiers: Modifiers::NONE,
            }]);
            for _ in 0..8 {
                self.settle();
            }
            self.settle()
        }
        fn key(&mut self, key: Key) -> Vec<Node> {
            for pressed in [true, false] {
                self.frame(vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]);
            }
            self.settle()
        }
    }
    fn node<'a>(nodes: &'a [Node], id: &str) -> &'a Node {
        nodes
            .iter()
            .find(|n| n.id == id)
            .unwrap_or_else(|| panic!("no {id}"))
    }
    fn find<'a>(nodes: &'a [Node], id: &str) -> Option<&'a Node> {
        nodes.iter().find(|n| n.id == id)
    }

    /// `App.tsx`: on the faulting step the UB panel sits between the stdout
    /// divider and the tabs, full width, and says the step the desktop's own
    /// trace is at ("step N", N the 0-based index, as the site counts).
    #[test]
    #[ignore = "requires a recording"]
    fn ub_panel_above_memory() {
        if !docker() {
            return;
        }
        let mut app = App::open("ub/invalid-read");
        let s = app.session();
        let fault = (0..s.rows()).find(|&i| s.error_at(i).is_some()).unwrap();
        let nodes = app.settle();
        assert!(find(&nodes, "ub").is_none(), "no panel before the fault");
        app.s.player.goto(fault);
        let nodes = app.settle();
        let (ub, tabs, div) = (
            node(&nodes, "ub"),
            node(&nodes, "tabs"),
            node(&nodes, "divider.stdout"),
        );
        assert!((ub.rect[1] - (div.rect[1] + div.rect[3])).abs() < 0.01);
        assert!((ub.rect[1] + ub.rect[3] - tabs.rect[1]).abs() < 0.01);
        assert_eq!(ub.rect[0], tabs.rect[0]);
        assert_eq!(ub.rect[2], tabs.rect[2]);
        assert_eq!(
            node(&nodes, "ub.step").text.as_deref(),
            Some(format!("step {fault}").as_str())
        );
        assert_eq!(
            node(&nodes, "ub.title").text.as_deref(),
            Some("INVALID READ")
        );
        assert!(find(&nodes, "ub.stopped").is_some());
    }

    /// `NodeDetail`: "called at step E · returned at step X" in the
    /// desktop's own trace steps (0-based, as the site prints them).
    #[test]
    #[ignore = "requires a recording"]
    fn call_detail_counts_the_desktops_own_steps() {
        if !docker() {
            return;
        }
        let mut app = App::open("recursion/fib");
        app.s.act(Action::ToggleTree);
        assert_eq!(app.s.panels.view, View::CallTree);
        let before = app.s.player.index;
        let nodes = app.click("tree.node[3]");
        assert_eq!(app.s.player.index, before, "a click never moves the step");
        let tree = app.session();
        let n = tree
            .call_tree()
            .nodes
            .iter()
            .find(|n| n.id == 3)
            .unwrap()
            .clone();
        let want = format!(
            "called at step {} · returned at step {}",
            n.enter_step,
            n.exit_step.unwrap()
        );
        assert_eq!(
            node(&nodes, "detail.steps").text.as_deref(),
            Some(want.as_str())
        );
        let nodes = app.key(Key::Escape);
        assert!(find(&nodes, "detail").is_none(), "Esc closes the detail");
        assert!(app.s.trace(), "…without stopping the trace");
    }

    /// The heap-tree popup: opened by the queue's ⇄ tree chip, docked 8px
    /// from the window's bottom-right over everything (z 40), edges painted
    /// before the nodes (the site's nested `z-index: 1`); Esc closes it.
    #[test]
    #[ignore = "requires a recording"]
    fn heap_tree_opens_as_popup_and_esc_closes() {
        if !docker() {
            return;
        }
        let mut app = App::open("stl/adaptor");
        let s = app.session();
        let step = (0..s.rows()).rev().find(|&i| s.row(i).line == 7).unwrap();
        app.s.player.goto(step);
        let nodes = app.click("frame[0:main]/pq/chip");
        assert!(app.s.panels.heap.is_some());
        let h = node(&nodes, "heaptree");
        assert_eq!(h.z, 40);
        assert!((h.rect[0] + h.rect[2] - 1432.).abs() < 0.01);
        assert!((h.rect[1] + h.rect[3] - 892.).abs() < 0.01);
        assert_eq!(
            node(&nodes, "heaptree.step").text.as_deref(),
            Some(format!("step {step}").as_str())
        );
        let pos = |id: &str| nodes.iter().position(|n| n.id == id).unwrap();
        assert!(
            pos("heaptree.edge[0]") < pos("heaptree/[0]"),
            "nodes paint over edges"
        );
        assert!(nodes
            .iter()
            .filter(|n| n.id.starts_with("heaptree"))
            .all(|n| n.z == 40));
        let nodes = app.key(Key::Escape);
        assert!(app.s.panels.heap.is_none());
        assert!(find(&nodes, "heaptree").is_none());
        assert!(app.s.trace(), "Esc closed the popup, not the trace");
    }

    /// `GraphPanel`: the Graph tab appears for a graph program; clicking a
    /// node says "node N — inspected at step S" (S the desktop's own index).
    #[test]
    #[ignore = "requires a recording"]
    fn graph_detail_names_node_and_step() {
        if !docker() {
            return;
        }
        let mut app = App::open("graph/shortestPathDAG");
        assert!(app.s.panels.found.graph);
        assert!(
            find(&app.settle(), "ub").is_none(),
            "no UB panel on a clean program"
        );
        let s = app.session();
        let at = s.find_point(94, engine::steps::Event::StepLine, 2).unwrap();
        app.s.player.goto(at);
        let nodes = app.click("tabs.graph");
        assert_eq!(app.s.panels.view, View::Graph);
        assert!(find(&nodes, "graph.view.auto").is_some());
        let nodes = app.click("graph.node[2]");
        let step = app.s.player.index;
        let want = format!("node 2 — inspected at step {step}");
        assert_eq!(
            node(&nodes, "graph.detail.text").text.as_deref(),
            Some(want.as_str())
        );
        let nodes = app.click("graph.detail.close");
        assert!(find(&nodes, "graph.detail").is_none());
    }

    /// `MemoryView`: a confirmed shape draws as a `ShapePanel` at the top of
    /// the heap pane in place of its raw cells (`applyShapes`), pointers end
    /// at its nodes, and a node click opens the detail (its cell and the
    /// step it was allocated at, in the desktop's own steps); Esc closes it
    /// without stopping the trace, and `raw` brings the cells back.
    #[test]
    #[ignore = "requires a recording"]
    fn shapes_render_in_heap_pane() {
        if !docker() {
            return;
        }
        let mut app = App::open("shapes/tree-insert");
        let s = app.session();
        let at = s.find_point(28, engine::steps::Event::StepLine, 1).unwrap();
        app.s.player.goto(at);
        let nodes = app.settle();
        let (heap, panel) = (node(&nodes, "heap.title"), node(&nodes, "shapes[TreeNode]"));
        assert!((panel.rect[1] - (heap.rect[1] + heap.rect[3] + 10.)).abs() < 0.01);
        assert_eq!(
            node(&nodes, "shapes[TreeNode].title").text.as_deref(),
            Some("TreeNode ×5")
        );
        assert!(
            !nodes.iter().any(|n| n.id.starts_with("heap[")),
            "consumed cells are hidden"
        );
        assert_eq!(
            node(&nodes, "conn[frame[0:main]/root]").text.as_deref(),
            Some("shapes[TreeNode].node[0]")
        );
        let nodes = app.click("shapes[TreeNode].node[0]");
        assert!(find(&nodes, "shapes[TreeNode].node[0].outline").is_some());
        let info = s.shape_info();
        let first = info.first_seen.values().min().unwrap();
        assert_eq!(
            node(&nodes, "shapes[TreeNode].detail.steps")
                .text
                .as_deref(),
            Some(format!("allocated at step {first}").as_str())
        );
        assert!(find(&nodes, "shapes[TreeNode].detail/[0]/left").is_some());
        let nodes = app.key(Key::Escape);
        assert!(find(&nodes, "shapes[TreeNode].detail").is_none());
        assert!(app.s.trace());
        let nodes = app.click("shapes[TreeNode].raw");
        assert!(find(&nodes, "shapes[TreeNode]").is_none());
        assert!(
            find(&nodes, "heap[0]").is_some(),
            "raw shows the cells again"
        );
        assert_eq!(
            node(&nodes, "heap.shapes-off").text.as_deref(),
            Some("▸ shape view off for TreeNode — restore")
        );
        let nodes = app.click("heap.shapes-off");
        assert!(find(&nodes, "shapes[TreeNode]").is_some());
        assert!(find(&nodes, "heap.shapes-off").is_none());
    }

    /// `MemoryCell` → `DpTablePanel`: a promoted table draws in place of its
    /// cell, its cells 36px squares shaded `color-mix(yellow heat·55%,
    /// panel)` by the desktop's own write steps, unwritten ones at 0.3; a
    /// cell click opens the detail (Esc closes it, the trace runs on), and
    /// `raw` returns the plain cell with a `dp` chip.
    #[test]
    #[ignore = "requires a recording"]
    fn dp_promoted_cell_renders_inline_in_memory() {
        use cpp_tutor_app::views::dp_panel::heat_fill;
        if !docker() {
            return;
        }
        let mut app = App::open("dp/coin-change");
        let s = app.session();
        let at = s
            .find_point(11, engine::steps::Event::StepLine, 16)
            .unwrap();
        app.s.player.goto(at);
        let nodes = app.settle();
        let panel = node(&nodes, "frame[0:main]/dp");
        assert_eq!(
            node(&nodes, "frame[0:main]/dp/mode").text.as_deref(),
            Some("bottom-up")
        );
        assert_eq!(
            node(&nodes, "frame[0:main]/dp/chip.heat").text.as_deref(),
            Some("heat: writes")
        );
        assert!(
            find(&nodes, "frame[0:main]/dp/chip").is_none(),
            "no head chip: the panel has raw"
        );
        let c = s.dp().promote(&s.dp().dp_candidates()[0].cell_id).unwrap();
        let view = s.dp().dp_view(&s, &c, at);
        for (k, v) in view.cells.iter().enumerate() {
            let n = node(&nodes, &format!("frame[0:main]/dp/[{k}]"));
            assert_eq!((n.rect[2], n.rect[3]), (36., 36.));
            assert!(n.rect[1] > panel.rect[1]);
            let (shade, opacity) = match v.write_step {
                Some(w) => ((w as f32 / view.max_write_step as f32).max(0.25), 1.),
                None => (0., 0.3),
            };
            assert_eq!(n.opacity, opacity, "[{k}]");
            assert_eq!(
                n.fill,
                Some(cpp_tutor_app::scene::css(heat_fill(shade))),
                "[{k}]"
            );
        }
        let nodes = app.click("frame[0:main]/dp/[3]");
        let w = view.cells[3].write_step.unwrap();
        let text = node(&nodes, "frame[0:main]/dp/detail")
            .text
            .clone()
            .unwrap();
        assert!(
            text.starts_with(&format!("dp[3] = 1 written at step {w} ")),
            "{text}"
        );
        assert!(
            find(&nodes, "frame[0:main]/dp/[0].inset").is_some(),
            "the cone's operand"
        );
        let nodes = app.key(Key::Escape);
        assert!(find(&nodes, "frame[0:main]/dp/detail").is_none());
        assert!(app.s.trace());
        let nodes = app.click("frame[0:main]/dp/chip.raw");
        assert!(find(&nodes, "frame[0:main]/dp/mode").is_none());
        assert_eq!(
            node(&nodes, "frame[0:main]/dp/chip").text.as_deref(),
            Some("⇄ dp")
        );
    }

    fn inside(n: &Node, r: &Node) -> bool {
        n.rect[0] >= r.rect[0] - 0.5
            && n.rect[1] >= r.rect[1] - 0.5
            && n.rect[0] + n.rect[2] <= r.rect[0] + r.rect[2] + 0.5
            && n.rect[1] + n.rect[3] <= r.rect[1] + r.rect[3] + 0.5
    }

    /// `.ub-panel { max-height: 40%; overflow: auto }`: cut short in a low
    /// window, the panel scrolls to its last line.
    #[test]
    #[ignore = "requires a recording"]
    fn ub_panel_scrolls_when_cut_short() {
        if !docker() {
            return;
        }
        let mut app = App::open("ub/invalid-read");
        app.size = vec2(1440., 420.);
        let s = app.session();
        let fault = (0..s.rows()).find(|&i| s.error_at(i).is_some()).unwrap();
        app.s.player.goto(fault);
        let nodes = app.settle();
        let ub = node(&nodes, "ub").clone();
        let before = node(&nodes, "ub.stopped").clone();
        assert!(!inside(&before, &ub), "the note starts cut off");
        let nodes = app.wheel("ub", vec2(0., -2000.));
        let after = node(&nodes, "ub.stopped");
        assert!(after.rect[1] < before.rect[1]);
        assert!(
            inside(after, node(&nodes, "ub")),
            "{:?} in {:?}",
            after.rect,
            ub.rect
        );
    }

    /// `.shape-scroll { overflow: auto }`: every node of a long list can be
    /// scrolled into the panel, and the arrow into the list follows it.
    #[test]
    #[ignore = "requires a recording"]
    fn shape_canvas_scrolls_to_every_node() {
        if !docker() {
            return;
        }
        let mut app = App::open_path(&format!(
            "{}/tests/data/list-12.cpp",
            env!("CARGO_MANIFEST_DIR")
        ));
        let s = app.session();
        // The step with the most list nodes drawn.
        let count = |nodes: &[Node]| {
            nodes
                .iter()
                .filter(|n| {
                    n.id.starts_with("shapes[")
                        && n.id.contains(".node[")
                        && !n.id.ends_with(".outline")
                })
                .count()
        };
        let mut best = (0, 0);
        for step in (0..s.rows()).step_by(3) {
            app.s.player.goto(step);
            let n = count(&app.settle());
            if n > best.1 {
                best = (step, n);
            }
        }
        app.s.player.goto(best.0);
        let nodes = app.settle();
        let panel_id = nodes
            .iter()
            .find(|n| n.id.starts_with("shapes[") && !n.id.contains('.'))
            .unwrap()
            .id
            .clone();
        let ids: Vec<String> = nodes
            .iter()
            .filter(|n| {
                n.id.starts_with(&format!("{panel_id}.node[")) && !n.id.ends_with(".outline")
            })
            .map(|n| n.id.clone())
            .collect();
        let seen = |nodes: &[Node], id: &str| inside(node(nodes, id), node(nodes, &panel_id));
        let hidden: Vec<_> = ids.iter().filter(|id| !seen(&nodes, id)).cloned().collect();
        assert!(!hidden.is_empty(), "the list overflows its panel at 1440");
        let a = app.wheel(&panel_id, vec2(-4000., -4000.));
        let b = app.wheel(&panel_id, vec2(4000., 4000.));
        for id in &ids {
            assert!(seen(&a, id) || seen(&b, id), "{id} is never reachable");
        }
    }

    /// `.dp-headed { max-width: 100%; max-height: 60vh; overflow: auto }`: a
    /// wide 2-D table stays inside its panel and the stack pane, scrolls,
    /// and only the cells in view are drawn (14px pitch, an 11×41 grid).
    #[test]
    #[ignore = "requires a recording"]
    fn wide_dp_table_scrolls_inside_its_panel() {
        if !docker() {
            return;
        }
        let mut app = App::open_path(&format!(
            "{}/tests/data/lcs-wide.cpp",
            env!("CARGO_MANIFEST_DIR")
        ));
        let s = app.session();
        // The last step with the whole table written and still live.
        let step = s.find_point(22, engine::steps::Event::StepLine, 1).unwrap();
        app.s.player.goto(step);
        let nodes = app.settle();
        let panel = node(&nodes, "frame[0:main]/dp").clone();
        let stack = node(&nodes, "stack");
        assert!(panel.rect[0] + panel.rect[2] <= stack.rect[0] + stack.rect[2] + 0.5);
        let cells: Vec<&Node> = nodes
            .iter()
            .filter(|n| n.id.starts_with("frame[0:main]/dp/[") && !n.id.contains('.'))
            .collect();
        assert!(!cells.is_empty());
        for c in &cells {
            assert_eq!(c.rect[2], 14.);
            assert!(
                c.rect[0] < panel.rect[0] + panel.rect[2],
                "{} drawn past the panel",
                c.id
            );
        }
        // Culled: only the columns the .dp-headed view spans (from the sticky
        // row heads at its left to the panel's edge, at most; plus a partly
        // visible one each side), never all 451 cells.
        let view_left = node(&nodes, "frame[0:main]/dp/row[0]").rect[0];
        let view_w = panel.rect[0] + panel.rect[2] - view_left;
        let fit = ((view_w / 14.).ceil() as usize + 1) * 11;
        assert!(
            cells.len() <= fit && cells.len() < 11 * 41,
            "{} cells drawn, {fit} fit",
            cells.len()
        );
        assert!(
            find(&nodes, "frame[0:main]/dp/col[40]").is_none(),
            "the last column starts out of view"
        );
        let first = cells[0].id.clone();
        let x0 = cells[0].rect[0];
        let nodes = app.wheel("frame[0:main]/dp/[1][1]", vec2(-300., 0.));
        let moved = nodes.iter().find(|n| n.id == first).map(|n| n.rect[0]);
        assert!(moved.is_none_or(|x| x < x0), "the grid scrolls left");
        assert!(
            find(&nodes, "frame[0:main]/dp/col[40]").is_some(),
            "the last column comes into view"
        );
        assert!(
            find(&nodes, "frame[0:main]/dp/row[0]").is_some(),
            "row heads stick"
        );
    }
}
