//! `cpp-tutor ui-diff`: compare the reference and desktop UI scenes of each case,
//! classify differences against the allowlist and report the rest.
use crate::uireport::{make_heat_maps, write_report_with, CaseReport, Summary};
use layout::scene::{Border, BorderStyle, Edge, Node, Scene};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

/// Geometry tolerance in points on x, y, w and h.
const GEOMETRY_TOL: f32 = 1.0;
/// Extra width tolerance for nodes that carry text (font metrics differ).
const TEXT_WIDTH_TOL: f32 = 2.0;
const OPACITY_TOL: f32 = 0.01;
/// An allowlist entry may match at most this many nodes in one case.
const MAX_ENTRY_NODES: usize = 20;
const EPS: f32 = 1e-4;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffKind {
    Missing,
    Extra,
    Geometry,
    Paint,
    Type,
    Text,
    Stacking,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diff {
    pub case: String,
    pub id: String,
    pub kind: DiffKind,
    pub web: String,
    pub desktop: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Allowed {
    pub case: String,
    /// Exact id, `prefix/**` for the prefix node and its whole subtree, or
    /// `name[*]` for every index of one family (see `id_matches`).
    pub id: String,
    pub kind: DiffKind,
    pub reason: String,
    pub test: String,
    /// R26: the exact number of diffs the entry classifies in its case,
    /// for a derived count pinned elsewhere (`vcr.mark[*]`: one mark per
    /// step up to 60). It replaces the 20-node cap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    /// For a `Text` entry: take a diff only when the two texts are equal
    /// once every run of digits is read as `#`, so the wording stays pinned
    /// while the numbers (step counts) may differ.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub digits: bool,
}

/// `s` with every run of ASCII digits replaced by one `#`.
fn mask_digits(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_run = false;
    for c in s.chars() {
        if c.is_ascii_digit() {
            if !in_run {
                out.push('#');
            }
            in_run = true;
        } else {
            out.push(c);
            in_run = false;
        }
    }
    out
}

/// Whether allowlist entry `a` takes diff `d`.
fn entry_takes(a: &Allowed, d: &Diff) -> bool {
    a.kind == d.kind
        && case_matches(&a.case, &d.case)
        && id_matches(&a.id, &d.id)
        && (!a.digits || mask_digits(&d.web) == mask_digits(&d.desktop))
}

#[derive(Debug, Default)]
pub struct Classified {
    pub unclassified: Vec<Diff>,
    /// Each classified diff with the index of the allowlist entry that took it.
    pub classified: Vec<(Diff, usize)>,
    pub stale: Vec<usize>,
    pub too_broad: Vec<usize>,
}

/// An alpha as 0..1 or a percentage, in a byte.
fn alpha_byte(p: &str) -> Option<u8> {
    let v = match p.strip_suffix('%') {
        Some(n) => n.parse::<f32>().ok()? / 100.0,
        None => p.parse::<f32>().ok()?,
    };
    Some((v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Parse `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` (comma
/// or space separated, alpha as 0..1 or a percentage) and `color(srgb r g b
/// [/ a])` (channels 0..1, as Chrome computes `color-mix`) into RGBA bytes.
pub fn normalize_color(css: &str) -> Option<[u8; 4]> {
    let s = css.trim().to_ascii_lowercase();
    if let Some(inner) = s
        .strip_prefix("color(srgb")
        .and_then(|r| r.strip_suffix(')'))
    {
        let (rgb, alpha) = match inner.split_once('/') {
            Some((rgb, a)) => (rgb, alpha_byte(a.trim())?),
            None => (inner, 255),
        };
        let parts: Vec<&str> = rgb.split_whitespace().collect();
        let [r, g, b] = parts[..] else {
            return None;
        };
        let chan = |p: &str| -> Option<u8> {
            Some((p.parse::<f32>().ok()?.clamp(0.0, 1.0) * 255.0).round() as u8)
        };
        return Some([chan(r)?, chan(g)?, chan(b)?, alpha]);
    }
    if let Some(hex) = s.strip_prefix('#') {
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let d = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).map(|v| v * 17).ok();
        let b = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        return match hex.len() {
            3 => Some([d(0)?, d(1)?, d(2)?, 255]),
            4 => Some([d(0)?, d(1)?, d(2)?, d(3)?]),
            6 => Some([b(0)?, b(2)?, b(4)?, 255]),
            8 => Some([b(0)?, b(2)?, b(4)?, b(6)?]),
            _ => None,
        };
    }
    let inner = s
        .strip_prefix("rgba(")
        .or_else(|| s.strip_prefix("rgb("))?
        .strip_suffix(')')?;
    let parts: Vec<&str> = inner
        .split(|c: char| c == ',' || c == '/' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() != 3 && parts.len() != 4 {
        return None;
    }
    let chan = |p: &str| -> Option<u8> {
        let v = match p.strip_suffix('%') {
            Some(n) => n.parse::<f32>().ok()? * 2.55,
            None => p.parse::<f32>().ok()?,
        };
        Some(v.round().clamp(0.0, 255.0) as u8)
    };
    let alpha = match parts.get(3) {
        None => 255,
        Some(p) => alpha_byte(p)?,
    };
    Some([chan(parts[0])?, chan(parts[1])?, chan(parts[2])?, alpha])
}

/// Colours are equal when they composite the same: compared premultiplied in
/// 8 bits, as egui stores them, so a translucent desktop colour read back
/// with its channels rounded still matches. A missing colour is fully
/// transparent and every fully transparent colour is the same colour.
fn colour_eq(a: Option<&str>, b: Option<&str>) -> bool {
    let norm = |c: Option<&str>| match c {
        None => Ok([0, 0, 0, 0]),
        Some(c) if c.trim().eq_ignore_ascii_case("transparent") => Ok([0, 0, 0, 0]),
        Some(c) => normalize_color(c).ok_or_else(|| c.to_string()),
    };
    let premultiplied = |[r, g, b, a]: [u8; 4]| {
        let m = |v: u8| (v as u32 * a as u32 + 127) / 255;
        [m(r), m(g), m(b), a as u32]
    };
    match (norm(a), norm(b)) {
        (Ok(x), Ok(y)) => premultiplied(x) == premultiplied(y),
        (Err(x), Err(y)) => x == y,
        _ => false,
    }
}

const SIDE_NAMES: [&str; 4] = ["top", "right", "bottom", "left"];

/// The four edges (top, right, bottom, left). A border without `sides` has the
/// same edge on all four.
fn edges(b: &Option<Border>) -> [Option<Edge>; 4] {
    let visible = |e: Edge| (e.style != BorderStyle::None && e.width > 0.0).then_some(e);
    match b {
        None => [None, None, None, None],
        Some(b) => match &b.sides {
            Some(s) => s.clone().map(visible),
            None => {
                let e = Edge {
                    style: b.style,
                    width: b.width,
                    color: b.color.clone(),
                };
                [0, 1, 2, 3].map(|_| visible(e.clone()))
            }
        },
    }
}

fn edge_eq(a: &Option<Edge>, b: &Option<Edge>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.style == b.style
                && (a.width - b.width).abs() <= OPACITY_TOL
                && colour_eq(Some(&a.color), Some(&b.color))
        }
        _ => false,
    }
}

fn edge_str(e: &Option<Edge>) -> String {
    match e {
        None => "none".into(),
        Some(e) => format!("{:?} {} {}", e.style, e.width, e.color).to_lowercase(),
    }
}

fn rect_str(r: [f32; 4]) -> String {
    format!("[{},{},{},{}]", r[0], r[1], r[2], r[3])
}

fn opt(s: &Option<String>) -> String {
    s.clone().unwrap_or_else(|| "none".into())
}

fn geometry_differs(w: &Node, d: &Node) -> bool {
    let has_text = w.text.is_some() || d.text.is_some();
    (0..4).any(|i| {
        let tol = if i == 2 && has_text {
            TEXT_WIDTH_TOL
        } else {
            GEOMETRY_TOL
        };
        (w.rect[i] - d.rect[i]).abs() > tol + EPS
    })
}

/// The differing parts of the paint of two nodes, as (web, desktop) strings;
/// `None` when they paint the same.
fn paint_diff(w: &Node, d: &Node) -> Option<(String, String)> {
    let (mut ws, mut ds) = (Vec::new(), Vec::new());
    let mut part = |name: &str, a: String, b: String| {
        ws.push(format!("{name} {a}"));
        ds.push(format!("{name} {b}"));
    };
    if !colour_eq(w.fill.as_deref(), d.fill.as_deref()) {
        part("fill", opt(&w.fill), opt(&d.fill));
    }
    let (we, de) = (edges(&w.border), edges(&d.border));
    for i in 0..4 {
        if !edge_eq(&we[i], &de[i]) {
            part(
                &format!("border {}", SIDE_NAMES[i]),
                edge_str(&we[i]),
                edge_str(&de[i]),
            );
        }
    }
    if !colour_eq(w.color.as_deref(), d.color.as_deref()) {
        part("color", opt(&w.color), opt(&d.color));
    }
    if (w.opacity - d.opacity).abs() > OPACITY_TOL + EPS {
        part("opacity", w.opacity.to_string(), d.opacity.to_string());
    }
    (!ws.is_empty()).then(|| (ws.join(", "), ds.join(", ")))
}

fn font_str(n: &Node) -> String {
    match n.font {
        Some(f) => format!("{}px/{}", f.size, f.weight),
        None => "none".into(),
    }
}

fn overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// Compare two scenes of one case. Output order: web node order for
/// missing/geometry/paint/type/text, then extras, then stacking.
pub fn diff_scenes(web: &Scene, desktop: &Scene) -> Vec<Diff> {
    let case = &web.case;
    let by_id: HashMap<&str, &Node> = desktop.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let web_ids: BTreeSet<&str> = web.nodes.iter().map(|n| n.id.as_str()).collect();
    let mut out = Vec::new();
    let mut push = |id: &str, kind, web: String, desktop: String| {
        out.push(Diff {
            case: case.clone(),
            id: id.to_string(),
            kind,
            web,
            desktop,
        })
    };
    let mut pairs: Vec<(&Node, &Node)> = Vec::new();
    for w in &web.nodes {
        let Some(&d) = by_id.get(w.id.as_str()) else {
            push(&w.id, DiffKind::Missing, rect_str(w.rect), "absent".into());
            continue;
        };
        pairs.push((w, d));
        if geometry_differs(w, d) {
            push(
                &w.id,
                DiffKind::Geometry,
                rect_str(w.rect),
                rect_str(d.rect),
            );
        }
        if let Some((ws, ds)) = paint_diff(w, d) {
            push(&w.id, DiffKind::Paint, ws, ds);
        }
        let font_differs = match (w.font, d.font) {
            (None, None) => false,
            (Some(a), Some(b)) => (a.size - b.size).abs() > OPACITY_TOL || a.weight != b.weight,
            _ => true,
        };
        if font_differs {
            push(&w.id, DiffKind::Type, font_str(w), font_str(d));
        }
        if w.text != d.text {
            push(&w.id, DiffKind::Text, opt(&w.text), opt(&d.text));
        }
    }
    for d in &desktop.nodes {
        if !web_ids.contains(d.id.as_str()) {
            push(&d.id, DiffKind::Extra, "absent".into(), rect_str(d.rect));
        }
    }
    // One Stacking diff per node, listing every partner whose order flipped.
    let rel = |a: i32, b: i32| match a.cmp(&b) {
        std::cmp::Ordering::Less => "below",
        std::cmp::Ordering::Equal => "level with",
        std::cmp::Ordering::Greater => "above",
    };
    let mut flips: Vec<(Vec<String>, Vec<String>)> = vec![(Vec::new(), Vec::new()); pairs.len()];
    for (i, (wa, da)) in pairs.iter().enumerate() {
        for (j, (wb, db)) in pairs.iter().enumerate().skip(i + 1) {
            if !overlaps(wa.rect, wb.rect) || !overlaps(da.rect, db.rect) {
                continue;
            }
            if wa.z.cmp(&wb.z) != da.z.cmp(&db.z) {
                flips[i]
                    .0
                    .push(format!("{} {} {}", wa.id, rel(wa.z, wb.z), wb.id));
                flips[i]
                    .1
                    .push(format!("{} {} {}", da.id, rel(da.z, db.z), db.id));
                flips[j]
                    .0
                    .push(format!("{} {} {}", wb.id, rel(wb.z, wa.z), wa.id));
                flips[j]
                    .1
                    .push(format!("{} {} {}", db.id, rel(db.z, da.z), da.id));
            }
        }
    }
    for ((w, _), (ws, ds)) in pairs.iter().zip(flips) {
        if !ws.is_empty() {
            push(&w.id, DiffKind::Stacking, ws.join("; "), ds.join("; "));
        }
    }
    out
}

/// An allowlist id pattern: an exact id; `prefix/**` for the prefix node
/// and its whole subtree; or `name[*]suffix` for one indexed family (any
/// decimal index, the rest exact), such as `vcr.mark[*]`.
fn id_matches(pattern: &str, id: &str) -> bool {
    if let Some(prefix) = pattern.strip_suffix("/**") {
        return id == prefix || id.strip_prefix(prefix).is_some_and(|r| r.starts_with('/'));
    }
    if let Some((head, tail)) = pattern.split_once("[*]") {
        return id
            .strip_prefix(head)
            .and_then(|r| r.strip_prefix('['))
            .and_then(|r| r.strip_suffix(tail))
            .and_then(|r| r.strip_suffix(']'))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    }
    pattern == id
}

fn case_matches(entry: &str, case: &str) -> bool {
    entry == "*" || entry == case
}

/// Assign each diff to the first allowlist entry that covers it, and flag
/// entries that took nothing (stale) or cover too many nodes in one case.
pub fn classify(diffs: Vec<Diff>, allowed: &[Allowed], scenes: &[Scene]) -> Classified {
    let mut r = Classified::default();
    let mut used = vec![false; allowed.len()];
    for d in diffs {
        let hit = allowed.iter().position(|a| entry_takes(a, &d));
        match hit {
            Some(i) => {
                used[i] = true;
                r.classified.push((d, i));
            }
            None => r.unclassified.push(d),
        }
    }
    r.stale = (0..allowed.len()).filter(|&i| !used[i]).collect();
    // A counted entry names one case (`check_allowed`), so its count is the
    // number of diffs it took there.
    let mut took = vec![0usize; allowed.len()];
    for (_, i) in &r.classified {
        took[*i] += 1;
    }
    let mut ids: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for s in scenes {
        ids.entry(&s.case)
            .or_default()
            .extend(s.nodes.iter().map(|n| n.id.as_str()));
    }
    r.too_broad = (0..allowed.len())
        .filter(|&i| {
            if let Some(want) = allowed[i].count {
                return took[i] != want;
            }
            ids.iter().any(|(case, set)| {
                let n = set
                    .iter()
                    .filter(|id| id_matches(&allowed[i].id, id))
                    .count();
                case_matches(&allowed[i].case, case) && n > MAX_ENTRY_NODES
            })
        })
        .collect();
    r
}

/// Rejects a `count` entry unless it names one case and a `name[*]` family
/// (an exact count is only meaningful per case, over a numbered family), and
/// a `digits` entry whose kind is not `Text`.
pub fn check_allowed(allowed: &[Allowed]) -> Result<(), String> {
    for (i, a) in allowed.iter().enumerate() {
        if a.digits && a.kind != DiffKind::Text {
            return Err(format!(
                "allowlist entry {i} ({} {}): digits is only for Text entries",
                a.case, a.id
            ));
        }
        if a.count.is_some() && (a.case == "*" || !a.id.contains("[*]")) {
            return Err(format!(
                "allowlist entry {i} ({} {}): count needs a single case and a name[*] id",
                a.case, a.id
            ));
        }
    }
    Ok(())
}

/// Whether an allowlist id pattern could match a node under one of the `--only`
/// prefixes: its literal prefix and an `--only` prefix start with one another.
fn pattern_in_scope(pattern: &str, only: &[String]) -> bool {
    let lit = pattern.strip_suffix("/**").unwrap_or(pattern);
    let lit = lit.split_once("[*]").map_or(lit, |(head, _)| head);
    only.iter()
        .any(|p| lit.starts_with(p.as_str()) || p.starts_with(lit))
}

/// Keep only nodes whose id starts with one of the prefixes.
pub fn filter_only(scene: &mut Scene, prefixes: &[String]) {
    if !prefixes.is_empty() {
        scene
            .nodes
            .retain(|n| prefixes.iter().any(|p| n.id.starts_with(p.as_str())));
    }
}

/// A scene must not name two nodes with one id: the diff pairs nodes by id,
/// so a duplicate would hide one of them.
pub fn check_unique_ids(scene: &Scene) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for n in &scene.nodes {
        if !seen.insert(n.id.as_str()) {
            return Err(format!("case {}: duplicate node id {}", scene.case, n.id));
        }
    }
    Ok(())
}

fn load_dir(dir: &Path) -> Result<BTreeMap<String, Scene>, String> {
    let mut out = BTreeMap::new();
    let rd = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in rd {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let case = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let scene: Scene =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        check_unique_ids(&scene).map_err(|e| format!("{}: {e}", path.display()))?;
        out.insert(case, scene);
    }
    Ok(out)
}

/// The diff standing for a case that exists on one side only.
fn whole_case(case: &str, on_web: bool) -> Diff {
    Diff {
        case: case.into(),
        id: "(whole case)".into(),
        kind: if on_web {
            DiffKind::Missing
        } else {
            DiffKind::Extra
        },
        web: if on_web { "present" } else { "absent" }.into(),
        desktop: if on_web { "absent" } else { "present" }.into(),
    }
}

/// Options for [`run`].
pub struct Options<'a> {
    pub web_dir: &'a Path,
    pub desktop_dir: &'a Path,
    /// `None` means an empty allowlist.
    pub allowed: Option<&'a Path>,
    pub only: Vec<String>,
}

/// Compare every case present in either directory. Returns the report and
/// whether everything is classified (no unclassified, stale or too-broad item).
pub fn run(opts: &Options) -> Result<(String, bool), String> {
    run_report(opts, None)
}

/// [`run`], and when `report` is given also write the review page there with
/// pixel heat maps beside it (`<dir of report>/heat/<case>.png`). The page is
/// written whether or not there are diffs and never changes the result.
pub fn run_report(opts: &Options, report: Option<&Path>) -> Result<(String, bool), String> {
    let allowed: Vec<Allowed> = match opts.allowed {
        Some(p) => {
            let t = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
            serde_json::from_str(&t).map_err(|e| format!("{}: {e}", p.display()))?
        }
        None => Vec::new(),
    };
    check_allowed(&allowed)?;
    let (web, desktop) = (load_dir(opts.web_dir)?, load_dir(opts.desktop_dir)?);
    let cases: BTreeSet<&String> = web.keys().chain(desktop.keys()).collect();
    let (mut diffs, mut scenes, mut lines) = (Vec::new(), Vec::new(), Vec::new());
    let mut one_sided = 0;
    let mut one_sided_notes = Vec::new();
    let mut case_nodes: Vec<(String, f32, Vec<Node>, Vec<Node>)> = Vec::new();
    let mut one_sided_diffs: Vec<(String, Diff, f32, Vec<Node>, bool)> = Vec::new();
    for case in cases {
        match (web.get(case), desktop.get(case)) {
            (Some(w), Some(d)) => {
                let (mut w, mut d) = (w.clone(), d.clone());
                filter_only(&mut w, &opts.only);
                filter_only(&mut d, &opts.only);
                diffs.extend(diff_scenes(&w, &d));
                case_nodes.push((case.clone(), d.scale, w.nodes.clone(), d.nodes.clone()));
                scenes.push(w);
                scenes.push(d);
            }
            (Some(w), None) => {
                one_sided += 1;
                one_sided_diffs.push((
                    case.clone(),
                    whole_case(case, true),
                    w.scale,
                    w.nodes.clone(),
                    true,
                ));
                one_sided_notes.push(format!("{case}: only in the reference"));
                lines.push(format!(
                    "unclassified {case}: case present only in the reference"
                ));
            }
            (None, d) => {
                let d = d.expect("case came from one of the two maps");
                one_sided += 1;
                one_sided_diffs.push((
                    case.clone(),
                    whole_case(case, false),
                    d.scale,
                    d.nodes.clone(),
                    false,
                ));
                one_sided_notes.push(format!("{case}: only on the desktop side"));
                lines.push(format!(
                    "unclassified {case}: case present only on the desktop side"
                ));
            }
        }
    }
    let mut r = classify(diffs, &allowed, &scenes);
    // `--only` drops the nodes outside its prefixes, so an entry outside
    // them can be neither used nor counted.
    if !opts.only.is_empty() {
        r.stale
            .retain(|&i| pattern_in_scope(&allowed[i].id, &opts.only));
        r.too_broad
            .retain(|&i| pattern_in_scope(&allowed[i].id, &opts.only));
    }
    for d in &r.unclassified {
        lines.push(format!(
            "unclassified {} {} {:?}: reference {} desktop {}",
            d.case, d.id, d.kind, d.web, d.desktop
        ));
    }
    let entry = |i: usize| {
        let a = &allowed[i];
        format!("{} {} {:?}", a.case, a.id, a.kind)
    };
    for &i in &r.stale {
        lines.push(format!("stale allowlist entry {i}: {}", entry(i)));
    }
    for &i in &r.too_broad {
        lines.push(match allowed[i].count {
            Some(n) => format!(
                "allowlist entry {i} does not classify exactly {n} diffs in its case: {}",
                entry(i)
            ),
            None => format!(
                "allowlist entry {i} matches more than {MAX_ENTRY_NODES} nodes in one case: {}",
                entry(i)
            ),
        });
    }
    if let Some(out) = report {
        let mut case_scales: BTreeMap<String, f32> = BTreeMap::new();
        for (case, _, scale, _, _) in &one_sided_diffs {
            case_scales.insert(case.clone(), *scale);
        }
        let summary = Summary {
            stale: r.stale.iter().map(|&i| entry(i)).collect(),
            too_broad: r.too_broad.iter().map(|&i| entry(i)).collect(),
            one_sided: one_sided_notes,
            scales: case_nodes
                .iter()
                .map(|c| (c.0.clone(), c.1))
                .chain(case_scales)
                .collect(),
        };
        let mut reports: Vec<CaseReport> = case_nodes
            .into_iter()
            .map(|(case, _, nodes_web, nodes_desktop)| {
                let mine = |d: &&Diff| d.case == case;
                let diffs = r
                    .unclassified
                    .iter()
                    .filter(mine)
                    .map(|d| (d.clone(), None))
                    .chain(
                        r.classified
                            .iter()
                            .filter(|(d, _)| d.case == case)
                            .map(|(d, i)| (d.clone(), Some(allowed[*i].reason.clone()))),
                    )
                    .collect();
                CaseReport {
                    web_png: opts.web_dir.join(format!("{case}.png")),
                    desktop_png: opts.desktop_dir.join(format!("{case}.png")),
                    heat_png: out
                        .parent()
                        .unwrap_or(Path::new(""))
                        .join("heat")
                        .join(format!("{case}.png")),
                    case,
                    diffs,
                    nodes_web,
                    nodes_desktop,
                }
            })
            .collect();
        for (case, diff, _, nodes, on_web) in one_sided_diffs {
            reports.push(CaseReport {
                web_png: opts.web_dir.join(format!("{case}.png")),
                desktop_png: opts.desktop_dir.join(format!("{case}.png")),
                heat_png: out
                    .parent()
                    .unwrap_or(Path::new(""))
                    .join("heat")
                    .join(format!("{case}.png")),
                case,
                diffs: vec![(diff, None)],
                nodes_web: if on_web { nodes.clone() } else { Vec::new() },
                nodes_desktop: if on_web { Vec::new() } else { nodes },
            });
        }
        reports.sort_by(|a, b| a.case.cmp(&b.case));
        make_heat_maps(&reports);
        write_report_with(out, &reports, &summary)
            .map_err(|e| format!("{}: {e}", out.display()))?;
    }
    let failures = r.unclassified.len() + one_sided + r.stale.len() + r.too_broad.len();
    lines.push(format!(
        "{} unclassified, {} classified, {} stale, {} too broad",
        r.unclassified.len() + one_sided,
        r.classified.len(),
        r.stale.len(),
        r.too_broad.len()
    ));
    Ok((lines.join("\n") + "\n", failures == 0))
}
