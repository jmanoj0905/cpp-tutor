use cpp_tutor_cli::uidiff::{classify, diff_scenes, normalize_color, Allowed, Diff, DiffKind};
use layout::scene::{Border, BorderStyle, Font, Node, Scene};

fn node(id: &str, rect: [f32; 4]) -> Node {
    Node {
        id: id.into(),
        rect,
        fill: None,
        border: None,
        text: None,
        font: None,
        color: None,
        opacity: 1.0,
        z: 0,
    }
}

fn scene(nodes: Vec<Node>) -> Scene {
    Scene {
        case: "c".into(),
        window: [1440.0, 900.0],
        scale: 2.0,
        nodes,
    }
}

fn kinds(d: &[Diff]) -> Vec<DiffKind> {
    d.iter().map(|d| d.kind).collect()
}

fn rich(id: &str) -> Node {
    Node {
        fill: Some("#ffffff".into()),
        border: Some(Border {
            style: BorderStyle::Dotted,
            width: 1.0,
            color: "#000".into(),
        }),
        text: Some("x".into()),
        font: Some(Font {
            size: 12.0,
            weight: 500,
        }),
        color: Some("rgb(0, 0, 0)".into()),
        ..node(id, [0.0, 0.0, 10.0, 10.0])
    }
}

#[test]
fn identical_scenes_have_no_diffs() {
    let s = scene(vec![rich("a"), node("b", [1.0, 2.0, 3.0, 4.0])]);
    assert!(diff_scenes(&s, &s.clone()).is_empty());
}

#[test]
fn shift_of_1_5pt_is_geometry() {
    let w = scene(vec![node("a", [10.0, 0.0, 5.0, 5.0])]);
    let d = scene(vec![node("a", [11.5, 0.0, 5.0, 5.0])]);
    let diffs = diff_scenes(&w, &d);
    assert_eq!(kinds(&diffs), vec![DiffKind::Geometry]);
    assert_eq!(diffs[0].id, "a");
    assert_eq!(diffs[0].case, "c");
    assert_eq!(diffs[0].web, "[10,0,5,5]");
    assert_eq!(diffs[0].desktop, "[11.5,0,5,5]");
}

#[test]
fn shift_of_1pt_is_within_tolerance() {
    let w = scene(vec![node("a", [10.0, 0.0, 5.0, 5.0])]);
    let d = scene(vec![node("a", [11.0, 1.0, 5.0, 6.0])]);
    assert!(diff_scenes(&w, &d).is_empty());
}

#[test]
fn text_width_within_2pt_passes() {
    let mut a = node("t", [0.0, 0.0, 50.0, 10.0]);
    a.text = Some("hi".into());
    let mut b = a.clone();
    b.rect[2] = 52.0;
    assert!(diff_scenes(&scene(vec![a.clone()]), &scene(vec![b.clone()])).is_empty());
    b.rect[2] = 52.5;
    assert_eq!(
        kinds(&diff_scenes(&scene(vec![a]), &scene(vec![b]))),
        vec![DiffKind::Geometry]
    );
}

#[test]
fn hex_and_rgb_colours_compare_equal() {
    assert_eq!(normalize_color("#2452cc"), Some([36, 82, 204, 255]));
    assert_eq!(normalize_color("#fff"), Some([255, 255, 255, 255]));
    assert_eq!(normalize_color("rgba(0, 0, 0, 0.5)"), Some([0, 0, 0, 128]));
    assert_eq!(normalize_color("nonsense"), None);
    let mut a = node("a", [0.0; 4]);
    a.fill = Some("#2452cc".into());
    let mut b = a.clone();
    b.fill = Some("rgb(36, 82, 204)".into());
    assert!(diff_scenes(&scene(vec![a.clone()]), &scene(vec![b])).is_empty());
    let mut c = a.clone();
    c.fill = Some("#2452cd".into());
    assert_eq!(
        kinds(&diff_scenes(&scene(vec![a]), &scene(vec![c]))),
        vec![DiffKind::Paint]
    );
}

#[test]
fn missing_colour_equals_transparent() {
    let a = node("a", [0.0; 4]);
    let mut b = a.clone();
    b.fill = Some("transparent".into());
    b.color = Some("rgba(0,0,0,0)".into());
    assert!(diff_scenes(&scene(vec![a]), &scene(vec![b])).is_empty());
}

#[test]
fn font_weight_700_vs_500_is_type() {
    let mut a = rich("a");
    let mut b = a.clone();
    a.font = Some(Font {
        size: 12.0,
        weight: 700,
    });
    b.font = Some(Font {
        size: 12.0,
        weight: 500,
    });
    assert_eq!(
        kinds(&diff_scenes(&scene(vec![a]), &scene(vec![b]))),
        vec![DiffKind::Type]
    );
}

#[test]
fn text_differences_and_opacity_and_border() {
    let a = rich("a");
    let mut b = a.clone();
    b.text = Some("y".into());
    assert_eq!(
        kinds(&diff_scenes(&scene(vec![a.clone()]), &scene(vec![b]))),
        vec![DiffKind::Text]
    );
    let mut b = a.clone();
    b.opacity = 0.5;
    assert_eq!(
        kinds(&diff_scenes(&scene(vec![a.clone()]), &scene(vec![b]))),
        vec![DiffKind::Paint]
    );
    let mut b = a.clone();
    b.opacity = 1.005;
    assert!(diff_scenes(&scene(vec![a.clone()]), &scene(vec![b])).is_empty());
    let mut b = a.clone();
    b.border.as_mut().unwrap().style = BorderStyle::Solid;
    assert_eq!(
        kinds(&diff_scenes(&scene(vec![a]), &scene(vec![b]))),
        vec![DiffKind::Paint]
    );
}

#[test]
fn geometry_and_paint_are_two_diffs() {
    let mut a = node("a", [0.0, 0.0, 5.0, 5.0]);
    a.fill = Some("#000".into());
    let mut b = a.clone();
    b.rect[0] = 9.0;
    b.fill = Some("#fff".into());
    assert_eq!(
        kinds(&diff_scenes(&scene(vec![a]), &scene(vec![b]))),
        vec![DiffKind::Geometry, DiffKind::Paint]
    );
}

#[test]
fn missing_and_extra_nodes_reported() {
    let w = scene(vec![node("a", [0.0; 4]), node("only-web", [0.0; 4])]);
    let d = scene(vec![node("a", [0.0; 4]), node("only-desktop", [0.0; 4])]);
    let diffs = diff_scenes(&w, &d);
    assert_eq!(kinds(&diffs), vec![DiffKind::Missing, DiffKind::Extra]);
    assert_eq!(diffs[0].id, "only-web");
    assert_eq!(diffs[1].id, "only-desktop");
}

#[test]
fn overlap_with_swapped_z_is_stacking() {
    let mk = |za, zb| {
        let mut a = node("a", [0.0, 0.0, 10.0, 10.0]);
        let mut b = node("b", [5.0, 5.0, 10.0, 10.0]);
        a.z = za;
        b.z = zb;
        scene(vec![a, b])
    };
    let diffs = diff_scenes(&mk(0, 1), &mk(1, 0));
    assert_eq!(kinds(&diffs), vec![DiffKind::Stacking]);
    assert!(diff_scenes(&mk(0, 1), &mk(3, 7)).is_empty());
    // Disjoint nodes never report stacking.
    let far = |za, zb| {
        let mut a = node("a", [0.0, 0.0, 10.0, 10.0]);
        let mut b = node("b", [50.0, 50.0, 10.0, 10.0]);
        a.z = za;
        b.z = zb;
        scene(vec![a, b])
    };
    assert!(diff_scenes(&far(0, 1), &far(1, 0)).is_empty());
}

fn allow(case: &str, id: &str, kind: DiffKind) -> Allowed {
    Allowed {
        case: case.into(),
        id: id.into(),
        kind,
        reason: "r".into(),
        test: "t".into(),
    }
}

fn diff(case: &str, id: &str, kind: DiffKind) -> Diff {
    Diff {
        case: case.into(),
        id: id.into(),
        kind,
        web: String::new(),
        desktop: String::new(),
    }
}

#[test]
fn allowlist_classifies_subtree() {
    let diffs = vec![
        diff("c", "frame[0:main]/this", DiffKind::Missing),
        diff("c", "frame[0:main]/this/x/y", DiffKind::Missing),
        diff("c", "frame[0:main]/thisx", DiffKind::Missing),
        diff("c", "frame[0:main]/this/x", DiffKind::Geometry),
    ];
    let allowed = vec![allow("*", "frame[0:main]/this/**", DiffKind::Missing)];
    let r = classify(diffs, &allowed, &[scene(vec![])]);
    assert_eq!(r.classified.len(), 2);
    assert!(r.classified.iter().all(|(_, i)| *i == 0));
    assert_eq!(r.unclassified.len(), 2);
    assert!(r.stale.is_empty());
}

#[test]
fn allowlist_case_and_exact_id() {
    let allowed = vec![
        allow("other", "a", DiffKind::Paint),
        allow("c", "a", DiffKind::Paint),
    ];
    let r = classify(vec![diff("c", "a", DiffKind::Paint)], &allowed, &[]);
    assert_eq!(r.classified.len(), 1);
    assert_eq!(r.classified[0].1, 1);
    assert_eq!(r.stale, vec![0]);
}

#[test]
fn unused_allowlist_entry_is_stale() {
    let allowed = vec![allow("c", "gone", DiffKind::Missing)];
    let r = classify(vec![], &allowed, &[scene(vec![])]);
    assert_eq!(r.stale, vec![0]);
    assert!(r.unclassified.is_empty());
}

#[test]
fn allowlist_entry_too_broad_is_an_error() {
    let nodes = |n: usize| scene((0..n).map(|i| node(&format!("a/{i}"), [0.0; 4])).collect());
    let allowed = vec![allow("*", "a/**", DiffKind::Paint)];
    let r = classify(vec![], &allowed, &[nodes(21)]);
    assert_eq!(r.too_broad, vec![0]);
    let r = classify(vec![], &allowed, &[nodes(20)]);
    assert!(r.too_broad.is_empty());
}

#[test]
fn scene_json_round_trips_with_defaults() {
    let s: Scene = serde_json::from_str(
        r##"{"case":"c","window":[1,2],"scale":2,"nodes":[{"id":"a","rect":[0,0,1,1],
            "border":{"style":"dashed","width":1,"color":"#000"}}]}"##,
    )
    .unwrap();
    assert_eq!(s.nodes[0].opacity, 1.0);
    assert_eq!(s.nodes[0].z, 0);
    assert_eq!(
        s.nodes[0].border.as_ref().unwrap().style,
        BorderStyle::Dashed
    );
    let back = serde_json::to_value(&s).unwrap();
    assert!(back["nodes"][0].get("fill").is_none());
    let a: Vec<Allowed> = serde_json::from_str(
        r#"[{"case":"*","id":"x/**","kind":"Geometry","reason":"r","test":"t"}]"#,
    )
    .unwrap();
    assert_eq!(a[0].kind, DiffKind::Geometry);
}

#[test]
fn serialised_scenes_only_use_schema_keys() {
    let schema: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/ui-parity/scene.schema.json"
        ))
        .unwrap(),
    )
    .unwrap();
    let keys = |v: &serde_json::Value| -> Vec<String> {
        v["properties"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect()
    };
    let (top, node_k, border_k, font_k) = (
        keys(&schema),
        keys(&schema["$defs"]["node"]),
        keys(&schema["$defs"]["border"]),
        keys(&schema["$defs"]["font"]),
    );
    let mut full = rich("a");
    full.opacity = 0.5;
    full.z = 3;
    for sc in [scene(vec![full, node("b", [0.0; 4])]), scene(vec![])] {
        let v = serde_json::to_value(&sc).unwrap();
        for k in v.as_object().unwrap().keys() {
            assert!(top.contains(k), "scene key {k}");
        }
        for n in v["nodes"].as_array().unwrap() {
            for k in n.as_object().unwrap().keys() {
                assert!(node_k.contains(k), "node key {k}");
            }
            for k in n
                .get("border")
                .and_then(|b| b.as_object())
                .into_iter()
                .flat_map(|o| o.keys())
            {
                assert!(border_k.contains(k), "border key {k}");
            }
            for k in n
                .get("font")
                .and_then(|b| b.as_object())
                .into_iter()
                .flat_map(|o| o.keys())
            {
                assert!(font_k.contains(k), "font key {k}");
            }
        }
    }
}

#[test]
fn run_pairs_cases_and_reports_one_sided_ones() {
    use cpp_tutor_cli::uidiff::{run, Options};
    let root = std::env::temp_dir().join(format!("ui-diff-{}", std::process::id()));
    let (web, desk) = (root.join("web"), root.join("desktop"));
    std::fs::create_dir_all(&web).unwrap();
    std::fs::create_dir_all(&desk).unwrap();
    let put = |dir: &std::path::Path, name: &str, x: f32| {
        let mut s = scene(vec![node("a", [x, 0.0, 5.0, 5.0]), node("b", [0.0; 4])]);
        s.case = name.into();
        std::fs::write(
            dir.join(format!("{name}.json")),
            serde_json::to_string(&s).unwrap(),
        )
        .unwrap();
    };
    put(&web, "same", 0.0);
    put(&desk, "same", 0.0);
    let opts = |only: &[&str]| Options {
        web_dir: &web,
        desktop_dir: &desk,
        allowed: None,
        only: only.iter().map(|s| s.to_string()).collect(),
    };
    let (report, ok) = run(&opts(&[])).unwrap();
    assert!(ok, "{report}");
    put(&web, "shifted", 0.0);
    put(&desk, "shifted", 9.0);
    put(&web, "lonely", 0.0);
    let (report, ok) = run(&opts(&[])).unwrap();
    assert!(!ok);
    assert!(
        report.contains("unclassified shifted a Geometry"),
        "{report}"
    );
    assert!(
        report.contains("unclassified lonely: case present only on the web side"),
        "{report}"
    );
    let (report, ok) = run(&opts(&["b"])).unwrap();
    assert!(
        !report.contains("shifted a"),
        "--only b drops node a: {report}"
    );
    assert!(!ok); // the lonely case still fails under --only
    std::fs::remove_dir_all(&root).unwrap();
}
