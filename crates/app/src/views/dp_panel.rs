//! The site's `DpTablePanel`, drawn in place of a promoted table's cell in
//! the memory view, plus the per-program store of each table's dp/raw chip.
use super::node_detail::close_button;
use crate::{
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    settings::Settings,
    theme::{css_text, dotted, Theme as T},
};
use eframe::egui::{
    self, epaint::QuadraticBezierShape, pos2, vec2, Color32, CursorIcon, Id, Painter,
    Rect as ERect, Sense, Stroke,
};
use engine::{analysis::dp::*, Session};
use layout::{
    dp::{arrow_path, DIGIT_MIN},
    panels::step_number,
    DpLayout, DpSpec,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs, io,
    path::Path,
};

#[derive(Debug, Copy, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum Chip {
    Promoted,
    Demoted,
}
#[derive(Default, Serialize, Deserialize)]
pub struct ChipStore(BTreeMap<String, Chip>);

fn key(source: &str, id: &str) -> String {
    // FNV-1a gives the same key across processes. A stack frame's address can
    // move between recordings, but the invocation suffix is significant.
    let hash = source.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    });
    if id.starts_with("stack-") {
        if let Some((name, tail)) = id.split_once("_0x") {
            let suffix = tail.trim_start_matches(|c: char| c.is_ascii_hexdigit());
            if suffix.starts_with('_') {
                return format!("{hash:x}/{name}{suffix}");
            }
        }
    }
    format!("{hash:x}/{id}")
}
impl ChipStore {
    pub fn get(&self, src: &str, id: &str) -> Option<Chip> {
        self.0.get(&key(src, id)).copied()
    }
    pub fn set(&mut self, src: &str, id: &str, c: Chip) {
        self.0.insert(key(src, id), c);
    }
    pub fn load(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, serde_json::to_vec(self)?)?;
        fs::rename(tmp, path)
    }
    pub fn open(automated: bool) -> Self {
        Settings::path()
            .filter(|_| !automated)
            .map(|p| Self::load(&p.with_file_name("dp-chips.json")))
            .unwrap_or_default()
    }
    pub fn label(&self, s: &Session, id: &str) -> Option<&'static str> {
        if !s.dp().tables.contains_key(id) {
            return None;
        }
        let enabled = match self.get(s.source(), id) {
            Some(c) => c == Chip::Promoted,
            None if !s.dp().drawn.contains(id) => return None,
            None => s.dp().candidates.iter().any(|c| c.cell_id == id),
        };
        Some(if enabled { "raw" } else { "dp" })
    }
    /// The tables this program's user demoted with `raw` (the site's
    /// `disabledDp`), by name, for the "DP view off — restore" row.
    pub fn demoted(&self, s: &Session) -> Vec<(String, String)> {
        let mut v: Vec<_> = s
            .dp()
            .tables
            .iter()
            .filter(|(id, _)| self.get(s.source(), id) == Some(Chip::Demoted))
            .map(|(id, t)| (id.clone(), t.name.clone()))
            .collect();
        v.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        v
    }
    /// "restore": every demoted table shows as a DP table again.
    pub fn restore(&mut self, s: &Session, automated: bool) -> io::Result<()> {
        for (id, _) in self.demoted(s) {
            self.set(s.source(), &id, Chip::Promoted);
        }
        if let Some(path) = Settings::path().filter(|_| !automated) {
            self.save(&path.with_file_name("dp-chips.json"))?;
        }
        Ok(())
    }
    pub fn toggle(&mut self, s: &Session, id: &str, automated: bool) -> io::Result<bool> {
        let enable = self.label(s, id) == Some("dp");
        self.set(
            s.source(),
            id,
            if enable {
                Chip::Promoted
            } else {
                Chip::Demoted
            },
        );
        if let Some(path) = Settings::path().filter(|_| !automated) {
            self.save(&path.with_file_name("dp-chips.json"))?;
        }
        Ok(enable)
    }
}

/// What the memory view remembers of each promoted table (by cell id):
/// its heat and show chips and the open detail.
#[derive(Clone, Default, PartialEq)]
pub struct DpUi {
    pub reads: HashSet<String>,
    pub order: HashSet<String>,
    pub detail: HashMap<String, Coord>,
}

/// One grid cell as `DpTablePanel` styles it.
#[derive(Clone, Debug, PartialEq)]
pub struct CellPaint {
    /// `[i]` or `[r][c]`.
    pub suffix: String,
    pub coord: Coord,
    pub text: String,
    pub fill: Color32,
    /// `.dp-ghost`.
    pub opacity: f32,
    /// `.dp-write`.
    pub bold: bool,
    /// `.dp-read` / `.dp-cone-*`: an inset 2px ring.
    pub inset: Option<Color32>,
    /// `.dp-write` (solid yellow) or `.dp-read-miss` (dashed red).
    pub outline: Option<(Color32, bool)>,
    /// `.cell-changed`: the value changed on this step. Replaces the heat
    /// fill and any inset ring with the tint and its left bar.
    pub changed: bool,
}
/// Everything a promoted table paints beyond its layout.
#[derive(Clone, Debug, PartialEq)]
pub struct DpPaint {
    pub cell: u32,
    /// The table's cell id.
    pub id: String,
    pub cells: Vec<CellPaint>,
    pub arrows: Vec<(Coord, Coord)>,
    /// `.dp-head-active`: the row and column being written.
    pub active: (Option<usize>, Option<usize>),
    pub indices: Vec<String>,
    pub keyed: bool,
    pub dense: bool,
    /// The variables that point at rows and at columns.
    pub marks: [Vec<(String, usize)>; 2],
}

fn rc(c: &[i64]) -> (usize, usize) {
    match c {
        [r, c] => (*r as usize, *c as usize),
        [c] => (0, *c as usize),
        _ => (0, 0),
    }
}
fn coord_key(c: &[i64]) -> String {
    c.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}
/// `color-mix(in srgb, var(--yellow) p, var(--panel))`.
pub fn heat_fill(heat: f32) -> Color32 {
    let t = (heat * 0.55).clamp(0., 1.);
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    Color32::from_rgb(
        mix(T::PANEL.r(), T::YELLOW.r()),
        mix(T::PANEL.g(), T::YELLOW.g()),
        mix(T::PANEL.b(), T::YELLOW.b()),
    )
}
fn values_line(p: &DpProvenance) -> Option<String> {
    if p.operands.iter().all(|o| o.value.is_none()) {
        return None;
    }
    let val = |o: &DpOperand| o.value.map_or("?".to_owned(), |v| v.to_string());
    let vals: Vec<String> = p.operands.iter().map(val).collect();
    let arrow = p
        .winner
        .map(|w| format!(" → {}", val(&p.operands[w])))
        .unwrap_or_default();
    Some(match p.op.as_deref() {
        Some(op @ ("max" | "min")) => format!("{op}({}){arrow}", vals.join(", ")),
        Some("ternary") => format!(
            "? {} : {}{arrow}",
            vals.first().cloned().unwrap_or_default(),
            vals.get(1).cloned().unwrap_or_default()
        ),
        _ => format!("= {}", vals.first().cloned().unwrap_or_default()),
    })
}

/// The panel's spec and paint for table `id` (arena index `cell`) at `step`.
pub fn prepare(
    s: &Session,
    c: &DpCandidate,
    cell: u32,
    step: usize,
    ui: &DpUi,
    changed: &dyn Fn(&str) -> bool,
) -> (DpSpec, DpPaint) {
    let a = s.dp();
    let view = a.dp_view(s, c, step);
    let (rows, cols) = match c.dims.as_slice() {
        [r, c] => (*r, *c),
        [n] => (1, *n),
        _ => (0, 0),
    };
    let reads_mode = ui.reads.contains(&c.cell_id);
    let order = ui
        .order
        .contains(&c.cell_id)
        .then(|| fill_order(&view.cells));
    let read_steps = a.read_steps(s, c);
    let counts = reads_mode.then(|| read_counts(&read_steps, step));
    let max_count = counts
        .as_ref()
        .and_then(|c| c.values().max().copied())
        .unwrap_or(0);
    let detail = ui.detail.get(&c.cell_id);
    let cone = detail.map(|_| a.cone(s, c));
    let edges = detail.and_then(|d| cone.as_ref()?.get(&coord_key(d)).cloned());
    let hits: HashSet<String> = view
        .reads
        .iter()
        .filter(|r| r.hit)
        .map(|r| coord_key(&r.coord))
        .collect();
    let misses: HashSet<String> = view
        .reads
        .iter()
        .filter(|r| !r.hit)
        .map(|r| coord_key(&r.coord))
        .collect();
    let write = view.current_write.as_ref().map(|w| coord_key(w));
    let pitch = layout::dp::grid_pitch(cols, rows, f32::INFINITY);
    let dense = pitch < DIGIT_MIN;
    let two_d = c.dims.len() == 2;
    let cells = view
        .cells
        .iter()
        .map(|v| {
            let k = coord_key(&v.coord);
            let count = counts
                .as_ref()
                .map_or(0, |c| c.get(&k).copied().unwrap_or(0));
            let ghost = if reads_mode {
                count == 0
            } else {
                v.write_step.is_none()
            };
            let shade = if reads_mode {
                if max_count == 0 {
                    0.
                } else {
                    count as f32 / max_count as f32
                }
            } else {
                match v.write_step {
                    Some(w) if view.max_write_step > 0 => {
                        (w as f32 / view.max_write_step as f32).max(0.25)
                    }
                    _ => 0.,
                }
            };
            let mut inset = hits.contains(&k).then_some(T::BLUE);
            if edges
                .as_ref()
                .is_some_and(|e| e.operands.contains(&v.coord))
            {
                inset = Some(T::BLUE);
            }
            if edges
                .as_ref()
                .is_some_and(|e| e.dependents.contains(&v.coord))
            {
                inset = Some(T::BLUE_PALE);
            }
            let is_write = write.as_deref() == Some(k.as_str());
            let outline = if misses.contains(&k) {
                Some((T::RED, true))
            } else if is_write {
                Some((T::YELLOW, false))
            } else {
                None
            };
            let changed = changed(&v.id);
            CellPaint {
                suffix: v.coord.iter().map(|n| format!("[{n}]")).collect(),
                coord: v.coord.clone(),
                text: if dense {
                    String::new()
                } else if let Some(o) = &order {
                    o.get(&k).map(usize::to_string).unwrap_or_default()
                } else if matches!(v.value.as_str(), "<UNINITIALIZED>" | "<UNALLOCATED>") {
                    // As wide as four cells. The detail has it in full.
                    "?".into()
                } else {
                    v.value.clone()
                },
                fill: if changed {
                    T::CHANGED
                } else {
                    heat_fill(if ghost { 0. } else { shade })
                },
                opacity: if ghost { 0.3 } else { 1. },
                bold: is_write,
                inset: if changed { None } else { inset },
                outline,
                changed,
            }
        })
        .collect();
    let arrows = match &view.current_write {
        Some(w) => view
            .reads
            .iter()
            .filter(|r| r.hit)
            .map(|r| (r.coord.clone(), w.clone()))
            .collect(),
        None => Vec::new(),
    };
    let active = match view.current_write.as_deref() {
        Some([r, c]) => (Some(*r as usize), Some(*c as usize)),
        Some([c]) => (Some(0), Some(*c as usize)),
        _ => (None, None),
    };
    let indices: Vec<String> = if two_d {
        Vec::new()
    } else if view.keyed {
        view.cells
            .iter()
            .map(|v| v.label.clone().unwrap_or_default())
            .collect()
    } else {
        view.cells.iter().map(|v| v.coord[0].to_string()).collect()
    };
    let detail_spans = detail.and_then(|d| {
        let v = view.cells.iter().find(|v| &v.coord == d)?;
        let label = match (&v.label, view.keyed) {
            (Some(l), true) => l.clone(),
            _ => v
                .coord
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join("]["),
        };
        let mut spans = vec![
            (format!("{}[{label}] = {}", c.name, v.value), false),
            (
                v.write_step.map_or("not yet written".to_owned(), |w| {
                    format!("written at step {}", step_number(w))
                }),
                false,
            ),
        ];
        if let Some(p) = v.write_step.and_then(|w| explain_write(s, c, d, w)) {
            let base = if p.base_case { " base case" } else { "" };
            spans.push((format!("{} {} {}{base}", p.lhs, p.assign, p.rhs), true));
            if let Some(line) = values_line(&p) {
                spans.push((line, false));
            }
            if let Some(w) = p.winner {
                spans.push((format!("won: {}", p.operands[w].text), false));
            }
        }
        if let Some(steps) = read_steps.get(&coord_key(d)).filter(|s| !s.is_empty()) {
            let shown: Vec<String> = steps
                .iter()
                .take(8)
                .map(|&i| step_number(i).to_string())
                .collect();
            let more = if steps.len() > 8 { ", …" } else { "" };
            spans.push((format!("read at steps {}{more}", shown.join(", ")), false));
        }
        Some(spans)
    });
    let spec = DpSpec {
        name: c.name.clone(),
        mode: match c.mode {
            DpMode::TopDown => "top-down",
            DpMode::BottomUp => "bottom-up",
        }
        .to_owned(),
        heat: format!("heat: {}", if reads_mode { "reads" } else { "writes" }),
        show: format!("show: {}", if order.is_some() { "order" } else { "value" }),
        rows,
        cols,
        headers: two_d && !view.keyed,
        indices: indices.clone(),
        detail: detail_spans,
    };
    let paint = DpPaint {
        cell,
        id: c.cell_id.clone(),
        cells,
        arrows,
        active,
        indices,
        keyed: view.keyed,
        dense,
        marks: Default::default(),
    };
    (spec, paint)
}

/// What a click in a DP panel asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum DpAction {
    Heat(String),
    Show(String),
    Raw(String),
    Select(String, Coord),
    Close(String),
}

#[allow(clippy::too_many_arguments)]
pub fn paint(
    ui: &mut egui::Ui,
    painter: &Painter,
    at: &dyn Fn(layout::Rect) -> ERect,
    l: &DpLayout,
    d: &DpPaint,
    spec_name: &str,
    path: &str,
    rec: &mut SceneRecorder,
) -> Option<DpAction> {
    let mut action = None;
    let r = at(l.rect);
    painter.rect_filled(r, 0., T::PANEL);
    dotted(painter, r);
    rec.node(
        || path.to_owned(),
        r,
        NodeStyle::new().fill(T::PANEL).border(Line::dotted(T::INK)),
    );
    let font = FontSpec::mono(12.);
    let bold = FontSpec::new(12., 700);
    let text = |rec: &mut SceneRecorder,
                id: &str,
                rr: ERect,
                lines: &[String],
                f: FontSpec,
                color: Color32,
                lh: f32| {
        for (k, line) in lines.iter().enumerate() {
            css_text(
                painter,
                rr.min + vec2(0., lh * k as f32),
                line,
                f,
                0.,
                lh,
                color,
                None,
            );
        }
        rec.node(
            || format!("{path}/{id}"),
            rr,
            NodeStyle::new().text(&joined(lines), f, color),
        );
    };
    text(
        rec,
        "label",
        at(l.name),
        &[spec_name.to_owned()],
        bold,
        T::INK,
        18.,
    );
    text(
        rec,
        "mode",
        at(l.mode),
        &l.mode_lines,
        font,
        T::INK_SOFT,
        18.,
    );
    let chip_font = FontSpec::mono(11.);
    let chip = |rec: &mut SceneRecorder, id: &str, rr: ERect, lines: &[String], on: bool| {
        let hit = ui
            .interact(rr, Id::new(("dp-chip", &d.id, id)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let color = if on {
            T::BLUE
        } else if hit.hovered() {
            T::INK
        } else {
            T::INK_SOFT
        };
        painter.rect_filled(rr, 0., T::PANEL);
        if on {
            crate::theme::dotted_in(painter, rr, T::BLUE);
        } else {
            dotted(painter, rr);
        }
        for (k, line) in lines.iter().enumerate() {
            css_text(
                painter,
                rr.min + vec2(7., 1. + 15.39 * k as f32),
                line,
                chip_font,
                0.,
                15.39,
                color,
                None,
            );
        }
        rec.node(
            || format!("{path}/{id}"),
            rr,
            NodeStyle::new()
                .fill(T::PANEL)
                .border(Line::dotted(if on { T::BLUE } else { T::INK }))
                .text(&joined(lines), chip_font, color),
        );
        hit.clicked()
    };
    let heat_on = l.heat_lines.join(" ").ends_with("reads");
    let show_on = l.show_lines.join(" ").ends_with("order");
    if chip(rec, "chip.heat", at(l.heat), &l.heat_lines, heat_on) {
        action = Some(DpAction::Heat(d.id.clone()));
    }
    if chip(rec, "chip.show", at(l.show), &l.show_lines, show_on) {
        action = Some(DpAction::Show(d.id.clone()));
    }
    if chip(rec, "chip.raw", at(l.raw), &["raw".to_owned()], false) {
        action = Some(DpAction::Raw(d.id.clone()));
    }
    // A 2-D table scrolls inside `.dp-headed` with sticky headers; a 1-D
    // one overflows the panel, as on the site.
    let (offset, view) = match l.headed {
        Some((v, content)) => {
            let v = at(v);
            let o = super::panels::scroll_offset(
                ui,
                v,
                vec2(content.0, content.1),
                ("dp-headed", &d.id),
            );
            (o, Some(v))
        }
        None => (vec2(0., 0.), None),
    };
    let clip = view.map_or(painter.clip_rect(), |v| v.intersect(painter.clip_rect()));
    let grid = painter.with_clip_rect(clip);
    let origin = at(layout::Rect {
        left: l.grid.x,
        top: l.grid.y,
        right: l.grid.x,
        bottom: l.grid.y,
    })
    .min - offset;
    let pitch = l.pitch;
    let mut ghost = grid.clone();
    ghost.multiply_opacity(0.3);
    // Only the cells in view are painted, recorded or hit-tested.
    for c in &d.cells {
        let (row, col) = rc(&c.coord);
        let cr = ERect::from_min_size(
            origin + vec2(col as f32 * pitch, row as f32 * pitch),
            vec2(pitch, pitch),
        );
        if !cr.intersects(clip) {
            continue;
        }
        let p = if c.opacity < 1. { &ghost } else { &grid };
        p.rect_filled(cr, 0., c.fill);
        let bar = ERect::from_min_size(cr.min, vec2(2., cr.height()));
        if c.changed {
            p.rect_filled(bar, 0., T::YELLOW);
        }
        let border = if d.dense {
            Line::NONE
        } else {
            dotted(p, cr);
            Line::dotted(T::INK)
        };
        let f = if c.bold { bold } else { font };
        if !c.text.is_empty() {
            let w = layout::advance(&c.text) * 12.;
            css_text(
                p,
                pos2(cr.center().x - w / 2., cr.center().y - 9.),
                &c.text,
                f,
                0.,
                18.,
                T::INK,
                None,
            );
        }
        let id = || format!("{path}/{}", c.suffix);
        let mut style = NodeStyle::new()
            .fill(c.fill)
            .border(border)
            .opacity(c.opacity);
        if !c.text.is_empty() {
            style = style.text(&c.text, f, T::INK);
        }
        rec.node(id, cr, style);
        if c.changed {
            rec.node(
                || format!("{}.inset", id()),
                bar,
                NodeStyle::new().fill(T::YELLOW).opacity(c.opacity),
            );
        }
        if let Some((color, dashed)) = c.outline {
            if dashed {
                let q = cr.shrink(1.);
                p.extend(egui::Shape::dashed_line(
                    &[
                        q.left_top(),
                        q.right_top(),
                        q.right_bottom(),
                        q.left_bottom(),
                        q.left_top(),
                    ],
                    Stroke::new(2., color),
                    6.,
                    2.,
                ));
            } else {
                p.rect_stroke(cr, 0., Stroke::new(2., color), egui::StrokeKind::Inside);
            }
            rec.node(
                || format!("{}.outline", id()),
                cr,
                NodeStyle::new()
                    .border(if dashed {
                        Line::dashed(2., color)
                    } else {
                        Line::solid(2., color)
                    })
                    .opacity(c.opacity),
            );
        }
        if let Some(color) = c.inset {
            p.rect_stroke(cr, 0., Stroke::new(2., color), egui::StrokeKind::Inside);
            rec.node(
                || format!("{}.inset", id()),
                cr,
                NodeStyle::new()
                    .border(Line::solid(2., color))
                    .opacity(c.opacity),
            );
        }
        let hit = ui
            .interact(
                cr.intersect(clip),
                Id::new(("dp-cell", &d.id, &c.suffix)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if hit.clicked() {
            action = Some(DpAction::Select(d.id.clone(), c.coord.clone()));
        }
    }
    for (k, (from, to)) in d.arrows.iter().enumerate() {
        let pts = arrow_path(rc(from), rc(to), pitch).map(|(x, y)| origin + vec2(x, y));
        let b = ERect::from_points(&pts);
        if !b.intersects(clip) {
            continue;
        }
        grid.add(QuadraticBezierShape::from_points_stroke(
            pts,
            false,
            Color32::TRANSPARENT,
            Stroke::new(1.5, T::BLUE),
        ));
        rec.node(
            || format!("{path}/arrow[{k}]"),
            b,
            NodeStyle::new().border(Line::solid(1.5, T::BLUE)),
        );
    }
    // `position: sticky; background: var(--panel)`: the column heads keep
    // to the box's top, the row heads to its left, over the cells.
    let heads = painter.with_clip_rect(clip);
    // `i` at the head of the row it points at.
    let point = |rec: &mut SceneRecorder, r: ERect, k: usize, side: usize| {
        let names: Vec<&str> = d.marks[side]
            .iter()
            .filter(|m| m.1 == k)
            .map(|m| m.0.as_str())
            .collect();
        if names.is_empty() {
            return;
        }
        let text = names.join(" ");
        let font = FontSpec::new(layout::MARK_PX, 700);
        let w = layout::advance(&text) * layout::MARK_PX;
        let at = ERect::from_min_size(pos2(r.left() + 1., r.top()), vec2(w, 13.));
        heads.rect_filled(at, 0., T::PANEL);
        css_text(&heads, at.min, &text, font, 0., 13., T::BLUE, None);
        let id = format!("{path}/mark[{side}][{k}]");
        rec.node(|| id, at, NodeStyle::new().text(&text, font, T::BLUE));
    };
    for (k, h) in l.col_heads.iter().enumerate() {
        let r = at(*h).translate(vec2(-offset.x, 0.));
        if r.intersects(clip) {
            heads.rect_filled(r, 0., T::PANEL);
            let active = d.active.1 == Some(k);
            head(
                &heads,
                rec,
                r,
                &k.to_string(),
                active,
                &format!("{path}/col[{k}]"),
            );
            point(rec, r, k, 1);
        }
    }
    for (k, h) in l.row_heads.iter().enumerate() {
        let r = at(*h).translate(vec2(0., -offset.y));
        if r.intersects(clip) {
            heads.rect_filled(r, 0., T::PANEL);
            let active = d.active.0 == Some(k);
            head(
                &heads,
                rec,
                r,
                &k.to_string(),
                active,
                &format!("{path}/row[{k}]"),
            );
            point(rec, r, k, 0);
        }
    }
    for (k, (ir, label)) in l.indices.iter().zip(&d.indices).enumerate() {
        let ir = at(*ir);
        let w = layout::advance(label) * 12.;
        css_text(
            painter,
            pos2(ir.center().x - w / 2., ir.top()),
            label,
            font,
            0.,
            18.,
            T::INK_SOFT,
            None,
        );
        rec.node(
            || format!("{path}/index[{k}]"),
            ir,
            NodeStyle::new().text(label, font, T::INK_SOFT),
        );
    }
    if let Some(det) = &l.detail {
        let dr = at(det.rect);
        dotted(painter, dr);
        let mut all = Vec::new();
        for span in &det.spans {
            for (rr, line) in span {
                all.push(line.clone());
                css_text(painter, at(*rr).min, line, font, 0., 18., T::INK, None);
            }
        }
        all.push("×".to_owned());
        rec.node(
            || format!("{path}/detail"),
            dr,
            NodeStyle::new()
                .border(Line::dotted(T::INK))
                .text(&all.join(" "), font, T::INK),
        );
        if close_button(ui, rec, format!("{path}/detail.close"), at(det.close), 0) {
            action = Some(DpAction::Close(d.id.clone()));
        }
    }
    action
}

/// Wrapped lines as `innerText` reads them: a soft break after a hyphen
/// adds nothing, one at a space keeps the space.
fn joined(lines: &[String]) -> String {
    let mut out = String::new();
    for l in lines {
        if !out.is_empty() && !out.ends_with('-') {
            out.push(' ');
        }
        out.push_str(l);
    }
    out
}

/// `.dp-col-head span` / `.dp-row-head span`; the written row and column
/// read `.dp-head-active` (yellow, bold, ink).
fn head(p: &Painter, rec: &mut SceneRecorder, r: ERect, label: &str, active: bool, id: &str) {
    let (f, color) = if active {
        p.rect_filled(r, 0., T::YELLOW);
        (FontSpec::new(12., 700), T::INK)
    } else {
        (FontSpec::mono(12.), T::INK_SOFT)
    };
    let w = layout::advance(label) * 12.;
    css_text(
        p,
        pos2(r.center().x - w / 2., r.center().y - 9.),
        label,
        f,
        0.,
        18.,
        color,
        None,
    );
    let mut style = NodeStyle::new().text(label, f, color);
    if active {
        style = style.fill(T::YELLOW);
    }
    rec.node(|| id.to_owned(), r, style);
}
