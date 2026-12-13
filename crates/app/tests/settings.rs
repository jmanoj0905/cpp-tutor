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
