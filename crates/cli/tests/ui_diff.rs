use cpp_tutor_cli::uidiff::{classify, diff_scenes, normalize_color, Allowed, Diff, DiffKind};
use layout::scene::{Border, BorderStyle, Edge, Font, Node, Scene};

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
            sides: None,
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

/// The desktop stores colours premultiplied in 8 bits, so a translucent
/// colour reads back with its channels a little off (rgba(85, 85, 85, 0.55)
/// becomes rgba(86, 86, 86, 0.55)). Colours compare as they composite.
#[test]
fn translucent_colours_compare_as_composited() {
    let mut a = node("a", [0.0; 4]);
    a.color = Some("#5555558c".into());
    a.fill = Some("#2e8b3d1f".into());
    let mut b = a.clone();
    b.color = Some("rgba(86, 86, 86, 0.55)".into());
    b.fill = Some("rgba(49, 140, 58, 0.12)".into());
    assert!(diff_scenes(&scene(vec![a.clone()]), &scene(vec![b])).is_empty());
    let mut c = a.clone();
    c.color = Some("rgba(96, 86, 86, 0.55)".into());
    assert_eq!(
        kinds(&diff_scenes(&scene(vec![a]), &scene(vec![c]))),
        vec![DiffKind::Paint]
    );
}

/// Chrome computes `color-mix(in srgb, ...)` as `color(srgb r g b [/ a])`,
/// channels 0..1.
#[test]
fn css_color_srgb_function_parses() {
    assert_eq!(
        normalize_color("color(srgb 0.99299 0.957941 0.8625)"),
        Some([253, 244, 220, 255])
    );
    assert_eq!(
        normalize_color("color(srgb 1 1 1 / 0.3)"),
        Some([255, 255, 255, 77])
    );
    assert_eq!(
        normalize_color("color(srgb 1 0 0 / 50%)"),
        Some([255, 0, 0, 128])
    );
    assert_eq!(normalize_color("color(display-p3 1 0 0)"), None);
    assert_eq!(normalize_color("color(srgb 1 0)"), None);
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
    assert_eq!(kinds(&diffs), vec![DiffKind::Stacking, DiffKind::Stacking]);
    assert_eq!(diffs[0].id, "a");
    assert_eq!(diffs[1].id, "b");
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
        count: None,
        digits: false,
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
fn allowlist_index_wildcard_matches_one_indexed_family() {
    // `vcr.mark[*]` is every step mark: any index, nothing else.
    let diffs = vec![
        diff("c", "vcr.mark[0]", DiffKind::Geometry),
        diff("c", "vcr.mark[16]", DiffKind::Geometry),
        diff("c", "vcr.mark[x]", DiffKind::Geometry),
        diff("c", "vcr.mark[3]/y", DiffKind::Geometry),
        diff("c", "vcr.marks[3]", DiffKind::Geometry),
        diff("c", "vcr.mark[]", DiffKind::Geometry),
    ];
    let allowed = vec![allow("*", "vcr.mark[*]", DiffKind::Geometry)];
    let r = classify(diffs, &allowed, &[scene(vec![])]);
    let ids: Vec<&str> = r.classified.iter().map(|(d, _)| d.id.as_str()).collect();
    assert_eq!(ids, ["vcr.mark[0]", "vcr.mark[16]"]);
    assert_eq!(r.unclassified.len(), 4);
    // The 20-node limit still holds per case.
    let marks = |n: usize| {
        scene(
            (0..n)
                .map(|i| node(&format!("vcr.mark[{i}]"), [0.0; 4]))
                .collect(),
        )
    };
    assert_eq!(classify(vec![], &allowed, &[marks(21)]).too_broad, vec![0]);
    assert!(classify(vec![], &allowed, &[marks(20)])
        .too_broad
        .is_empty());
}

#[test]
fn unused_allowlist_entry_is_stale() {
    let allowed = vec![allow("c", "gone", DiffKind::Missing)];
    let r = classify(vec![], &allowed, &[scene(vec![])]);
    assert_eq!(r.stale, vec![0]);
    assert!(r.unclassified.is_empty());
}

/// R26: `count: N` replaces the 20-node cap with the exact number of diffs
/// the entry classifies in its case, so a pair of entries over one family
/// (Geometry + Missing) pins the desktop's own mark count, not the union.
#[test]
fn allowlist_entry_with_count_matches_exactly() {
    let marks = |case: &str, n: usize| Scene {
        case: case.into(),
        ..scene(
            (0..n)
                .map(|i| node(&format!("vcr.mark[{i}]"), [0.0; 4]))
                .collect(),
        )
    };
    let entry = |n, kind| Allowed {
        count: Some(n),
        ..allow("c", "vcr.mark[*]", kind)
    };
    let diffs = |kind, n: usize| -> Vec<Diff> {
        (0..n)
            .map(|i| diff("c", &format!("vcr.mark[{i}]"), kind))
            .collect()
    };
    let r = classify(
        diffs(DiffKind::Extra, 45),
        &[entry(45, DiffKind::Extra)],
        &[marks("c", 45)],
    );
    assert!(r.too_broad.is_empty() && r.unclassified.is_empty());
    for have in [44, 46] {
        let r = classify(
            diffs(DiffKind::Extra, have),
            &[entry(45, DiffKind::Extra)],
            &[marks("c", 45)],
        );
        assert_eq!(r.too_broad, vec![0], "count 45, diffs {have}");
    }
    // Web 8 marks, desktop 7: 7 Geometry + 1 Missing. If the desktop drops
    // one more mark the node union stays 8, but the pair no longer matches.
    let pair = [entry(7, DiffKind::Geometry), entry(1, DiffKind::Missing)];
    let run = |geo: usize, missing: usize| {
        let mut d = diffs(DiffKind::Geometry, geo);
        d.extend(
            (geo..geo + missing).map(|i| diff("c", &format!("vcr.mark[{i}]"), DiffKind::Missing)),
        );
        classify(d, &pair, &[marks("c", 8)])
    };
    assert!(run(7, 1).too_broad.is_empty());
    assert_eq!(run(6, 2).too_broad, vec![0, 1]);
    // Another case does not count against it.
    let r = classify(
        diffs(DiffKind::Extra, 45),
        &[entry(45, DiffKind::Extra)],
        &[marks("c", 45), marks("other", 3)],
    );
    assert!(r.too_broad.is_empty());
}

/// `digits: true` takes a Text diff only when the texts match once each
/// digit run reads `#`: numbers may differ, wording may not.
#[test]
fn digits_entry_allows_numbers_but_not_wording() {
    let entry = Allowed {
        digits: true,
        ..allow("*", "vcr.counter", DiffKind::Text)
    };
    let text = |web: &str, desktop: &str| Diff {
        web: web.into(),
        desktop: desktop.into(),
        ..diff("c", "vcr.counter", DiffKind::Text)
    };
    let r = classify(
        vec![text("Step 12 of 70", "Step 9 of 45")],
        std::slice::from_ref(&entry),
        &[],
    );
    assert_eq!(r.classified.len(), 1);
    assert!(r.unclassified.is_empty());
    for (w, d) in [
        ("Step 12 of 70", "Steps 9 of 45"),
        ("Step 12 of 70", "Step 9 / 45"),
        ("Step 12 of 70", "Step 9"),
    ] {
        let r = classify(vec![text(w, d)], std::slice::from_ref(&entry), &[]);
        assert_eq!(r.unclassified.len(), 1, "{w:?} vs {d:?}");
        assert_eq!(r.stale, vec![0]);
    }
    // Without the flag any text is taken.
    let plain = allow("*", "vcr.counter", DiffKind::Text);
    let r = classify(vec![text("Step 1 of 2", "anything")], &[plain], &[]);
    assert_eq!(r.classified.len(), 1);
}

/// `digits` is meaningful only for Text entries.
#[test]
fn digits_needs_a_text_entry() {
    use cpp_tutor_cli::uidiff::check_allowed;
    let with = |kind| Allowed {
        digits: true,
        ..allow("*", "vcr.counter", kind)
    };
    assert!(check_allowed(&[with(DiffKind::Text)]).is_ok());
    assert!(check_allowed(&[with(DiffKind::Geometry)]).is_err());
}

/// Two nodes with one id in a scene are an error naming the case and id.
#[test]
fn duplicate_node_ids_are_rejected() {
    use cpp_tutor_cli::uidiff::{check_unique_ids, run, Options};
    let mut s = scene(vec![node("stack", [0.0; 4]), node("stack", [1.0; 4])]);
    s.case = "dup".into();
    let err = check_unique_ids(&s).unwrap_err();
    assert!(err.contains("dup") && err.contains("stack"), "{err}");
    let root = std::env::temp_dir().join(format!("ui-diff-dup-{}", std::process::id()));
    let (web, desk) = (root.join("web"), root.join("desktop"));
    std::fs::create_dir_all(&web).unwrap();
    std::fs::create_dir_all(&desk).unwrap();
    std::fs::write(web.join("dup.json"), serde_json::to_string(&s).unwrap()).unwrap();
    s.nodes.pop();
    std::fs::write(desk.join("dup.json"), serde_json::to_string(&s).unwrap()).unwrap();
    let err = run(&Options {
        web_dir: &web,
        desktop_dir: &desk,
        allowed: None,
        only: vec![],
    })
    .unwrap_err();
    assert!(
        err.contains("dup.json") && err.contains("duplicate node id stack"),
        "{err}"
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn allowlist_entry_without_count_keeps_the_cap() {
    let nodes = |n: usize| {
        scene(
            (0..n)
                .map(|i| node(&format!("vcr.mark[{i}]"), [0.0; 4]))
                .collect(),
        )
    };
    let allowed = vec![allow("*", "vcr.mark[*]", DiffKind::Extra)];
    assert_eq!(classify(vec![], &allowed, &[nodes(45)]).too_broad, vec![0]);
    assert!(classify(vec![], &allowed, &[nodes(20)])
        .too_broad
        .is_empty());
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
    let edge_k = keys(&schema["$defs"]["edge"]);
    let mut full = rich("a");
    full.border.as_mut().unwrap().sides = Some(sides_with_bottom("#f00"));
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
            for e in n["border"]["sides"].as_array().into_iter().flatten() {
                for k in e.as_object().unwrap().keys() {
                    assert!(edge_k.contains(k), "edge key {k}");
                }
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

fn edge(color: &str) -> Edge {
    Edge {
        style: BorderStyle::Solid,
        width: 1.0,
        color: color.into(),
    }
}

fn none_edge() -> Edge {
    Edge {
        style: BorderStyle::None,
        width: 0.0,
        color: "#000".into(),
    }
}

/// top, right, bottom, left: only the bottom edge is drawn.
fn sides_with_bottom(color: &str) -> [Edge; 4] {
    [none_edge(), none_edge(), edge(color), none_edge()]
}

fn bottom_only(id: &str, color: &str) -> Node {
    let mut n = node(id, [0.0, 0.0, 10.0, 10.0]);
    n.border = Some(Border {
        style: BorderStyle::None,
        width: 0.0,
        color: "#000".into(),
        sides: Some(sides_with_bottom(color)),
    });
    n
}

#[test]
fn single_bottom_border_equal_has_no_diff() {
    let a = scene(vec![bottom_only("a", "#2452cc")]);
    let b = scene(vec![bottom_only("a", "rgb(36, 82, 204)")]);
    assert!(diff_scenes(&a, &b).is_empty());
}

#[test]
fn colour_of_an_undrawn_side_is_ignored() {
    // The site records a `none` side in the element's colour (blue on
    // `.frame-name`), the desktop in its own; neither is painted.
    let a = scene(vec![bottom_only("a", "#111111")]);
    let mut b = scene(vec![bottom_only("a", "#111111")]);
    let n = &mut b.nodes[0];
    let border = n.border.as_mut().unwrap();
    border.color = "#2452cc".into();
    for side in [0, 1, 3] {
        border.sides.as_mut().unwrap()[side].color = "#2452cc".into();
    }
    assert!(diff_scenes(&a, &b).is_empty());
}

#[test]
fn bottom_edge_colour_differs_is_one_paint_diff_naming_the_edge() {
    let a = scene(vec![bottom_only("a", "#2452cc")]);
    let b = scene(vec![bottom_only("a", "#ff0000")]);
    let diffs = diff_scenes(&a, &b);
    assert_eq!(kinds(&diffs), vec![DiffKind::Paint]);
    assert!(
        diffs[0].web.contains("bottom") && diffs[0].web.contains("#2452cc"),
        "{:?}",
        diffs[0]
    );
    assert!(diffs[0].desktop.contains("bottom") && diffs[0].desktop.contains("#ff0000"));
}

#[test]
fn uniform_border_equals_four_equal_sides() {
    let mut a = node("a", [0.0, 0.0, 10.0, 10.0]);
    a.border = Some(Border {
        style: BorderStyle::Solid,
        width: 1.0,
        color: "#000".into(),
        sides: None,
    });
    let mut b = a.clone();
    b.border.as_mut().unwrap().sides =
        Some([edge("#000"), edge("#000"), edge("#000"), edge("#000")]);
    assert!(diff_scenes(&scene(vec![a.clone()]), &scene(vec![b])).is_empty());
    let mut c = a.clone();
    c.border.as_mut().unwrap().sides =
        Some([edge("#000"), edge("#000"), edge("#000"), edge("#111")]);
    let diffs = diff_scenes(&scene(vec![a]), &scene(vec![c]));
    assert_eq!(kinds(&diffs), vec![DiffKind::Paint]);
    assert!(diffs[0].desktop.contains("left"));
}

#[test]
fn one_node_overlapping_two_others_is_one_stacking_diff() {
    let mk = |za: i32, zb: i32, zc: i32| {
        let mut a = node("a", [0.0, 0.0, 10.0, 10.0]);
        let mut b = node("b", [5.0, 5.0, 10.0, 10.0]);
        let mut c = node("c", [2.0, 2.0, 4.0, 4.0]);
        a.z = za;
        b.z = zb;
        c.z = zc;
        // b and c do not overlap (c ends at 6, b starts at 5: they do overlap), keep b/c order fixed.
        scene(vec![a, b, c])
    };
    // web: a lowest. desktop: a highest. b/c keep their relative order.
    let diffs = diff_scenes(&mk(0, 1, 2), &mk(5, 1, 2));
    let stacking: Vec<&Diff> = diffs
        .iter()
        .filter(|d| d.kind == DiffKind::Stacking)
        .collect();
    let ids: Vec<&str> = stacking.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, vec!["a", "b", "c"]);
    assert!(
        stacking[0].web.contains('b') && stacking[0].web.contains('c'),
        "{:?}",
        stacking[0]
    );
}

#[test]
fn unknown_keys_are_rejected() {
    let node_typo = r##"{"case":"c","window":[1,2],"scale":2,"nodes":[{"id":"a","rect":[0,0,1,1],"fil":"#000"}]}"##;
    assert!(serde_json::from_str::<Scene>(node_typo).is_err());
    let scene_typo = r##"{"case":"c","window":[1,2],"scale":2,"nodes":[],"extra":1}"##;
    assert!(serde_json::from_str::<Scene>(scene_typo).is_err());
    let allowed_typo = r##"[{"case":"*","id":"x","kind":"Paint","reason":"r","tset":"t"}]"##;
    assert!(serde_json::from_str::<Vec<Allowed>>(allowed_typo).is_err());
    let font_typo = r##"{"id":"a","rect":[0,0,1,1],"font":{"size":1,"weight":4,"wieght":1}}"##;
    assert!(serde_json::from_str::<Node>(font_typo).is_err());
}

#[test]
fn only_ignores_allowlist_entries_for_other_areas() {
    use cpp_tutor_cli::uidiff::{run, Options};
    let root = std::env::temp_dir().join(format!("ui-diff-only-{}", std::process::id()));
    let (web, desk) = (root.join("web"), root.join("desktop"));
    std::fs::create_dir_all(&web).unwrap();
    std::fs::create_dir_all(&desk).unwrap();
    for dir in [&web, &desk] {
        let mut s = scene(vec![
            node("code.line[1]", [0.0; 4]),
            node("stack/x", [0.0; 4]),
        ]);
        s.case = "k".into();
        std::fs::write(dir.join("k.json"), serde_json::to_string(&s).unwrap()).unwrap();
    }
    let allow_path = root.join("allowed.json");
    let entries = vec![
        allow("*", "frame[0:main]/this/**", DiffKind::Missing),
        allow("*", "stack/**", DiffKind::Paint),
    ];
    std::fs::write(&allow_path, serde_json::to_string(&entries).unwrap()).unwrap();
    let opts = |only: &[&str]| Options {
        web_dir: &web,
        desktop_dir: &desk,
        allowed: Some(&allow_path),
        only: only.iter().map(|s| s.to_string()).collect(),
    };
    let (report, ok) = run(&opts(&["code."])).unwrap();
    assert!(ok, "{report}");
    // A pattern inside the prefix, or a prefix inside the pattern, is still checked.
    let (report, ok) = run(&opts(&["stack"])).unwrap();
    assert!(
        !ok && report.contains("stale allowlist entry 1"),
        "{report}"
    );
    // Without --only both are stale.
    let (report, ok) = run(&opts(&[])).unwrap();
    assert!(
        !ok && report.contains("entry 0") && report.contains("entry 1"),
        "{report}"
    );
    std::fs::remove_dir_all(&root).unwrap();
}

/// `--only` scopes the count check like the stale check: an entry outside
/// the prefixes is skipped, one inside still has to match exactly.
#[test]
fn only_scopes_counted_entries() {
    use cpp_tutor_cli::uidiff::{run, Options};
    let root = std::env::temp_dir().join(format!("ui-diff-count-{}", std::process::id()));
    let (web, desk) = (root.join("web"), root.join("desktop"));
    std::fs::create_dir_all(&web).unwrap();
    std::fs::create_dir_all(&desk).unwrap();
    let write = |dir: &std::path::Path, nodes| {
        let mut s = scene(nodes);
        s.case = "k".into();
        std::fs::write(dir.join("k.json"), serde_json::to_string(&s).unwrap()).unwrap();
    };
    write(&web, vec![node("stack/x", [0.0; 4])]);
    write(
        &desk,
        vec![
            node("stack/x", [0.0; 4]),
            node("vcr.mark[0]", [0.0; 4]),
            node("vcr.mark[1]", [0.0; 4]),
        ],
    );
    let allow_path = root.join("allowed.json");
    let check = |count: usize, only: &[&str]| {
        let mut e = allow("k", "vcr.mark[*]", DiffKind::Extra);
        e.count = Some(count);
        std::fs::write(&allow_path, serde_json::to_string(&vec![e]).unwrap()).unwrap();
        run(&Options {
            web_dir: &web,
            desktop_dir: &desk,
            allowed: Some(&allow_path),
            only: only.iter().map(|s| s.to_string()).collect(),
        })
        .unwrap()
    };
    // The two desktop marks are two Extra diffs.
    for only in [&[][..], &["vcr"], &["stack"]] {
        let (report, ok) = check(2, only);
        assert!(ok, "{only:?}: {report}");
    }
    let (report, ok) = check(3, &["vcr"]);
    assert!(
        !ok && report.contains("does not classify exactly 3 diffs"),
        "{report}"
    );
    let (report, ok) = check(3, &["stack"]);
    assert!(ok, "{report}");
    std::fs::remove_dir_all(&root).unwrap();
}

/// A counted entry must name one case and a `name[*]` family.
#[test]
fn count_entries_need_a_case_and_a_family() {
    use cpp_tutor_cli::uidiff::check_allowed;
    let counted = |case: &str, id: &str| {
        let mut e = allow(case, id, DiffKind::Extra);
        e.count = Some(3);
        e
    };
    assert!(check_allowed(&[counted("k", "vcr.mark[*]")]).is_ok());
    assert!(check_allowed(&[counted("*", "vcr.mark[*]")]).is_err());
    assert!(check_allowed(&[counted("k", "stack/**")]).is_err());
    assert!(check_allowed(&[counted("k", "vcr.mark[3]")]).is_err());
    assert!(check_allowed(&[allow("*", "stack/**", DiffKind::Paint)]).is_ok());
}

/// Every `test` an allowlist entry cites (`file › [mod::]fn`, separated by
/// `; `) names a function that exists in that file, and an entry pinned
/// only by `#[ignore]`d tests says in its reason that its pin is gated.
#[test]
fn allowlist_tests_exist() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = std::fs::read_to_string(root.join("tests/ui-parity/allowed.json")).unwrap();
    let allowed: Vec<Allowed> = serde_json::from_str(&text).unwrap();
    assert!(!allowed.is_empty());
    let mut files: std::collections::HashMap<String, Vec<String>> = Default::default();
    for (i, a) in allowed.iter().enumerate() {
        let mut all_gated = true;
        for pin in a.test.split("; ") {
            let (file, path) = pin
                .split_once(" › ")
                .unwrap_or_else(|| panic!("entry {i}: test {pin:?} is not `file › fn`"));
            let lines = files.entry(file.to_string()).or_insert_with(|| {
                std::fs::read_to_string(root.join(file))
                    .unwrap_or_else(|e| panic!("entry {i}: {file}: {e}"))
                    .lines()
                    .map(str::to_string)
                    .collect()
            });
            let mut segs: Vec<&str> = path.split("::").collect();
            let name = segs.pop().unwrap();
            for m in segs {
                assert!(
                    lines
                        .iter()
                        .any(|l| l.trim_start().starts_with(&format!("mod {m} "))),
                    "entry {i}: no `mod {m}` in {file}"
                );
            }
            let decl = format!("fn {name}(");
            let at = lines
                .iter()
                .position(|l| l.contains(&decl))
                .unwrap_or_else(|| panic!("entry {i}: no `fn {name}` in {file}"));
            let gated = lines[at.saturating_sub(4)..at]
                .iter()
                .any(|l| l.contains("#[ignore"));
            all_gated &= gated;
        }
        if all_gated {
            assert!(
                a.reason.contains("Gated pin"),
                "entry {i} ({} {}) is pinned only by #[ignore]d tests; say so in its reason",
                a.case,
                a.id
            );
        }
    }
}
