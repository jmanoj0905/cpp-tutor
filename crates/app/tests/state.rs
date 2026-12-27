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
fn dropping_background_work_stops_it() {
    use cpp_tutor_app::state::Background;
    use std::time::Duration;
    let (tx, stopped) = std::sync::mpsc::channel();
    let task = Background::<()>::stoppable(move |stop| {
        while !stop.is_set() {
            std::thread::sleep(Duration::from_millis(1));
        }
        tx.send(()).unwrap();
        None
    });
    assert!(stopped.recv_timeout(Duration::from_millis(20)).is_err());
    drop(task);
    // Room for a slow machine; `long_runs.rs` holds the real limit.
    assert!(stopped.recv_timeout(Duration::from_secs(2)).is_ok());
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

    /// The top bar names the program and its language, and its one solid
    /// button is what comes next: Visualize, Stop, or Edit code.
    #[test]
    fn topbar_names_the_file_and_the_next_thing_to_do() {
        let (ctx, mut s, mut e) = app();
        frame(&ctx, &mut s, &mut e, vec![]);
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        let text = |nodes: &[Node], id: &str| node(nodes, id).text.clone().unwrap();
        assert_eq!(text(&nodes, "topbar.file"), "untitled");
        assert_eq!(text(&nodes, "topbar.run"), "Visualize");
        assert!(!nodes.iter().any(|n| n.id == "topbar.hint"));
        s.path = Some("/tmp/somewhere/two-sum.cpp".into());
        s.source.push(' ');
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        assert_eq!(text(&nodes, "topbar.file"), "two-sum.cpp ●");
        // The language switch.
        let c = centre(node(&nodes, "topbar.c"));
        click(&ctx, &mut s, &mut e, c, 1);
        assert_eq!(s.lang, Lang::C);
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        assert_eq!(node(&nodes, "topbar.c").font.unwrap().weight, 700);
        assert_eq!(node(&nodes, "topbar.cpp").font.unwrap().weight, 400);
        // Help, and nothing to run.
        let help = centre(node(&nodes, "topbar.help"));
        click(&ctx, &mut s, &mut e, help, 1);
        assert!(s.help);
        s.help = false;
        s.source.clear();
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        assert_eq!(node(&nodes, "topbar.run").opacity, 0.35);
        // Recording: the button stops it, and nothing else is to be had.
        s.run = RunState::Recording;
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        assert!(text(&nodes, "topbar.hint").starts_with("Recording… "));
        assert_eq!(text(&nodes, "topbar.run"), "Stop");
        for id in ["topbar.open", "topbar.cpp"] {
            assert_eq!(node(&nodes, id).opacity, 0.35, "{id}");
            let at = centre(node(&nodes, id));
            click(&ctx, &mut s, &mut e, at, 1);
        }
        assert!(s.run.busy() && s.lang == Lang::C && s.file_request.is_none());
        let stop = centre(node(&nodes, "topbar.run"));
        click(&ctx, &mut s, &mut e, stop, 1);
        assert!(matches!(s.run, RunState::Cancelled));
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
        for id in ["open", "save", "save-as", "lang-c", "lang-cpp"] {
            assert!(menu_ids.contains(&id), "{id} not in the menu bar");
            assert!(palette(&s, false).contains(&id), "{id} not in the palette");
            // The language belongs to the recording while there is one.
            let playing = !id.starts_with("lang");
            assert_eq!(palette(&s, true).contains(&id), playing, "{id}");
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
        assert_eq!((s.file_request.take(), s.lang), (None, Lang::Cpp));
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
                "paste",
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
            (
                hint("font-M"),
                hint("font-S"),
                hint("ln-rel"),
                hint("ln-abs")
            ),
            ("✔", "", "", "✔")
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
    /// panel does not; it lists every shortcut.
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
                "⌘Enter",
                "→ / ←",
                "↓ / ↑",
                "⇧→ / ⇧←",
                "Home / End",
                "Esc",
                "T",
                "⌘O / ⌘S / ⇧⌘S",
                "⌘K / ?",
                "⌘+ / ⌘- / ⌘0",
                "⌘Q"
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
    /// a double click puts it back at 50 %. The start screen fills the
    /// right column.
    #[test]
    fn divider_drags_clamped_and_double_click_resets() {
        let (ctx, mut s, mut e) = app();
        s.focus = false;
        let nodes = frame(&ctx, &mut s, &mut e, vec![]);
        let d = node(&nodes, "divider");
        assert_eq!(d.rect, [720., 44., 6., 856.]);
        assert_eq!(node(&nodes, "start").rect, [726., 44., 714., 856.]);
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

/// What the tabs say while a run's analyses are out, over a recording kept
/// with the engine's tests.
mod notice {
    use cpp_tutor_app::{
        run::{RunEvent, RunState},
        scene::SceneRecorder,
        state::{AppState, Background, Found, Notice, Panels},
        views::{editor_pane::Editor, root},
    };
    use eframe::egui::{
        epaint::ClippedShape, pos2, vec2, Context, Event, RawInput, Rect, Shape, Vec2,
    };
    use layout::scene::Node;
    use runner::{EnvStatus, Limits, Recording};
    use std::{
        fs,
        io::Read,
        path::Path,
        sync::{mpsc, Arc},
        time::{Duration, Instant},
    };

    const ANALYSING: &str = "Analysing…";
    const FAILED: &str = "Analysis failed";

    /// Work that ends when the sender goes.
    fn unfinished() -> (Background<Found>, mpsc::Sender<()>) {
        let (go, wait) = mpsc::channel::<()>();
        let work = Background::start(move || {
            let _ = wait.recv();
            Found::default()
        });
        (work, go)
    }
    fn failed() -> Background<Found> {
        let mut work = Background::stoppable(|_| None);
        let t = Instant::now();
        while !work.failed {
            assert!(t.elapsed() < Duration::from_secs(5));
            std::thread::yield_now();
            work.poll();
        }
        work
    }

    #[test]
    fn the_notice_waits_300_ms() {
        let began = Instant::now();
        let after = |ms| began + Duration::from_millis(ms);
        let (work, _go) = unfinished();
        let mut p = Panels {
            work: Some(work),
            began: Some(began),
            ..Default::default()
        };
        assert_eq!(p.notice(after(0)), None);
        assert_eq!(p.notice(after(299)), None);
        assert_eq!(p.notice(after(300)), Some(Notice::Analysing));
        p.ready = true;
        assert_eq!(p.notice(after(300)), None);
        p.ready = false;
        p.work = Some(failed());
        assert_eq!(p.notice(after(0)), Some(Notice::Failed));
        assert_eq!(p.notice(after(300)), Some(Notice::Failed));
        p.work = None;
        assert_eq!(p.notice(after(300)), None);
    }

    struct App {
        ctx: Context,
        s: AppState,
        e: Editor,
        size: Vec2,
    }
    impl App {
        /// A finished run in Memory with no analysis in, and none running.
        fn open(size: Vec2) -> App {
            let data = |name: &str| {
                let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../engine/tests/data")
                    .join(name);
                let mut out = Vec::new();
                flate2::read::GzDecoder::new(fs::File::open(path).unwrap())
                    .read_to_end(&mut out)
                    .unwrap();
                out
            };
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("app-notice-{}-{n}", std::process::id()));
            fs::create_dir(&dir).unwrap();
            let source = include_str!("../../../tests/equivalence/loops_returns.cpp");
            let (exe, log) = (dir.join("usercode.exe"), dir.join("run.tlog"));
            fs::write(dir.join("usercode.cpp"), source).unwrap();
            fs::write(&exe, data("loops_returns.exe.gz")).unwrap();
            fs::write(&log, data("loops_returns.tlog.gz")).unwrap();
            let session = engine::Session::open(&Recording {
                dir: dir.clone(),
                exe,
                log,
                compile_error: None,
                end_error: None,
                stages: None,
                limits: Limits::legacy(),
                stopped: None,
            });
            fs::remove_dir_all(&dir).unwrap();
            let ctx = Context::default();
            ctx.style_mut(|s| s.interaction.tooltip_delay = 0.);
            let mut s = AppState::new(&ctx, true);
            s.source = source.into();
            s.run = RunState::Indexing;
            s.dispatch(RunEvent::Indexed(Ok(Arc::new(session.unwrap()))));
            s.env = Some(EnvStatus::Ready);
            s.panels = Panels::default();
            let e = Editor::default();
            App { ctx, s, e, size }
        }
        fn frame(&mut self, events: Vec<Event>) -> (Vec<Node>, Vec<ClippedShape>) {
            self.s.scene = SceneRecorder::on();
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), self.size)),
                events,
                ..Default::default()
            };
            let (s, e) = (&mut self.s, &mut self.e);
            let drawn = self.ctx.run(input, |ctx| root::show(ctx, s, e));
            (self.s.scene.take(), drawn.shapes)
        }
        /// Frames until background decodes are in.
        fn settle(&mut self) -> (Vec<Node>, Vec<ClippedShape>) {
            for _ in 0..12 {
                self.frame(vec![]);
            }
            self.frame(vec![])
        }
        fn work(&mut self, work: Background<Found>) {
            self.s.panels.work = Some(work);
            self.s.panels.began = Instant::now().checked_sub(Duration::from_secs(1));
        }
    }
    fn find<'a>(nodes: &'a [Node], id: &str) -> Option<&'a Node> {
        nodes.iter().find(|n| n.id == id)
    }
    fn right(n: &Node) -> f32 {
        n.rect[0] + n.rect[2]
    }
    /// Where the glyphs of `text` start.
    fn text_at(shapes: &[ClippedShape], text: &str) -> eframe::egui::Pos2 {
        let mut at = shapes.iter().filter_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == text => Some(t.pos),
            _ => None,
        });
        at.next().unwrap_or_else(|| panic!("{text:?} not drawn"))
    }
    fn others(nodes: &[Node]) -> Vec<&Node> {
        nodes
            .iter()
            .filter(|n| n.id != "tabs.analysis" && n.id != "tabs.legend")
            .collect()
    }

    #[test]
    fn the_notice_moves_nothing() {
        for size in [vec2(1440., 900.), vec2(1280., 800.)] {
            let mut app = App::open(size);
            let (without, _) = app.settle();
            assert!(find(&without, "tabs.analysis").is_none());
            let (work, _go) = unfinished();
            for (work, text, color, tip) in [
                (
                    work,
                    ANALYSING,
                    "#555555",
                    "Looking for linked shapes, graphs and tables. You can step through the program meanwhile.",
                ),
                (
                    failed(),
                    FAILED,
                    "#d6322a",
                    "Shapes, graphs and tables are not available for this run.",
                ),
            ] {
                app.work(work);
                let (with, shapes) = app.settle();
                assert_eq!(others(&with), others(&without), "{text} at {size}");
                let n = find(&with, "tabs.analysis").expect("no notice");
                assert_eq!(n.text.as_deref(), Some(text));
                assert!(n.color.as_ref().unwrap().starts_with(color), "{n:?}");
                assert!(n.fill.is_none() && n.border.is_none(), "{n:?}");
                let tab = find(&with, "tabs.calltree").unwrap();
                assert!((n.rect[0] - right(tab) - 12.).abs() < 0.01, "{n:?}");
                let legend = find(&with, "tabs.legend").unwrap();
                assert!(right(n) + 8. <= legend.rect[0], "{n:?} {legend:?}");
                // On the labels' baseline.
                let y = |t| text_at(&shapes, t).y;
                assert_eq!(y(text), y("Call Tree"));
                let on = pos2(n.rect[0] + 5., n.rect[1] + 5.);
                app.frame(vec![Event::PointerMoved(on)]);
                let (_, shapes) = app.settle();
                text_at(&shapes, tip);
                app.frame(vec![Event::PointerGone]);
            }
        }
    }

    #[test]
    fn a_narrow_strip_leaves_the_notice_out() {
        let mut app = App::open(vec2(1280., 800.));
        // With a third tab, and without.
        for graph in [false, true] {
            app.s.panels.found.graph = graph;
            let (work, _go) = unfinished();
            for (work, text) in [(work, ANALYSING), (failed(), FAILED)] {
                app.work(work);
                let mut shown = vec![];
                // The divider goes no further than 0.8.
                for percent in 50..=80 {
                    app.s.settings.split = percent as f32 / 100.;
                    let (nodes, _) = app.frame(vec![]);
                    let n = find(&nodes, "tabs.analysis");
                    shown.push(n.is_some());
                    let Some(n) = n else { continue };
                    let last = if graph { "tabs.graph" } else { "tabs.calltree" };
                    assert!(right(find(&nodes, last).unwrap()) < n.rect[0]);
                    let legend = find(&nodes, "tabs.legend").unwrap();
                    assert!(right(n) + 8. <= legend.rect[0] + 0.01, "{n:?} {legend:?}");
                }
                assert!(shown[0], "{text} fits half the window");
                assert!(!shown[30], "{text} does not fit the narrowest column");
            }
        }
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
            let mut still = 0;
            while still < 12 {
                last = self.frame(vec![]);
                if self.s.frames.computing() {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                } else {
                    still += 1;
                }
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
    /// trace is at ("step N", counted from 1 as the player does).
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
            Some(format!("step {}", fault + 1).as_str())
        );
        assert_eq!(
            node(&nodes, "ub.title").text.as_deref(),
            Some("INVALID READ")
        );
        assert!(find(&nodes, "ub.stopped").is_some());
    }

    /// `NodeDetail`: "called at step E · returned at step X" in the
    /// player's own numbers.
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
            n.enter_step + 1,
            n.exit_step.unwrap() + 1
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
            Some(format!("step {}", step + 1).as_str())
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
    /// node says "node N — inspected at step S" (S the player's number).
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
        let want = format!("node 2 — inspected at step {}", step + 1);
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
            Some(format!("allocated at step {}", first + 1).as_str())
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

    #[test]
    #[ignore = "requires a recording"]
    fn dp_cells_without_a_value_yet_fit_their_box() {
        if !docker() {
            return;
        }
        let mut app = App::open("dp/climb-bottomup");
        for at in [0, 2] {
            app.s.player.goto(at);
            let nodes = app.settle();
            for k in 0..7 {
                let n = node(&nodes, &format!("frame[0:main]/dp/[{k}]"));
                assert_eq!(n.text.as_deref(), Some("?"), "step {at} [{k}]");
            }
        }
        let nodes = app.click("frame[0:main]/dp/[0]");
        let detail = node(&nodes, "frame[0:main]/dp/detail").text.clone();
        assert!(detail.unwrap().contains("<UNINITIALIZED>"));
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
            text.starts_with(&format!("dp[3] = 1 written at step {} ", w + 1)),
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
            "{}/tests/data/list-90.cpp",
            env!("CARGO_MANIFEST_DIR")
        ));
        let s = app.session();
        // The first step seen with the longest list.
        let count = |nodes: &[Node]| -> usize {
            let title = |n: &&Node| n.id.starts_with("shapes[") && n.id.ends_with("].title");
            let title = nodes.iter().find(title).and_then(|n| n.text.as_ref());
            title.map_or(0, |t| t.rsplit('×').next().unwrap().parse().unwrap())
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
        // Nodes outside the panel are culled from the scene, so walk the
        // canvas from one end to the other and collect what comes into view.
        let title = node(&nodes, &format!("{panel_id}.title"))
            .text
            .clone()
            .unwrap();
        let total: usize = title.rsplit('×').next().unwrap().parse().unwrap();
        let seen_in = |nodes: &[Node], into: &mut std::collections::HashSet<String>| {
            let panel = node(nodes, &panel_id).clone();
            for n in nodes {
                if n.id.starts_with(&format!("{panel_id}.node["))
                    && n.id.ends_with(']')
                    && inside(n, &panel)
                {
                    into.insert(n.id.clone());
                }
            }
        };
        let mut seen = std::collections::HashSet::new();
        seen_in(&nodes, &mut seen);
        assert!(seen.len() < total, "the list overflows its panel at 1440");
        let mut frame = app.wheel(&panel_id, vec2(4000., 4000.));
        seen_in(&frame, &mut seen);
        for _ in 0..40 {
            frame = app.wheel(&panel_id, vec2(-120., -120.));
            seen_in(&frame, &mut seen);
        }
        for i in 0..total {
            assert!(
                seen.contains(&format!("{panel_id}.node[{i}]")),
                "node {i} is never reachable: {seen:?}"
            );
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
        // The empty heap now gives the stack the entire memory pane.
        // Constrain that pane so even the minimum-width grid must scroll.
        app.size = vec2(1024., 900.);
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

    // ── Behaviour rows (tests/ui-parity/behaviour.md) closed in Task 12 ──

    fn data(name: &str) -> String {
        format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))
    }
    fn press(app: &mut App, at: eframe::egui::Pos2, pressed: bool) {
        app.frame(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    /// Clicks a point (not a node).
    fn click_at(app: &mut App, at: eframe::egui::Pos2) -> Vec<Node> {
        app.frame(vec![Event::PointerMoved(at)]);
        press(app, at, true);
        press(app, at, false);
        app.settle()
    }
    /// A point in `area` that no node of `ids` covers.
    fn free_point(nodes: &[Node], area: &Node, prefix: &[&str]) -> eframe::egui::Pos2 {
        let [x, y, w, h] = area.rect;
        let mut gy = y + 40.;
        while gy < y + h - 4. {
            let mut gx = x + 4.;
            while gx < x + w - 76. {
                let hit = nodes.iter().any(|n| {
                    prefix.iter().any(|p| n.id.starts_with(p))
                        && gx >= n.rect[0] - 2.
                        && gx <= n.rect[0] + n.rect[2] + 2.
                        && gy >= n.rect[1] - 2.
                        && gy <= n.rect[1] + n.rect[3] + 2.
                });
                if !hit {
                    return pos2(gx, gy);
                }
                gx += 9.;
            }
            gy += 9.;
        }
        panic!("no free point in {}", area.id)
    }

    /// `CallTreePanel`: the whole run is drawn; future calls and the edges
    /// into them are 0.25 ghosts, the current call blue-pale with a 2px
    /// blue border; a returned call reads "label → value"; each box fits
    /// its final label. Selecting a future call preview-lights every call
    /// entered up to it; the selection survives stepping; Esc, × and a
    /// background click each deselect, and none moves the step.
    #[test]
    #[ignore = "requires a recording"]
    fn call_tree_states_ghosts_labels_and_selection() {
        use cpp_tutor_app::{scene::css, theme::Theme};
        use engine::analysis::calls::{final_label, node_state, NodeState};
        if !docker() {
            return;
        }
        let mut app = App::open("recursion/fib");
        app.s.act(Action::ToggleTree);
        let s = app.session();
        let tree = s.call_tree();
        let step = (0..s.rows())
            .find(|&i| {
                let st: Vec<_> = tree.nodes.iter().map(|n| node_state(n, i)).collect();
                [NodeState::Returned, NodeState::Future, NodeState::Current]
                    .iter()
                    .all(|x| st.contains(x))
            })
            .unwrap();
        app.s.player.goto(step);
        let nodes = app.settle();
        for n in &tree.nodes {
            let st = node_state(n, step);
            let b = node(&nodes, &format!("tree.node[{}]", n.id));
            let ghost = if st == NodeState::Future { 0.25 } else { 1. };
            assert_eq!(b.opacity, ghost, "node {} {st:?}", n.id);
            if st == NodeState::Current {
                assert_eq!(b.fill, Some(css(Theme::BLUE_PALE)));
                let border = b.border.as_ref().unwrap();
                assert_eq!((border.width, border.color.clone()), (2., css(Theme::BLUE)));
            }
            let label = node(&nodes, &format!("tree.node[{}].label", n.id));
            let want = if st == NodeState::Returned {
                final_label(n)
            } else {
                n.label.clone()
            };
            assert_eq!(label.text.as_deref(), Some(want.as_str()));
            if st == NodeState::Returned {
                assert!(want.contains(" → "), "{want}");
            }
            let zoom = app.s.panels.calls.camera.zoom;
            let fit = layout::tree::node_width(&final_label(n)) * zoom;
            assert!(
                (b.rect[2] - fit).abs() < 0.02,
                "box {} fits its final label",
                n.id
            );
            if let Some(e) = find(&nodes, &format!("tree.edge[{}]", n.id)) {
                assert_eq!(e.opacity, ghost, "edge into {}", n.id);
            }
        }
        // Preview: the last-entered future call.
        let sel = tree
            .nodes
            .iter()
            .filter(|n| node_state(n, step) == NodeState::Future)
            .max_by_key(|n| n.enter_step)
            .unwrap()
            .clone();
        let nodes = app.click(&format!("tree.node[{}]", sel.id));
        assert_eq!(app.s.player.index, step, "a click never moves the step");
        for n in &tree.nodes {
            if node_state(n, step) == NodeState::Future {
                let o = node(&nodes, &format!("tree.node[{}]", n.id)).opacity;
                assert_eq!(
                    o, 1.,
                    "future call {} entered before the selection is lit",
                    n.id
                );
            }
        }
        let other = tree
            .nodes
            .iter()
            .filter(|n| node_state(n, step) == NodeState::Future)
            .min_by_key(|n| n.enter_step)
            .unwrap()
            .clone();
        app.click(&format!("tree.node[{}]", other.id));
        let nodes = app.settle();
        for n in &tree.nodes {
            if node_state(n, step) == NodeState::Future && n.enter_step > other.enter_step {
                let o = node(&nodes, &format!("tree.node[{}]", n.id)).opacity;
                assert_eq!(
                    o, 0.25,
                    "{} entered after the selection stays a ghost",
                    n.id
                );
            }
        }
        // The selection survives stepping.
        app.s.player.goto(step + 1);
        assert!(find(&app.settle(), "detail").is_some());
        // Esc, the × and a background click each deselect.
        app.key(Key::Escape);
        assert!(find(&app.settle(), "detail").is_none());
        assert!(app.s.trace());
        app.click(&format!("tree.node[{}]", other.id));
        let nodes = app.click("detail.close");
        assert!(find(&nodes, "detail").is_none());
        let nodes = app.click(&format!("tree.node[{}]", other.id));
        let at = free_point(
            &nodes,
            node(&nodes, "tree.canvas"),
            &["tree.node[", "tree.zoom", "detail"],
        );
        let nodes = click_at(&mut app, at);
        assert!(
            find(&nodes, "detail").is_none(),
            "a background click deselects"
        );
        assert_eq!(app.s.player.index, step + 1);
    }

    /// `trimLabel`: a label over 32 characters is cut to 31 and "…";
    /// `NodeDetail`: a call that never returns says "not returned yet" with
    /// no "returned at step"; argument rows expand (pinned, independently),
    /// the returns/frame rows do not, and selecting another call starts it
    /// collapsed; a pointer argument is inspected dereferenced.
    #[test]
    #[ignore = "requires a recording"]
    fn call_labels_trim_and_detail_rows_expand() {
        use engine::analysis::calls::{inspect_variable, settled_entry_step};
        if !docker() {
            return;
        }
        let mut app = App::open_path(&data("calls-args.cpp"));
        app.s.act(Action::ToggleTree);
        let s = app.session();
        let tree = s.call_tree();
        let walk = tree
            .nodes
            .iter()
            .find(|n| n.func_name == "walk")
            .unwrap()
            .clone();
        assert!(walk.label.chars().count() > 32, "{}", walk.label);
        app.s.player.goto(s.rows() - 1);
        let nodes = app.settle();
        let text = node(&nodes, &format!("tree.node[{}].label", walk.id))
            .text
            .clone()
            .unwrap();
        assert_eq!(text.chars().count(), 32);
        assert!(text.ends_with('…'));
        // A call that never returns (std::exit inside it).
        let halt = tree
            .nodes
            .iter()
            .find(|n| n.func_name == "halt" && n.exit_step.is_none())
            .unwrap()
            .clone();
        let nodes = app.click(&format!("tree.node[{}]", halt.id));
        assert_eq!(
            node(&nodes, "detail.row[returns].value").text.as_deref(),
            Some("not returned yet")
        );
        let steps = node(&nodes, "detail.steps").text.clone().unwrap();
        assert!(!steps.contains("returned at step"), "{steps}");
        // Expansions.
        let nodes = app.click(&format!("tree.node[{}]", walk.id));
        let h = |nodes: &[Node], k: &str| node(nodes, &format!("detail.row[{k}]")).rect[3];
        let (cursor0, depth0, ret0) = (
            h(&nodes, "cursor"),
            h(&nodes, "depth"),
            h(&nodes, "returns"),
        );
        let nodes = app.click("detail.row[cursor].key");
        assert!(h(&nodes, "cursor") > cursor0, "the argument expands");
        let shown = node(&nodes, "detail.row[cursor].expanded")
            .text
            .clone()
            .unwrap();
        assert!(shown.contains("dereferenced"), "{shown}");
        assert!(
            shown.split_whitespace().any(|w| w == "7"),
            "the pointed-to value: {shown}"
        );
        let nodes = app.click("detail.row[depth].key");
        assert!(
            h(&nodes, "depth") > depth0 && h(&nodes, "cursor") > cursor0,
            "both stay pinned"
        );
        let nodes = app.click("detail.row[cursor].key");
        assert_eq!(h(&nodes, "cursor"), cursor0, "collapses on its own");
        assert!(h(&nodes, "depth") > depth0);
        let nodes = app.click("detail.row[returns].key");
        assert_eq!(h(&nodes, "returns"), ret0, "returns does not expand");
        let inner = walk.children[0].clone();
        let nodes = app.click(&format!("tree.node[{}]", inner.id));
        assert_eq!(h(&nodes, "depth"), depth0, "another call starts collapsed");
        // The pointer argument auto-derefs.
        let v = inspect_variable(&s, &walk, "cursor", settled_entry_step(&s, &walk)).unwrap();
        assert!(v.deref, "cursor is shown dereferenced");
    }

    /// `treeCamera` in the panel: + / − zoom about the centre, the wheel
    /// zooms, dragging the background pans.
    #[test]
    #[ignore = "requires a recording"]
    fn call_tree_zooms_and_pans() {
        if !docker() {
            return;
        }
        let mut app = App::open("recursion/fib");
        app.s.act(Action::ToggleTree);
        let nodes = app.settle();
        // A node near the middle stays on screen through the zooms.
        let canvas = node(&nodes, "tree.canvas").clone();
        let mid = (
            canvas.rect[0] + canvas.rect[2] / 2.,
            canvas.rect[1] + canvas.rect[3] / 2.,
        );
        let pick = nodes
            .iter()
            .filter(|n| n.id.starts_with("tree.node[") && !n.id.ends_with(".label"))
            .min_by(|a, b| {
                let d = |n: &Node| {
                    (n.rect[0] + n.rect[2] / 2. - mid.0).abs()
                        + (n.rect[1] + n.rect[3] / 2. - mid.1).abs()
                };
                d(a).total_cmp(&d(b))
            })
            .unwrap()
            .id
            .clone();
        let w0 = node(&nodes, &pick).rect[2];
        let nodes = app.click("tree.zoom.in");
        assert!((node(&nodes, &pick).rect[2] - w0 * 1.25).abs() < 0.05);
        let nodes = app.click("tree.zoom.out");
        assert!((node(&nodes, &pick).rect[2] - w0).abs() < 0.05);
        let nodes = app.wheel(&pick.clone(), vec2(0., 40.));
        assert!(node(&nodes, &pick).rect[2] > w0, "the wheel zooms in");
        let nodes = app.click("tree.zoom.out");
        let before = node(&nodes, &pick).rect;
        let at = free_point(
            &nodes,
            node(&nodes, "tree.canvas"),
            &["tree.node[", "tree.zoom"],
        );
        app.frame(vec![Event::PointerMoved(at)]);
        press(&mut app, at, true);
        for k in 1..=6 {
            app.frame(vec![Event::PointerMoved(
                at + vec2(5. * k as f32, 3. * k as f32),
            )]);
        }
        press(&mut app, at + vec2(30., 18.), false);
        let nodes = app.settle();
        let after = node(&nodes, &pick).rect;
        assert!(
            after[0] > before[0] + 10. && after[1] > before[1] + 5.,
            "{before:?} → {after:?}"
        );
        assert!(
            app.s.panels.calls.selected.is_none(),
            "a pan is not a click"
        );
    }

    /// `CallLogPanel`: tree / log switch; every call indented by depth,
    /// future rows at 0.35, the current row yellow, a returned row shows its
    /// value; a subtree returned before the step folds itself with
    /// "(N calls)", ▶/▼ toggles it; a row click opens the detail without
    /// moving the step and Esc closes it; the current row scrolls into view.
    #[test]
    #[ignore = "requires a recording"]
    fn call_log_rows_fold_select_and_follow() {
        use cpp_tutor_app::{scene::css, state::TreeMode, theme::Theme};
        use engine::analysis::calls::{count_descendants, final_label, node_state, NodeState};
        if !docker() {
            return;
        }
        let mut app = App::open("recursion/fib");
        app.s.act(Action::ToggleTree);
        let nodes = app.click("tabs.log");
        assert_eq!(app.s.panels.tree_mode, TreeMode::Log);
        assert!(find(&nodes, "log").is_some() && find(&nodes, "tree.canvas").is_none());
        let s = app.session();
        let tree = s.call_tree();
        // A step where a call with children has already returned.
        let step = (0..s.rows())
            .find(|&i| {
                tree.nodes
                    .iter()
                    .any(|n| !n.children.is_empty() && n.exit_step.is_some_and(|e| e < i))
                    && tree
                        .nodes
                        .iter()
                        .any(|n| node_state(n, i) == NodeState::Future)
            })
            .unwrap();
        app.s.player.goto(step);
        let nodes = app.settle();
        let folded = tree
            .nodes
            .iter()
            .find(|n| !n.children.is_empty() && n.exit_step.is_some_and(|e| e < step))
            .unwrap()
            .clone();
        assert_eq!(
            node(&nodes, &format!("log.node[{}].count", folded.id)).text,
            Some(format!("({} calls)", count_descendants(&folded)))
        );
        assert!(find(&nodes, &format!("log.node[{}]", folded.children[0].id)).is_none());
        let mut depth_x = std::collections::HashMap::new();
        for n in &tree.nodes {
            let Some(row) = find(&nodes, &format!("log.node[{}]", n.id)) else {
                continue;
            };
            let st = node_state(n, step);
            assert_eq!(row.opacity, if st == NodeState::Future { 0.35 } else { 1. });
            assert_eq!(row.fill.is_some(), st == NodeState::Current);
            if st == NodeState::Current {
                assert_eq!(row.fill, Some(css(Theme::YELLOW)));
            }
            let label = node(&nodes, &format!("log.node[{}].label", n.id));
            if st == NodeState::Returned {
                assert_eq!(label.text, Some(final_label(n)));
            }
            let left = find(&nodes, &format!("log.node[{}].fold", n.id))
                .unwrap_or(label)
                .rect[0];
            let x = *depth_x.entry(n.depth).or_insert(left);
            assert_eq!(x, left, "same depth, same indent");
        }
        let mut ds: Vec<_> = depth_x.into_iter().collect();
        ds.sort_by_key(|d| d.0);
        for w in ds.windows(2) {
            assert!((w[1].1 - w[0].1 - 16. * (w[1].0 - w[0].0) as f32).abs() < 0.01);
        }
        // ▶ unfolds, ▼ folds again.
        let nodes = app.click(&format!("log.node[{}].fold", folded.id));
        assert!(find(&nodes, &format!("log.node[{}]", folded.children[0].id)).is_some());
        let nodes = app.click(&format!("log.node[{}].fold", folded.id));
        assert!(find(&nodes, &format!("log.node[{}]", folded.children[0].id)).is_none());
        // A row click selects without moving the step; Esc deselects.
        let nodes = app.click(&format!("log.node[{}]", folded.id));
        assert_eq!(app.s.player.index, step);
        assert!(find(&nodes, "detail").is_some());
        assert!(find(&nodes, &format!("log.node[{}].outline", folded.id)).is_some());
        let nodes = app.key(Key::Escape);
        assert!(find(&nodes, "detail").is_none() && app.s.trace());
        // Follow: in a short window the last call's row is scrolled to.
        app.size = vec2(1440., 360.);
        let last = (0..s.rows())
            .rev()
            .find(|&i| {
                tree.nodes
                    .iter()
                    .filter(|n| node_state(n, i) == NodeState::Current)
                    .any(|n| n.depth > 0)
            })
            .unwrap();
        app.s.player.goto(last);
        let nodes = app.settle();
        let cur = tree
            .nodes
            .iter()
            .find(|n| node_state(n, last) == NodeState::Current)
            .unwrap();
        let row = node(&nodes, &format!("log.node[{}]", cur.id));
        let log = node(&nodes, "log");
        assert!(
            row.rect[1] >= log.rect[1] - 0.5
                && row.rect[1] + row.rect[3] <= log.rect[1] + log.rect[3] + 0.5,
            "current row {:?} in view {:?}",
            row.rect,
            log.rect
        );
    }

    /// Edit code (the top bar's button) returns to the editor with the same
    /// code and closes the heap popup. The popup also closes on × and when its queue leaves memory.
    #[test]
    #[ignore = "requires a recording"]
    fn stop_and_heap_popup_closing() {
        if !docker() {
            return;
        }
        let mut app = App::open("stl/adaptor");
        let source = app.s.source.clone();
        let s = app.session();
        let step = (0..s.rows()).rev().find(|&i| s.row(i).line == 7).unwrap();
        app.s.player.goto(step);
        let nodes = app.click("frame[0:main]/pq/chip");
        assert!(app.s.panels.heap.is_some());
        assert_eq!(
            node(&nodes, "topbar.run").text.as_deref(),
            Some("Edit code")
        );
        app.click("heaptree.close");
        assert!(app.s.panels.heap.is_none(), "× closes");
        app.click("frame[0:main]/pq/chip");
        assert!(app.s.panels.heap.is_some());
        // A queue no longer in memory: the popup closes itself.
        app.s.panels.heap = Some("no-such-queue".into());
        let nodes = app.settle();
        assert!(app.s.panels.heap.is_none());
        assert!(find(&nodes, "heaptree").is_none());
        app.click("frame[0:main]/pq/chip");
        assert!(app.s.panels.heap.is_some());
        let nodes = app.click("topbar.run");
        assert!(app.s.editable(), "Edit code returns to the editor");
        assert_eq!(app.s.source, source);
        assert!(app.s.panels.heap.is_none());
        assert!(find(&nodes, "heaptree").is_none());
        assert_eq!(
            node(&nodes, "topbar.run").text.as_deref(),
            Some("Visualize")
        );
    }

    /// `.stdout-bar`: the program's output up to the current step.
    #[test]
    #[ignore = "requires a recording"]
    fn stdout_shows_output_up_to_the_step() {
        if !docker() {
            return;
        }
        let mut app = App::open("dp/coin-change");
        let s = app.session();
        let last = s.rows() - 1;
        let first_out = (0..s.rows()).find(|&i| !s.stdout_at(i).is_empty()).unwrap();
        let collapse = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
        for step in [first_out.saturating_sub(1), first_out, last] {
            app.s.player.goto(step);
            let nodes = app.settle();
            // One line until something prints, with nothing to drag.
            let h = node(&nodes, "stdout").rect[3];
            if s.stdout_at(step).is_empty() {
                assert_eq!(h, layout::shell::STDOUT_EMPTY_H);
                assert_eq!(
                    node(&nodes, "stdout.title").text.as_deref(),
                    Some("Output: nothing printed yet")
                );
            } else {
                assert!(h > 2. * layout::shell::STDOUT_EMPTY_H);
            }
            let shown = find(&nodes, "stdout.text")
                .and_then(|n| n.text.clone())
                .unwrap_or_default();
            assert_eq!(collapse(&shown), collapse(s.stdout_at(step)), "step {step}");
        }
    }

    /// `.dp-cell.cell-changed`: the cell a step wrote gets the changed tint
    /// and its left bar, for that step only; its neighbours keep their heat.
    #[test]
    #[ignore = "requires a recording"]
    fn dp_just_changed_cell_is_tinted() {
        use cpp_tutor_app::{scene::css, theme::Theme};
        if !docker() {
            return;
        }
        let mut app = App::open("dp/coin-change");
        let s = app.session();
        let c = s.dp().dp_candidates()[0].clone();
        let value = |step: usize, w: &[i64]| {
            let v = s.dp().dp_view(&s, &c, step);
            v.cells.iter().find(|x| x.coord == w).unwrap().value.clone()
        };
        let writes =
            (1..s.rows()).filter_map(|i| Some((i, s.dp().dp_view(&s, &c, i).current_write?)));
        let (step, w) = writes
            .into_iter()
            .find(|(i, w)| value(*i, w) != value(i - 1, w) && i + 1 < s.rows())
            .expect("a write that changes a value");
        let cell = |k: i64| format!("frame[0:main]/dp/[{k}]");
        app.s.player.goto(step);
        let nodes = app.settle();
        assert_eq!(node(&nodes, &cell(w[0])).fill, Some(css(Theme::CHANGED)));
        let bar = node(&nodes, &format!("{}.inset", cell(w[0])));
        assert_eq!((bar.rect[2], &bar.fill), (2., &Some(css(Theme::YELLOW))));
        let other = i64::from(w[0] == 0);
        assert_ne!(node(&nodes, &cell(other)).fill, Some(css(Theme::CHANGED)));
        app.s.player.goto(step + 1);
        let nodes = app.settle();
        assert_ne!(node(&nodes, &cell(w[0])).fill, Some(css(Theme::CHANGED)));
    }

    /// `DpTablePanel` over real traces (`prepare` is what `paint` draws):
    /// unwritten cells ghosted, the current write outlined yellow and bold,
    /// hit reads ringed blue with one arrow each, a missed read dashed red
    /// with no arrow; the written row/column headers only; `heat: reads`
    /// counts reads up to the step; `show: order` numbers the fill order
    /// with ghosts blank; 2-D tables get headers, 1-D an index strip, keyed
    /// memos key labels; a never-written cell asks for no explanation; read
    /// steps cap at 8; a large table drops its digits.
    #[test]
    #[ignore = "requires a recording"]
    fn dp_table_marks_chips_headers_and_detail() {
        use cpp_tutor_app::{
            theme::Theme,
            views::dp_panel::{prepare, DpUi},
        };
        use engine::analysis::dp::{fill_order, read_counts};
        if !docker() {
            return;
        }
        let key = |c: &[i64]| c.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        let none = |_: &str| false;
        // Top-down memo: hits and misses.
        let app = App::open("dp/memo-fib-vector");
        let s = app.session();
        let c = s.dp().dp_candidates()[0].clone();
        let mut saw_hit = false;
        let mut saw_miss = false;
        for step in 0..s.rows() {
            let view = s.dp().dp_view(&s, &c, step);
            let (_, p) = prepare(&s, &c, 0, step, &DpUi::default(), &none);
            for (cell, v) in p.cells.iter().zip(&view.cells) {
                assert_eq!(cell.opacity, if v.write_step.is_none() { 0.3 } else { 1. });
            }
            let hits: Vec<_> = view.reads.iter().filter(|r| r.hit).collect();
            let misses: Vec<_> = view.reads.iter().filter(|r| !r.hit).collect();
            if let Some(w) = &view.current_write {
                let cell = p.cells.iter().find(|x| &x.coord == w).unwrap();
                assert!(cell.bold);
                if !misses.iter().any(|m| &m.coord == w) {
                    assert_eq!(cell.outline, Some((Theme::YELLOW, false)));
                }
                assert_eq!(p.arrows.len(), hits.len(), "one arrow per hit read");
                assert_eq!(p.active, (Some(0), Some(w[0] as usize)));
            } else {
                assert!(p.arrows.is_empty());
                assert_eq!(p.active, (None, None));
            }
            for r in &misses {
                let cell = p.cells.iter().find(|x| x.coord == r.coord).unwrap();
                assert_eq!(cell.outline, Some((Theme::RED, true)));
                assert!(
                    p.arrows.iter().all(|a| a.0 != r.coord),
                    "a miss draws no arrow"
                );
                saw_miss = true;
            }
            for r in &hits {
                let cell = p.cells.iter().find(|x| x.coord == r.coord).unwrap();
                assert_eq!(cell.inset, Some(Theme::BLUE));
                saw_hit = true;
            }
        }
        assert!(saw_hit && saw_miss);
        // Bottom-up: heat reads, fill order, detail.
        let app = App::open("dp/coin-change");
        let s = app.session();
        let c = s.dp().dp_candidates()[0].clone();
        let log = s.dp().read_steps(&s, &c);
        let step = s.rows() / 2;
        let mut ui = DpUi::default();
        ui.reads.insert(c.cell_id.clone());
        let (spec, p) = prepare(&s, &c, 0, step, &ui, &none);
        assert_eq!(spec.heat, "heat: reads");
        let counts = read_counts(&log, step);
        for cell in &p.cells {
            let n = counts.get(&key(&cell.coord)).copied().unwrap_or(0);
            assert_eq!(
                cell.opacity,
                if n == 0 { 0.3 } else { 1. },
                "{:?}",
                cell.coord
            );
        }
        let mut ui = DpUi::default();
        ui.order.insert(c.cell_id.clone());
        let (spec, p) = prepare(&s, &c, 0, step, &ui, &none);
        assert_eq!(spec.show, "show: order");
        let view = s.dp().dp_view(&s, &c, step);
        let order = fill_order(&view.cells);
        for (cell, v) in p.cells.iter().zip(&view.cells) {
            let want = order
                .get(&key(&v.coord))
                .map(usize::to_string)
                .unwrap_or_default();
            assert_eq!(cell.text, want);
            if v.write_step.is_none() {
                assert!(cell.text.is_empty(), "ghosts stay blank");
            }
        }
        let (spec, p) = prepare(&s, &c, 0, step, &DpUi::default(), &none);
        assert!(!spec.headers && !p.dense);
        assert_eq!(
            p.indices,
            (0..p.cells.len())
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
        );
        let late = s.rows() - 1;
        let lview = s.dp().dp_view(&s, &c, late);
        let many = lview
            .cells
            .iter()
            .find(|v| log.get(&key(&v.coord)).is_some_and(|r| r.len() > 8));
        {
            let v = many.expect("a cell read more than 8 times");
            let mut ui = DpUi::default();
            ui.detail.insert(c.cell_id.clone(), v.coord.clone());
            let (spec, _) = prepare(&s, &c, 0, late, &ui, &none);
            let reads = spec.detail.unwrap().last().unwrap().0.clone();
            let first = log[&key(&v.coord)][0] + 1;
            assert!(
                reads.starts_with(&format!("read at steps {first}, ")),
                "{reads}"
            );
            assert!(
                reads.starts_with("read at steps ") && reads.ends_with(", …"),
                "{reads}"
            );
            assert_eq!(reads.matches(',').count(), 8, "{reads}");
        }
        let ghost = view.cells.iter().find(|v| v.write_step.is_none());
        {
            let v = ghost.expect("an unwritten cell mid-run");
            let mut ui = DpUi::default();
            ui.detail.insert(c.cell_id.clone(), v.coord.clone());
            let (spec, _) = prepare(&s, &c, 0, step, &ui, &none);
            let d = spec.detail.unwrap();
            assert_eq!(d[1].0, "not yet written");
            assert!(
                d.iter().all(|x| !x.1),
                "no statement for a never-written cell"
            );
        }
        // The detail: a base case is tagged (winners: the engine's
        // `analysis_dp_view.rs › assignments_and_winners`).
        let explain = |coord: &[i64]| {
            let mut ui = DpUi::default();
            ui.detail.insert(c.cell_id.clone(), coord.to_vec());
            prepare(&s, &c, 0, late, &ui, &none).0.detail.unwrap()
        };
        let base = explain(&[0]);
        assert!(base[2].1 && base[2].0.ends_with(" base case"), "{base:?}");
        // 2-D: numeric headers, no strip; the active row and column.
        let app = App::open("dp/lcs-2d");
        let s = app.session();
        let c = s.dp().dp_candidates()[0].clone();
        let step = (0..s.rows())
            .find(|&i| s.dp().dp_view(&s, &c, i).current_write.is_some())
            .unwrap();
        let (spec, p) = prepare(&s, &c, 0, step, &DpUi::default(), &none);
        assert!(spec.headers && p.indices.is_empty());
        let w = s.dp().dp_view(&s, &c, step).current_write.unwrap();
        assert_eq!(p.active, (Some(w[0] as usize), Some(w[1] as usize)));
        // Keyed memo: key labels, no numeric headers.
        let app = App::open("dp/map-memo");
        let s = app.session();
        let c = s.dp().dp_candidates()[0].clone();
        let (spec, p) = prepare(&s, &c, 0, s.rows() - 1, &DpUi::default(), &none);
        let view = s.dp().dp_view(&s, &c, s.rows() - 1);
        assert!(p.keyed && !spec.headers);
        assert_eq!(
            p.indices,
            view.cells
                .iter()
                .map(|v| v.label.clone().unwrap_or_default())
                .collect::<Vec<_>>()
        );
        // Large: below the digit threshold the cells are heat-only.
        let app = App::open_path(&data("lcs-wide.cpp"));
        let s = app.session();
        let c = s.dp().dp_candidates()[0].clone();
        let (_, p) = prepare(&s, &c, 0, s.rows() - 1, &DpUi::default(), &none);
        assert!(p.dense && p.cells.iter().all(|x| x.text.is_empty()));
    }

    /// `MemoryCell` dp-promote-toggle: the ⇄ dp chip on a written array
    /// the detector passed over (`input-fill`'s `a`, a plain fill) promotes
    /// it to a table, which survives stepping.
    #[test]
    #[ignore = "requires a recording"]
    fn dp_chip_promotes_an_undetected_array_across_steps() {
        if !docker() {
            return;
        }
        let mut app = App::open("dp/input-fill");
        let s = app.session();
        assert!(s.dp().dp_candidates().is_empty(), "nothing is detected");
        let at = s.find_point(7, engine::steps::Event::StepLine, 1).unwrap();
        app.s.player.goto(at);
        let nodes = app.settle();
        assert!(find(&nodes, "frame[0:main]/a/mode").is_none());
        assert_eq!(
            node(&nodes, "frame[0:main]/a/chip").text.as_deref(),
            Some("⇄ dp")
        );
        let nodes = app.click("frame[0:main]/a/chip");
        assert_eq!(
            node(&nodes, "frame[0:main]/a/mode").text.as_deref(),
            Some("bottom-up")
        );
        app.s.player.goto(at - 1);
        let nodes = app.settle();
        assert!(
            find(&nodes, "frame[0:main]/a/mode").is_some(),
            "survives stepping"
        );
    }

    /// `MemoryView`: a table demoted with `raw` is listed in "▸ DP view off
    /// for … — restore" under the frames; clicking it brings the table back.
    #[test]
    #[ignore = "requires a recording"]
    fn dp_restore_row_brings_demoted_tables_back() {
        use cpp_tutor_app::{scene::css, theme::Theme};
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
        assert!(find(&nodes, "stack.dp-off").is_none());
        let nodes = app.click("frame[0:main]/dp/chip.raw");
        assert!(find(&nodes, "frame[0:main]/dp/mode").is_none());
        let row = node(&nodes, "stack.dp-off");
        assert_eq!(row.text.as_deref(), Some("▸ DP view off for dp — restore"));
        assert_eq!(row.color, Some(css(Theme::INK_SOFT)));
        let frame = node(&nodes, "frame[0:main]");
        assert!(
            row.rect[1] >= frame.rect[1] + frame.rect[3] + 10. - 0.5,
            "after the frames"
        );
        let nodes = app.click("stack.dp-off");
        assert!(find(&nodes, "frame[0:main]/dp/mode").is_some(), "restored");
        assert!(find(&nodes, "stack.dp-off").is_none());
    }

    /// `CallTreePanel`'s follow runs on a step change only: a manual pan
    /// that hides the current call is left alone until the next step, which
    /// brings the call back into view.
    #[test]
    #[ignore = "requires a recording"]
    fn call_tree_follows_on_step_change_only() {
        use engine::analysis::calls::{node_state, NodeState};
        if !docker() {
            return;
        }
        let mut app = App::open("recursion/fib");
        app.s.act(Action::ToggleTree);
        let s = app.session();
        let tree = s.call_tree();
        let current = |i: usize| {
            tree.nodes
                .iter()
                .find(|n| node_state(n, i) == NodeState::Current)
                .map(|n| n.id)
        };
        let step = (0..s.rows())
            .find(|&i| current(i).is_some() && current(i + 1).is_some())
            .unwrap();
        app.s.player.goto(step);
        let nodes = app.settle();
        let canvas = node(&nodes, "tree.canvas").clone();
        let visible = |nodes: &[Node], id: usize| {
            find(nodes, &format!("tree.node[{id}]")).is_some_and(|n| inside(n, &canvas))
        };
        assert!(visible(&nodes, current(step).unwrap()));
        app.s.panels.calls.camera = app.s.panels.calls.camera.pan(-3000., 0.);
        let nodes = app.settle();
        assert!(
            !visible(&nodes, current(step).unwrap()),
            "a manual pan is never undone within a step"
        );
        app.s.player.goto(step + 1);
        let nodes = app.settle();
        assert!(
            visible(&nodes, current(step + 1).unwrap()),
            "a step follows"
        );
    }

    /// `ShapePanel`: on each step the just-changed node (else the first) is
    /// scrolled into view at the nearest edge.
    #[test]
    #[ignore = "requires a recording"]
    fn shape_scrolls_the_changed_node_into_view() {
        use cpp_tutor_app::{scene::css, theme::Theme};
        if !docker() {
            return;
        }
        let mut app = App::open_path(&data("list-90.cpp"));
        let s = app.session();
        let yellow = Some(css(Theme::YELLOW));
        let panel_of = |nodes: &[Node]| {
            nodes
                .iter()
                .find(|n| n.id.starts_with("shapes[") && !n.id.contains('.'))
                .cloned()
        };
        let is_node = |n: &Node| {
            n.id.starts_with("shapes[") && n.id.contains(".node[") && n.id.ends_with(']')
        };
        let (mut checked, mut hidden_before) = (0, false);
        let mut first_back = false;
        for step in 1..s.rows() {
            app.s.player.goto(step);
            let nodes = app.settle();
            let Some(panel) = panel_of(&nodes) else {
                continue;
            };
            if let Some(hot) = nodes.iter().find(|n| is_node(n) && n.fill == yellow) {
                assert!(
                    inside(hot, &panel),
                    "step {step}: {} {:?} outside {:?}",
                    hot.id,
                    hot.rect,
                    panel.rect
                );
                checked += 1;
                // Would it have been hidden at the first scroll position?
                let first = nodes
                    .iter()
                    .find(|n| is_node(n) && n.id.ends_with(".node[0]"));
                if first.is_some_and(|f| !inside(f, &panel)) {
                    hidden_before = true;
                }
            } else if checked > 0 && !first_back {
                // Nothing changed: the first node is brought back.
                let id = format!("{}.node[0]", panel.id);
                app.wheel(&panel.id, vec2(4000., 4000.));
                app.s.player.goto(step - 1);
                app.settle();
                app.s.player.goto(step);
                let nodes = app.settle();
                let panel = panel_of(&nodes).unwrap();
                if nodes.iter().all(|n| !(is_node(n) && n.fill == yellow)) {
                    assert!(
                        inside(node(&nodes, &id), &panel),
                        "step {step}: the first node"
                    );
                    first_back = true;
                }
            }
        }
        assert!(
            checked > 0 && hidden_before,
            "a change past the panel's edge was followed"
        );
        assert!(first_back);
    }

    /// `GraphPanel`: the auto / graph / grid strip is always shown, an empty
    /// view says so; weighted graphs label their edges.
    #[test]
    #[ignore = "requires a recording"]
    fn graph_view_toggle_empty_view_and_weights() {
        if !docker() {
            return;
        }
        let mut app = App::open("graph/shortestPathDAG");
        let s = app.session();
        let at = s.find_point(94, engine::steps::Event::StepLine, 2).unwrap();
        app.s.player.goto(at);
        app.click("tabs.graph");
        let mut empty_seen = false;
        for id in ["graph.view.graph", "graph.view.auto"] {
            let nodes = app.click(id);
            for strip in ["graph.view.auto", "graph.view.graph", "graph.view.grid"] {
                assert!(find(&nodes, strip).is_some(), "{strip} shown in {id}");
            }
            if let Some(e) = find(&nodes, "graph.empty") {
                assert_eq!(e.text.as_deref(), Some("nothing to show for this view"));
                empty_seen = true;
            }
        }
        let nodes = app.click("graph.view.graph");
        let ids: Vec<_> = nodes
            .iter()
            .filter(|n| n.id.starts_with("graph"))
            .map(|n| n.id.as_str())
            .collect();
        assert!(
            ids.iter()
                .any(|id| id.starts_with("graph.edge[") && id.ends_with(".weight")),
            "weighted edges carry their weight: {ids:?}"
        );
        assert!(!empty_seen);
        // A tree has no grid: the view says so and the strip stays.
        let mut app = App::open("graph/tree-traversal");
        let s = app.session();
        app.s.player.goto(s.rows() / 2);
        app.click("tabs.graph");
        let nodes = app.click("graph.view.grid");
        assert_eq!(
            node(&nodes, "graph.empty").text.as_deref(),
            Some("nothing to show for this view")
        );
        for strip in ["graph.view.auto", "graph.view.graph", "graph.view.grid"] {
            assert!(find(&nodes, strip).is_some(), "{strip} not stranded");
        }
    }

    /// `ShapePanel`: a payload change tints the node yellow; a pointer-only
    /// change (invert's reassignments) tints the edge 2px blue and leaves the
    /// nodes plain. A cycle's back-edge is an arc under the row; a trie's
    /// edges carry their character and the end-of-word node is marked.
    #[test]
    #[ignore = "requires a recording"]
    fn shape_tints_cycle_arcs_and_trie_labels() {
        use cpp_tutor_app::{scene::css, theme::Theme};
        if !docker() {
            return;
        }
        let yellow = Some(css(Theme::YELLOW));
        let blue = css(Theme::BLUE);
        let mut app = App::open("shapes/tree-insert");
        let s = app.session();
        let (mut payload, mut pointer_only) = (false, false);
        for step in 0..s.rows() {
            app.s.player.goto(step);
            let nodes = app.settle();
            let shape: Vec<&Node> = nodes
                .iter()
                .filter(|n| n.id.starts_with("shapes[TreeNode]"))
                .collect();
            let hot_node = shape
                .iter()
                .any(|n| n.id.contains(".node[") && n.fill == yellow);
            let hot_edge = shape.iter().any(|n| {
                n.id.contains(".edge[")
                    && n.border
                        .as_ref()
                        .is_some_and(|b| b.width == 2. && b.color == blue)
            });
            payload |= hot_node;
            pointer_only |= hot_edge && !hot_node;
        }
        assert!(payload, "a payload change tints its node");
        assert!(pointer_only, "a pointer change tints only the edge");
        let mut app = App::open("shapes/list-cycle");
        let s = app.session();
        app.s.player.goto(s.rows() - 1);
        let nodes = app.settle();
        let row_bottom = nodes
            .iter()
            .filter(|n| n.id.starts_with("shapes[ListNode].node[") && !n.id.ends_with(".outline"))
            .map(|n| n.rect[1] + n.rect[3])
            .fold(f32::MIN, f32::max);
        let arc = nodes.iter().find(|n| {
            n.id.starts_with("shapes[ListNode].edge[")
                && (n.rect[1] - row_bottom).abs() < 0.5
                && (n.rect[3] - 0.75 * layout::shape::CYCLE_ARC_H).abs() < 0.5
        });
        assert!(arc.is_some(), "the back-edge arcs under the row");
        let mut app = App::open("trie");
        let s = app.session();
        app.s.player.goto(s.rows() - 1);
        let nodes = app.settle();
        // "apple": one edge per letter, each labelled by its own id.
        let mut labels: Vec<(String, String)> = nodes
            .iter()
            .filter(|n| n.id.starts_with("shapes[TrieNode].edge[") && n.id.ends_with("].label"))
            .map(|n| (n.id.clone(), n.text.clone().unwrap_or_default()))
            .collect();
        labels.sort();
        let want: Vec<(String, String)> = ["a", "p", "p", "l", "e"]
            .iter()
            .enumerate()
            .map(|(i, c)| (format!("shapes[TrieNode].edge[{i}].label"), c.to_string()))
            .collect();
        let mut sorted_want = want.clone();
        sorted_want.sort();
        assert_eq!(labels, sorted_want);
        let marked: Vec<&str> = nodes
            .iter()
            .filter(|n| {
                n.id.starts_with("shapes[TrieNode].node[")
                    && !n.id.ends_with(".outline")
                    && n.border.as_ref().is_some_and(|b| b.color == blue)
            })
            .map(|n| n.id.as_str())
            .collect();
        assert_eq!(
            marked.len(),
            1,
            "only the end of \"apple\" is marked: {marked:?}"
        );
    }
}
