use cpp_tutor_cli::uidiff::{run_report, Diff, DiffKind, Options};
use cpp_tutor_cli::uireport::{heatmap, write_report, CaseReport};
use image::{Rgba, RgbaImage};
use layout::scene::{Node, Scene};
use std::path::{Path, PathBuf};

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

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ui-report-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn heatmap_of_identical_images_is_transparent() {
    let a = RgbaImage::from_pixel(5, 3, Rgba([10, 20, 30, 255]));
    let h = heatmap(&a, &a.clone());
    assert_eq!(h.dimensions(), (5, 3));
    assert!(h.pixels().all(|p| p[3] == 0));
}

#[test]
fn heatmap_marks_changed_pixel() {
    let a = RgbaImage::from_pixel(4, 4, Rgba([0, 0, 0, 255]));
    let mut b = a.clone();
    b.put_pixel(2, 1, Rgba([0, 90, 10, 255]));
    let h = heatmap(&a, &b);
    let hot: Vec<_> = h.enumerate_pixels().filter(|(_, _, p)| p[3] != 0).collect();
    assert_eq!(hot.len(), 1);
    let (x, y, p) = hot[0];
    assert_eq!((x, y), (2, 1));
    assert_eq!(*p, Rgba([255, 0, 0, 90]));
}

#[test]
fn heatmap_compares_the_intersection() {
    let a = RgbaImage::from_pixel(4, 4, Rgba([0, 0, 0, 255]));
    let b = RgbaImage::from_pixel(2, 6, Rgba([255, 255, 255, 255]));
    let h = heatmap(&a, &b);
    assert_eq!(h.dimensions(), (2, 4));
    assert!(h.pixels().all(|p| p[3] == 255));
}

fn case(dir: &Path, name: &str) -> CaseReport {
    let d = Diff {
        case: name.into(),
        id: "topbar".into(),
        kind: DiffKind::Geometry,
        web: "[0,0,1,1]".into(),
        desktop: "[0,0,2,2]".into(),
    };
    CaseReport {
        case: name.into(),
        web_png: dir.join("web").join(format!("{name}.png")),
        desktop_png: dir.join("desktop").join(format!("{name}.png")),
        heat_png: dir.join("out/heat").join(format!("{name}.png")),
        diffs: vec![(d.clone(), None), (d, Some("known <b>reason</b>".into()))],
        nodes_web: vec![node("topbar", [0.0, 0.0, 1.0, 1.0])],
        nodes_desktop: vec![node("topbar", [0.0, 0.0, 2.0, 2.0])],
    }
}

#[test]
fn report_has_one_section_per_case_and_works_offline() {
    let dir = tmp("html");
    let out = dir.join("out/report.html");
    let (a, b) = (case(&dir, "a"), case(&dir, "b"));
    for c in [&a, &b] {
        for p in [&c.web_png, &c.desktop_png, &c.heat_png] {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            RgbaImage::new(1, 1).save(p).unwrap();
        }
    }
    write_report(&out, &[a, b]).unwrap();
    let html = std::fs::read_to_string(&out).unwrap();
    assert!(html.contains("data-case=\"a\""));
    assert!(html.contains("data-case=\"b\""));
    assert!(!html.contains("http://") && !html.contains("https://"));
    assert!(html.contains("src=\"../web/a.png\""), "{html}");
    assert!(html.contains("src=\"heat/a.png\""));
    assert!(!html.contains(dir.to_str().unwrap()), "no absolute paths");
    assert!(html.contains("known &lt;b&gt;reason"), "reason is escaped");
    // unclassified comes before classified
    assert!(
        html.find("class=\"diff unclassified\"").unwrap()
            < html.find("class=\"diff classified\"").unwrap()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn missing_pngs_get_a_placeholder() {
    let dir = tmp("missing");
    let out = dir.join("report.html");
    write_report(&out, &[case(&dir, "a")]).unwrap();
    let html = std::fs::read_to_string(&out).unwrap();
    assert!(html.contains("no reference screenshot"));
    assert!(html.contains("no desktop screenshot"));
    assert!(!html.contains("<img"), "{html}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn run_report_writes_page_and_heat_maps_and_keeps_exit_status() {
    let root = tmp("run");
    let (web, desk) = (root.join("web"), root.join("desktop"));
    std::fs::create_dir_all(&web).unwrap();
    std::fs::create_dir_all(&desk).unwrap();
    let put = |dir: &Path, name: &str, x: f32, px: u8| {
        let s = Scene {
            case: name.into(),
            window: [4.0, 4.0],
            scale: 2.0,
            nodes: vec![node("a", [x, 0.0, 5.0, 5.0])],
        };
        std::fs::write(
            dir.join(format!("{name}.json")),
            serde_json::to_string(&s).unwrap(),
        )
        .unwrap();
        RgbaImage::from_pixel(2, 2, Rgba([px, 0, 0, 255]))
            .save(dir.join(format!("{name}.png")))
            .unwrap();
    };
    put(&web, "c", 0.0, 0);
    put(&desk, "c", 9.0, 40);
    let out = root.join("rep/report.html");
    let opts = Options {
        web_dir: &web,
        desktop_dir: &desk,
        allowed: None,
        only: vec![],
    };
    let (_, ok) = run_report(&opts, Some(&out)).unwrap();
    assert!(!ok);
    let html = std::fs::read_to_string(&out).unwrap();
    assert!(html.contains("data-case=\"c\""));
    assert!(html.contains("src=\"../web/c.png\""));
    let heat = image::open(root.join("rep/heat/c.png")).unwrap().to_rgba8();
    assert_eq!(heat.get_pixel(0, 0)[3], 40);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn overlay_sizes_images_against_the_web_image() {
    let dir = tmp("overlay");
    let c = case(&dir, "a");
    for (p, w, h) in [
        (&c.web_png, 100, 50),
        (&c.desktop_png, 50, 50),
        (&c.heat_png, 50, 50),
    ] {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        RgbaImage::new(w, h).save(p).unwrap();
    }
    let out = dir.join("out/report.html");
    write_report(&out, &[c]).unwrap();
    let html = std::fs::read_to_string(&out).unwrap();
    assert!(
        html.contains("alt=\"desktop\" style=\"width:50%;opacity:0.5\""),
        "{html}"
    );
    assert!(
        html.contains("alt=\"heat map\" style=\"width:50%\""),
        "{html}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn header_totals_match_the_cli_and_one_sided_cases_get_a_section() {
    let root = tmp("onesided");
    let (web, desk) = (root.join("web"), root.join("desktop"));
    std::fs::create_dir_all(&web).unwrap();
    std::fs::create_dir_all(&desk).unwrap();
    let put = |dir: &Path, name: &str| {
        let s = Scene {
            case: name.into(),
            window: [4.0, 4.0],
            scale: 2.0,
            nodes: vec![node("a", [0.0; 4])],
        };
        std::fs::write(
            dir.join(format!("{name}.json")),
            serde_json::to_string(&s).unwrap(),
        )
        .unwrap();
    };
    put(&web, "same");
    put(&desk, "same");
    put(&web, "lonely");
    RgbaImage::new(2, 2).save(web.join("lonely.png")).unwrap();
    let out = root.join("report.html");
    let opts = Options {
        web_dir: &web,
        desktop_dir: &desk,
        allowed: None,
        only: vec![],
    };
    let (cli, ok) = run_report(&opts, Some(&out)).unwrap();
    assert!(!ok);
    assert!(cli.contains("1 unclassified, 0 classified"), "{cli}");
    let html = std::fs::read_to_string(&out).unwrap();
    assert!(
        html.contains("1 unclassified</span>, 0 classified"),
        "{html}"
    );
    assert!(html.contains("data-case=\"lonely\""));
    assert!(html.contains("src=\"web/lonely.png\""));
    assert!(html.contains("no desktop screenshot"));
    std::fs::remove_dir_all(&root).unwrap();
}
