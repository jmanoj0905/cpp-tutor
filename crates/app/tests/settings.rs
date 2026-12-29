use cpp_tutor_app::settings::*;
#[test]
fn defaults_corrupt_legacy_and_roundtrip() {
    let dir = std::env::temp_dir().join(format!("tutor-settings-{}", std::process::id()));
    let p = dir.join("settings.json");
    assert_eq!(Settings::load(&p), Settings::default());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&p, "{bad").unwrap();
    assert_eq!(Settings::load(&p), Settings::default());
    std::fs::write(&p, r#"{"fontSize":"L"}"#).unwrap();
    let mut s = Settings::load(&p);
    assert_eq!(s.font_size, FontSize::L);
    assert_eq!(s.line_numbers, LineNumbers::Absolute, "the default");
    assert_eq!(
        [FontSize::S, FontSize::M, FontSize::L].map(FontSize::px),
        [11., 12., 14.]
    );
    s.line_numbers = LineNumbers::Relative;
    for id in ["1", "2", "3", "4", "5", "6", "3"] {
        s.remember(id);
    }
    assert_eq!(s.recent, ["3", "6", "5", "4", "2"]);
    s.save(&p).unwrap();
    assert_eq!(Settings::load(&p), s);
    std::fs::remove_file(p).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn split_is_clamped_between_20_and_80_percent() {
    assert_eq!(split(-1.), 0.2);
    assert_eq!(split(3.), 0.8);
    assert_eq!(split(f32::NAN), 0.5);
}

#[test]
fn record_ahead_defaults_on_and_round_trips() {
    let s = Settings::default();
    assert!(s.record_ahead);
    // 400 ms, not 800: at 800 a 1 s pause leaves most of a 450-650 ms run
    // still to go when Visualize comes (see the docker speed results).
    assert_eq!(s.record_ahead_delay_ms, 400);
    // Older settings files without the keys get the defaults.
    let old: Settings = serde_json::from_str(r#"{"fontSize":"S"}"#).unwrap();
    assert!(old.record_ahead);
    assert_eq!(old.record_ahead_delay_ms, 400);
    let off = Settings {
        record_ahead: false,
        record_ahead_delay_ms: 1200,
        ..Settings::default()
    };
    let json = serde_json::to_string(&off).unwrap();
    assert!(json.contains("\"recordAhead\":false"), "{json}");
    assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), off);
}

#[test]
fn record_ahead_off_never_speculates() {
    let on = Settings::default();
    assert_eq!(
        on.speculation_delay(),
        Some(std::time::Duration::from_millis(400))
    );
    let off = Settings {
        record_ahead: false,
        ..Settings::default()
    };
    assert_eq!(off.speculation_delay(), None);
}

#[test]
fn run_limits_in_the_file_are_held_to_what_the_recorder_takes() {
    use cpp_tutor_app::settings::Settings;
    let read = |json: &str| serde_json::from_str::<Settings>(json).unwrap().limits();
    assert_eq!(read("{}"), runner::Limits::raised());
    let some = read(r#"{"maxSteps": 5000, "displayCap": 300}"#);
    assert_eq!((some.max_steps, some.display_cap), (5000, 300));
    let wild = read(r#"{"maxSteps": 4000000000, "displayCap": 0}"#);
    assert_eq!(
        (wild.max_steps, wild.display_cap),
        (runner::Limits::raised().max_steps, 1)
    );
    assert!(wild.validate().is_ok());
    // Unset, they are not written: a later default still applies.
    let text = serde_json::to_string(&Settings::default()).unwrap();
    assert!(!text.contains("maxSteps"), "{text}");
}

/// A folder of its own for a settings file, gone at the end.
struct Dir(std::path::PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tutor-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
    fn file(&self) -> std::path::PathBuf {
        self.0.join("settings.json")
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn one_unreadable_setting_costs_only_itself() {
    let dir = Dir::new("tolerant");
    std::fs::write(
        dir.file(),
        r#"{"fontSize":"XXL","lineNumbers":"relative","split":"wide","recordAhead":false,
            "language":"c","heapSplit":9,"outputSplit":0.3,"window":[100,900],
            "recentFiles":"no","fromTheFuture":{"a":1}}"#,
    )
    .unwrap();
    let s = Settings::load(&dir.file());
    let want = Settings {
        line_numbers: LineNumbers::Relative,
        record_ahead: false,
        language: Language::C,
        heap_split: Some(0.8),
        output_split: Some(0.3),
        window: Some([740., 900.]),
        ..Default::default()
    };
    assert_eq!(s, want);
    for text in ["", "[1]", "null", "{\"split\":1e999}"] {
        std::fs::write(dir.file(), text).unwrap();
        assert_eq!(Settings::load(&dir.file()), Settings::default(), "{text}");
    }
}

/// A file that cannot be read is replaced at the next change, not lost.
#[test]
fn an_unreadable_file_is_kept_beside_the_new_one() {
    let dir = Dir::new("broken");
    std::fs::write(dir.file(), "{\"split\": 0.3,").unwrap();
    assert_eq!(Settings::load(&dir.file()), Settings::default());
    let kept = dir.file().with_extension("json.bak");
    assert_eq!(std::fs::read_to_string(kept).unwrap(), "{\"split\": 0.3,");
}

#[test]
fn recent_files_are_few_and_newest_first() {
    let mut s = Settings::default();
    for n in ["a", "b", "c", "d", "e", "f", "g", "c"] {
        s.remember_file(std::path::Path::new(n));
    }
    let names: Vec<_> = s.recent_files.iter().map(|p| p.to_str().unwrap()).collect();
    assert_eq!(names, ["c", "g", "f", "e", "d", "b"]);
}

/// Everything the user sets comes back at the next start, and is on disk as
/// soon as it changed.
#[test]
fn choices_survive_a_restart() {
    use cpp_tutor_app::state::AppState;
    use eframe::egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};
    let dir = Dir::new("restart");
    let ctx = Context::default();
    let open = || AppState::with_store(&ctx, true, Some(dir.file()));
    let mut s = open();
    let frame = |s: &mut AppState, events| {
        let input = RawInput {
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| s.autosave(ctx));
    };
    frame(&mut s, vec![]);
    assert!(!dir.file().exists(), "nothing changed yet");
    for id in ["font-L", "ln-rel", "lang-c", "record-ahead", "theme-light"] {
        s.menu(id);
    }
    assert!(s.source.contains("stdio.h"), "the C program to start with");
    frame(&mut s, vec![]);
    assert_eq!(Settings::load(&dir.file()), s.settings);
    // A divider is written when it is let go.
    let press = |pressed| Event::PointerButton {
        pos: Pos2::ZERO,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(&mut s, vec![Event::PointerMoved(Pos2::ZERO), press(true)]);
    s.settings.split = 0.3;
    s.settings.output_split = Some(0.25);
    s.settings.heap_split = Some(0.6);
    frame(&mut s, vec![]);
    assert_eq!(Settings::load(&dir.file()).split, 0.5);
    frame(&mut s, vec![press(false)]);
    assert_eq!(Settings::load(&dir.file()).split, 0.3);
    // The last change of all is not lost either.
    s.settings
        .remember_file(std::path::Path::new("/tmp/two-sum.cpp"));
    let left = s.settings.clone();
    drop(s);
    let s = open();
    assert_eq!(s.settings, left);
    assert_eq!(s.lang, runner::Lang::C);
    assert!(s.source.contains("stdio.h"));
}

#[test]
fn index_marks_are_on_until_turned_off() {
    assert!(Settings::default().index_marks);
    let old: Settings = serde_json::from_str(r#"{"fontSize":"S"}"#).unwrap();
    assert!(old.index_marks);
    let off: Settings = serde_json::from_str(r#"{"indexMarks":false}"#).unwrap();
    assert!(!off.index_marks);
}

#[test]
fn a_window_larger_than_the_screen_fills_it_instead() {
    use cpp_tutor_app::settings::overflows;
    use eframe::egui::{pos2, vec2, Rect};
    let at = |x, y, w, h| Rect::from_min_size(pos2(x, y), vec2(w, h));
    let laptop = vec2(1366., 768.);
    assert!(overflows(at(0., 0., 1366., 799.), laptop));
    assert!(overflows(at(40., 40., 1400., 600.), laptop));
    // As tall as the screen, under the taskbar.
    assert!(overflows(at(0., 0., 1200., 768.), laptop));
    assert!(!overflows(at(240., 75., 1440., 931.), vec2(1920., 1080.)));
}

#[test]
fn the_theme_is_dark_until_chosen() {
    use cpp_tutor_app::settings::ThemeChoice::*;
    assert_eq!(Settings::default().theme, Dark);
    let dir = Dir::new("theme");
    // A file from before there was a choice, then each choice, then nonsense.
    for (file, want) in [
        (r#"{"split": 0.4}"#, Dark),
        (r#"{"theme": "light"}"#, Light),
        (r#"{"theme": "system"}"#, System),
        (r#"{"theme": "plaid"}"#, Dark),
    ] {
        std::fs::write(dir.file(), file).unwrap();
        assert_eq!(Settings::load(&dir.file()).theme, want, "{file}");
    }
}
