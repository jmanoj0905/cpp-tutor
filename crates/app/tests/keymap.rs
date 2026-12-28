use cpp_tutor_app::keymap::*;
fn key(s: &str) -> KeyDescriptor<'_> {
    KeyDescriptor {
        key: s,
        ..Default::default()
    }
}
#[test]
fn navigation_in_trace_only() {
    for (k, a, repeat) in [
        ("ArrowLeft", Action::Prev, true),
        ("ArrowRight", Action::Next, true),
        ("ArrowDown", Action::Over, true),
        ("ArrowUp", Action::Out, false),
        ("Home", Action::First, false),
        ("End", Action::Last, false),
        ("t", Action::ToggleTree, false),
    ] {
        let mut c = ShortcutContext::default();
        let mut e = key(k);
        assert_eq!(resolve_shortcut(&e, &c), None);
        c.trace = true;
        assert_eq!(resolve_shortcut(&e, &c), Some(a));
        e.repeat = true;
        assert_eq!(resolve_shortcut(&e, &c), repeat.then_some(a));
        for mut m in [key(k); 4].into_iter().enumerate() {
            match m.0 {
                0 => m.1.ctrl = true,
                1 => m.1.alt = true,
                2 => m.1.shift = true,
                _ => m.1.meta = true,
            };
            let hit = match (m.1.shift, k) {
                (true, "ArrowLeft") => Some(Action::PrevHit),
                (true, "ArrowRight") => Some(Action::NextHit),
                _ => None,
            };
            assert_eq!(resolve_shortcut(&m.1, &c), hit);
        }
        c.editable = true;
        assert_eq!(resolve_shortcut(&key(k), &c), None);
    }
}
#[test]
fn visualize_exact_modifiers() {
    for meta in [true, false] {
        let mut e = key("Enter");
        e.ctrl = !meta;
        e.meta = meta;
        let mut c = ShortcutContext {
            editable: true,
            ..Default::default()
        };
        assert_eq!(resolve_shortcut(&e, &c), Some(Action::Visualize));
        for bad in [
            key("Enter"),
            KeyDescriptor {
                ctrl: true,
                meta: true,
                ..e
            },
            KeyDescriptor { shift: true, ..e },
            KeyDescriptor { alt: true, ..e },
            KeyDescriptor { repeat: true, ..e },
            KeyDescriptor {
                prevented: true,
                ..e
            },
        ] {
            assert_eq!(resolve_shortcut(&bad, &c), None);
        }
        c.trace = true;
        assert_eq!(resolve_shortcut(&e, &c), None);
    }
}
#[test]
fn escape_and_palette_priority() {
    let mut c = ShortcutContext {
        trace: true,
        editable: true,
        help: true,
        palette: true,
        ..Default::default()
    };
    for a in [Action::ClosePalette, Action::CloseHelp, Action::Dismiss] {
        assert_eq!(resolve_shortcut(&key("Escape"), &c), Some(a));
        match a {
            Action::ClosePalette => c.palette = false,
            Action::CloseHelp => c.help = false,
            _ => {}
        }
    }
    c.trace = false;
    assert_eq!(resolve_shortcut(&key("Escape"), &c), None);
    c.loading = true;
    assert_eq!(resolve_shortcut(&key("Escape"), &c), Some(Action::Stop));
    for (meta, ctrl, shift) in [
        (true, false, false),
        (true, false, true),
        (false, true, true),
    ] {
        assert_eq!(
            resolve_shortcut(
                &KeyDescriptor {
                    meta,
                    ctrl,
                    shift,
                    ..key("K")
                },
                &c
            ),
            Some(Action::TogglePalette)
        );
    }
    assert_eq!(
        resolve_shortcut(
            &KeyDescriptor {
                ctrl: true,
                ..key("k")
            },
            &c
        ),
        None
    );
}
#[test]
fn help_and_unbound_keys() {
    for trace in [true, false] {
        let c = ShortcutContext {
            trace,
            ..Default::default()
        };
        for shift in [true, false] {
            let e = KeyDescriptor { shift, ..key("?") };
            assert_eq!(resolve_shortcut(&e, &c), Some(Action::ToggleHelp));
            assert_eq!(
                resolve_shortcut(
                    &e,
                    &ShortcutContext {
                        editable: true,
                        ..c
                    }
                ),
                None
            );
        }
        for e in [
            key("other"),
            KeyDescriptor {
                alt: true,
                ..key("?")
            },
            KeyDescriptor {
                repeat: true,
                ..key("?")
            },
            KeyDescriptor {
                ctrl: true,
                ..key("?")
            },
            KeyDescriptor {
                repeat: true,
                ..key("Escape")
            },
        ] {
            assert_eq!(resolve_shortcut(&e, &c), None);
        }
    }
}
/// Ctrl/Cmd+Enter does nothing while a run is loading; Esc does nothing in
/// edit mode with a modifier or on key repeat; Cmd/Ctrl +, − and 0 resolve
/// to the font size actions even while typing, and only with one of Cmd or
/// Ctrl.
#[test]
fn loading_escape_edges_and_font_keys() {
    let enter = KeyDescriptor {
        meta: true,
        ..key("Enter")
    };
    let loading = ShortcutContext {
        loading: true,
        ..Default::default()
    };
    assert_eq!(resolve_shortcut(&enter, &loading), None);
    let trace = ShortcutContext {
        trace: true,
        ..Default::default()
    };
    for e in [
        KeyDescriptor {
            repeat: true,
            ..key("Escape")
        },
        KeyDescriptor {
            shift: true,
            ..key("Escape")
        },
        KeyDescriptor {
            meta: true,
            ..key("Escape")
        },
    ] {
        assert_eq!(resolve_shortcut(&e, &trace), None);
    }
    let typing = ShortcutContext {
        editable: true,
        ..Default::default()
    };
    for (k, shift, a) in [
        ("=", false, Action::FontBigger),
        ("+", true, Action::FontBigger),
        ("+", false, Action::FontBigger),
        ("-", false, Action::FontSmaller),
        ("0", false, Action::FontReset),
    ] {
        for (meta, ctrl) in [(true, false), (false, true)] {
            let e = KeyDescriptor {
                meta,
                ctrl,
                shift,
                ..key(k)
            };
            assert_eq!(resolve_shortcut(&e, &typing), Some(a), "{k}");
        }
        assert_eq!(resolve_shortcut(&key(k), &typing), None, "plain {k}");
        let both = KeyDescriptor {
            meta: true,
            ctrl: true,
            ..key(k)
        };
        assert_eq!(resolve_shortcut(&both, &typing), None);
    }
}

/// Escape never throws a run away; ⌘E goes back to the code.
#[test]
fn only_command_e_leaves_a_run() {
    let e = KeyDescriptor {
        meta: true,
        ..key("e")
    };
    let mut c = ShortcutContext::default();
    assert_eq!(resolve_shortcut(&e, &c), None);
    c.trace = true;
    assert_eq!(resolve_shortcut(&e, &c), Some(Action::Stop));
    assert_eq!(resolve_shortcut(&key("e"), &c), None);
    assert_eq!(resolve_shortcut(&key("Escape"), &c), Some(Action::Dismiss));
    c.palette = true;
    assert_eq!(resolve_shortcut(&e, &c), None);
}

/// What the help and the tooltips say is what the keys do.
#[test]
fn every_shown_shortcut_runs_its_command() {
    let want = [
        ("visualize", Action::Visualize),
        ("next", Action::Next),
        ("prev", Action::Prev),
        ("over", Action::Over),
        ("out", Action::Out),
        ("next-hit", Action::NextHit),
        ("prev-hit", Action::PrevHit),
        ("first", Action::First),
        ("last", Action::Last),
        ("stop", Action::Stop),
        ("dismiss", Action::Dismiss),
        ("toggle-tree", Action::ToggleTree),
        ("palette", Action::TogglePalette),
        ("help", Action::ToggleHelp),
        ("font-bigger", Action::FontBigger),
        ("font-smaller", Action::FontSmaller),
        ("font-reset", Action::FontReset),
    ];
    // Keys only the menu bar has.
    let menu = ["open", "save", "save-as", "quit"];
    for (id, shown) in SHORTCUTS.iter().flat_map(|s| s.keys) {
        // Elsewhere the keys are written out: Ctrl+Shift+S.
        let mac = shown
            .replace("Ctrl+Shift+", "⇧⌘")
            .replace("Ctrl+", "⌘")
            .replace("Shift+", "⇧");
        if menu.contains(id) {
            if MAC {
                assert!(cpp_tutor_app::menu::accelerator(id).is_some(), "{id}");
            } else {
                assert!(shown.starts_with("Ctrl+"), "{id}");
            }
            continue;
        }
        let (mut name, mut e) = (mac.as_str(), key(""));
        while let Some(c) = name.chars().next().filter(|c| "⌘⇧".contains(*c)) {
            match c {
                '⌘' => e.meta = true,
                _ => e.shift = true,
            }
            name = &name[c.len_utf8()..];
        }
        e.key = match name {
            "→" => "ArrowRight",
            "←" => "ArrowLeft",
            "↓" => "ArrowDown",
            "↑" => "ArrowUp",
            "Esc" => "Escape",
            "T" => "t",
            other => other,
        };
        let c = ShortcutContext {
            trace: *id != "visualize",
            ..Default::default()
        };
        let does = want.iter().find(|w| w.0 == *id).map(|w| w.1);
        assert!(does.is_some(), "{id} is not checked here");
        assert_eq!(resolve_shortcut(&e, &c), does, "{id}: {shown}");
    }
    assert_eq!(tip("One step", "next"), "One step  (→)");
    assert_eq!(
        tip("Remove all breakpoints", "clear-bp"),
        "Remove all breakpoints"
    );
}

#[test]
fn the_key_for_commands_is_command_on_a_mac_and_ctrl_elsewhere() {
    use eframe::egui::{Key, Modifiers};
    let command = Modifiers {
        mac_cmd: true,
        command: true,
        ..Modifiers::NONE
    };
    let ctrl = Modifiers::CTRL;
    assert_eq!(held(&command, true), (true, false));
    assert_eq!(held(&ctrl, true), (false, true));
    assert_eq!(held(&(ctrl | Modifiers::COMMAND), false), (true, false));
    assert_eq!(held(&Modifiers::SHIFT, false), (false, false));
    assert_eq!(menu_key(Key::S, &ctrl), Some("save"));
    assert_eq!(
        menu_key(Key::S, &(ctrl | Modifiers::SHIFT)),
        Some("save-as")
    );
    assert_eq!(menu_key(Key::S, &(ctrl | Modifiers::ALT)), None);
    assert_eq!(menu_key(Key::S, &Modifiers::NONE), None);
}
