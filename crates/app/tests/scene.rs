use cpp_tutor_app::scene::{FontSpec, Line, NodeStyle, SceneRecorder};
use cpp_tutor_app::theme::Theme;
use eframe::egui::{pos2, Rect};
use layout::scene::{BorderStyle, Scene};
use std::path::{Path, PathBuf};
use std::process::Command;

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), eframe::egui::vec2(w, h))
}

#[test]
fn recorder_off_records_nothing() {
    let mut s = SceneRecorder::off();
    assert!(!s.recording());
    s.node(
        || panic!("the id closure must not run when off"),
        r(0., 0., 10., 10.),
        NodeStyle::new().fill(Theme::INK),
    );
    assert!(s.take().is_empty());
}

#[test]
fn recorder_on_keeps_order() {
    let mut s = SceneRecorder::on();
    s.node(|| "topbar".into(), r(0., 0., 1440., 44.), NodeStyle::new());
    s.node(
        || "topbar.run".into(),
        r(1.004, 2.006, 30.333, 20.),
        NodeStyle::new().border(Line::dotted(Theme::INK)).text(
            "  STOP \n now ",
            FontSpec::mono(12.),
            Theme::BLUE,
        ),
    );
    // Scrolled out of its viewport: left out.
    let prev = s.clip(r(0., 100., 100., 100.));
    s.node(|| "gone".into(), r(0., 0., 10., 50.), NodeStyle::new());
    // Partly visible: kept with its full rect.
    s.node(|| "partly".into(), r(0., 90., 10., 20.), NodeStyle::new());
    s.clip(prev);
    let nodes = s.take();
    let ids: Vec<_> = nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, ["topbar", "topbar.run", "partly"]);
    let run = &nodes[1];
    assert_eq!(run.rect, [1., 2.01, 30.33, 20.]);
    assert_eq!(run.text.as_deref(), Some("STOP now"));
    assert_eq!(run.color.as_deref(), Some("#2452cc"));
    let b = run.border.as_ref().unwrap();
    assert_eq!(
        (b.style, b.width, b.color.as_str()),
        (BorderStyle::Dotted, 1., "#111111")
    );
    assert_eq!(nodes[2].rect, [0., 90., 10., 20.]);
    assert!(s.take().is_empty(), "take drains");
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn dump(case: &str, scale: u32, out: &Path) -> Scene {
    let status = Command::new(env!("CARGO_BIN_EXE_cpp-tutor-app"))
        .current_dir(root())
        .args(["--dump-scene", case, "--out"])
        .arg(out)
        .args(["--scale", &scale.to_string()])
        .status()
        .unwrap();
    assert!(status.success(), "dump {case} at scale {scale}");
    let png = image::open(out.join(format!("{case}.png"))).unwrap();
    assert_eq!((png.width(), png.height()), (1440 * scale, 900 * scale));
    let json = std::fs::read_to_string(out.join(format!("{case}.json"))).unwrap();
    serde_json::from_str(&json).unwrap()
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn scene_rects_independent_of_scale() {
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let dir = std::env::temp_dir().join(format!("cpp-tutor-scene-{}", std::process::id()));
    let (one, two) = (dir.join("1"), dir.join("2"));
    let a = dump("stl-node-containers", 1, &one);
    let b = dump("stl-node-containers", 2, &two);
    let again = dump("stl-node-containers", 2, &dir.join("again"));
    let _ = std::fs::remove_dir_all(&dir);
    // Nothing time- or pointer-dependent leaks into a scene, except the
    // elapsed recording time, which is its own node.
    let timeless = |s: &Scene| {
        let mut s = s.clone();
        for n in &mut s.nodes {
            if n.id == "vcr.elapsed" {
                n.text = None
            }
        }
        serde_json::to_string(&s).unwrap()
    };
    assert!(
        timeless(&b) == timeless(&again),
        "two dumps of one case differ"
    );
    let text = |id: &str| {
        b.nodes
            .iter()
            .find(|n| n.id == id)
            .and_then(|n| n.text.clone())
            .unwrap_or_else(|| panic!("no text on {id}"))
    };
    assert!(
        text("vcr.counter").starts_with("Step "),
        "{}",
        text("vcr.counter")
    );
    assert!(!text("vcr.counter").contains('·'));
    assert!(
        text("vcr.elapsed").ends_with(" s"),
        "{}",
        text("vcr.elapsed")
    );
    assert_eq!(
        (a.case.as_str(), a.window, a.scale),
        ("stl-node-containers", [1440., 900.], 1.)
    );
    assert_eq!(b.scale, 2.);
    assert!(b.nodes.len() > 100, "{} nodes", b.nodes.len());
    for id in [
        "topbar",
        "topbar.run",
        "code.line[1]",
        "vcr.next",
        "frame[0:main]/m/[0]/@value",
    ] {
        assert!(b.nodes.iter().any(|n| n.id == id), "missing {id}");
    }
    let ids = |s: &Scene| s.nodes.iter().map(|n| n.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&a), ids(&b));
    // Boxes are laid out in points and match exactly. egui snaps a text
    // galley's glyph advances and row height to physical pixels, so a text
    // node's drawn extent may move by up to one pixel at scale 1.
    for (x, y) in a.nodes.iter().zip(&b.nodes) {
        let tol = if x.text.is_some() { 1.0 } else { 0.01 };
        for i in 0..4 {
            assert!(
                (x.rect[i] - y.rect[i]).abs() <= tol,
                "{}: {:?} at scale 1, {:?} at scale 2",
                x.id,
                x.rect,
                y.rect
            );
        }
    }
}

/// Runs `--dump-scene` against a cases file of its own: the app reads
/// `tests/ui-parity/cases.json` from its working directory.
fn dump_with_cases(dir: &Path, cases: &str, case: &str) -> (bool, String, Option<Scene>) {
    std::fs::create_dir_all(dir.join("tests/ui-parity")).unwrap();
    std::fs::write(dir.join("tests/ui-parity/cases.json"), cases).unwrap();
    let out = dir.join("out");
    let run = Command::new(env!("CARGO_BIN_EXE_cpp-tutor-app"))
        .current_dir(dir)
        .args(["--dump-scene", case, "--out"])
        .arg(&out)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&run.stderr).into_owned();
    let scene = std::fs::read_to_string(out.join(format!("{case}.json")))
        .ok()
        .map(|j| serde_json::from_str(&j).unwrap());
    (run.status.success(), stderr, scene)
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn dump_applies_state_actions_and_fails_on_unknown_ids() {
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let dir = std::env::temp_dir().join(format!("cpp-tutor-actions-{}", std::process::id()));
    let case = |id: &str, state: &str| {
        format!(
            r#"{{"id":"{id}","fixture":"stl/vector-bool","at":{{"line":10,"event":"step_line","occurrence":1}},"window":[1440,900],"fontSize":"M","state":{state}}}"#
        )
    };
    let cases = format!(
        "[{},{},{},{}]",
        case("plain", "[]"),
        case("dragged", r#"[{"drag":{"id":"divider","dx":-200,"dy":0}}]"#),
        case("acted", r#"[{"click":"code.line[7]"},{"key":"Home"}]"#),
        case("unknown", r#"[{"click":"no.such[node]"}]"#),
    );
    let (ok, err, plain) = dump_with_cases(&dir, &cases, "plain");
    assert!(ok, "{err}");
    let (ok, err, acted) = dump_with_cases(&dir, &cases, "acted");
    assert!(ok, "{err}");
    let (ok, err, dragged) = dump_with_cases(&dir, &cases, "dragged");
    assert!(ok, "{err}");
    let (ok, err, unknown) = dump_with_cases(&dir, &cases, "unknown");
    let _ = std::fs::remove_dir_all(&dir);
    let (plain, acted) = (plain.unwrap(), acted.unwrap());
    let has = |s: &Scene, id: &str| s.nodes.iter().any(|n| n.id == id);
    let counter = |s: &Scene| {
        s.nodes
            .iter()
            .find(|n| n.id == "vcr.counter")
            .and_then(|n| n.text.clone())
            .unwrap()
    };
    // The click set a breakpoint on line 7, the key went to the first step.
    assert!(!has(&plain, "code.breakpoint[7]"));
    assert!(has(&acted, "code.breakpoint[7]"));
    assert!(
        !counter(&plain).starts_with("Step 1 of"),
        "{}",
        counter(&plain)
    );
    assert!(
        counter(&acted).starts_with("Step 1 of"),
        "{}",
        counter(&acted)
    );
    // The drag moved the split divider left.
    let x = |s: &Scene| s.nodes.iter().find(|n| n.id == "divider").unwrap().rect[0];
    let moved = x(&plain) - x(&dragged.unwrap());
    assert!(moved > 150., "divider moved {moved} pt");
    // A click on an id the scene does not have fails the dump, loudly.
    assert!(!ok, "a click on an unknown id must fail the dump");
    assert!(unknown.is_none(), "no scene is written for a failed dump");
    assert!(err.contains("no node no.such[node] to click"), "{err}");
}
