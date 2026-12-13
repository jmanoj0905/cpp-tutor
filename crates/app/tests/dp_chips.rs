use cpp_tutor_app::views::dp_panel::{Chip, ChipStore};
#[test]
fn chip_state_survives_rerun() {
    let path = std::env::temp_dir().join(format!("cpp-tutor-chips-{}.json", std::process::id()));
    let mut chips = ChipStore::default();
    chips.set("code", "frame:0:table", Chip::Promoted);
    chips.set("code", "global:other", Chip::Demoted);
    chips.save(&path).unwrap();
    let loaded = ChipStore::load(&path);
    std::fs::remove_file(path).unwrap();
    assert_eq!(loaded.get("code", "frame:0:table"), Some(Chip::Promoted));
    assert_eq!(loaded.get("code", "global:other"), Some(Chip::Demoted));
    assert_eq!(loaded.get("other", "frame:0:table"), None);
    assert_eq!(loaded.get("code", "other"), None);
}
#[test]
fn rerun_preserves_invocation_but_ignores_stack_relocation() {
    let mut chips = ChipStore::default();
    chips.set("a", "stack-main_0x1FFF000AC0_0-dp", Chip::Promoted);
    assert_eq!(
        chips.get("a", "stack-main_0xDCBA_0-dp"),
        Some(Chip::Promoted)
    );
    assert_eq!(chips.get("a", "stack-main_0xDCBA_1-dp"), None);
}
