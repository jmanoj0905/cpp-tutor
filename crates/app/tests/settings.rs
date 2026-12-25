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
    assert_eq!(s.line_numbers, LineNumbers::Relative);
    assert_eq!(
        [FontSize::S, FontSize::M, FontSize::L].map(FontSize::px),
        [11., 12., 14.]
    );
    s.line_numbers = LineNumbers::Absolute;
    for id in ["1", "2", "3", "4", "5", "6", "3"] {
        s.remember(id);
    }
    assert_eq!(s.recent, ["3", "6", "5", "4", "2"]);
    s.save(&p).unwrap();
    assert_eq!(Settings::load(&p), s);
    std::fs::remove_file(p).unwrap();
    std::fs::remove_dir(dir).unwrap();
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
    assert_eq!(read("{}"), runner::Limits::default());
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
