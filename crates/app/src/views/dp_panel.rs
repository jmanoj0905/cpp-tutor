use crate::{
    settings::Settings,
    theme::{dotted, Theme as T},
};
use eframe::egui::*;
use engine::{analysis::dp::*, Session};
use layout::dp::{arrow_path, grid_pitch, DIGIT_MIN};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::Path};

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
            None => s.dp().candidates.iter().any(|c| c.cell_id == id),
        };
        Some(if enabled { "raw" } else { "dp" })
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

#[derive(Default)]
pub struct State {
    pub table: Option<String>,
    pub selected: Option<Coord>,
    reads: bool,
    order: bool,
}
fn rc(c: &[i64]) -> (usize, usize) {
    match c {
        [r, c] => (*r as usize, *c as usize),
        [c] => (0, *c as usize),
        _ => (0, 0),
    }
}
fn coord(c: &[i64]) -> String {
    c.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

pub fn show(
    ui: &mut Ui,
    s: &Session,
    step: usize,
    state: &mut State,
    chips: &ChipStore,
    automated: bool,
) {
    let a = s.dp();
    let mut ids: Vec<_> = a
        .tables
        .keys()
        .filter(|i| chips.label(s, i) == Some("raw"))
        .collect();
    ids.sort();
    if ids.is_empty() {
        ui.monospace("No DP tables detected. Choose dp on a tracked array or map in Memory.");
        return;
    }
    if !ids.iter().any(|i| Some(*i) == state.table.as_ref()) {
        state.table = Some(ids[0].clone());
        state.selected = None;
    }
    ui.horizontal_wrapped(|ui| {
        for id in ids {
            if ui
                .selectable_label(
                    state.table.as_ref() == Some(id),
                    RichText::new(&a.tables[id].name).monospace(),
                )
                .on_hover_text(id)
                .clicked()
            {
                state.table = Some(id.clone());
                state.selected = None;
            }
        }
        if state.selected.is_some() && ui.button("Close  Esc").clicked() {
            state.selected = None;
        }
        ui.separator();
        ui.selectable_value(&mut state.reads, false, "Writes");
        ui.selectable_value(&mut state.reads, true, "Reads");
        ui.checkbox(&mut state.order, "Fill order");
    });
    let Some(c) = state.table.as_deref().and_then(|i| a.promote(i)) else {
        ui.monospace("No writes recorded.");
        return;
    };
    let view = a.dp_view(s, &c, step);
    let (rows, cols) = match c.dims.as_slice() {
        [r, c] => (*r, *c),
        [n] => (1, *n),
        _ => return,
    };
    let order = fill_order(&view.cells);
    let heat = if state.reads {
        read_counts(&a.read_steps(s, &c), step)
    } else {
        order.clone()
    };
    let max = heat.values().max().copied().unwrap_or(1) as f32;
    if automated && state.selected.is_none() {
        state.selected = view
            .cells
            .iter()
            .filter(|v| v.write_step.is_some())
            .max_by_key(|v| v.write_step)
            .map(|v| v.coord.clone());
    }
    let cone = a.cone(s, &c);
    let adjacent = state.selected.as_ref().and_then(|p| cone.get(&coord(p)));
    ui.monospace(format!(
        "{} × {}   ·   {}   ·   {} reads   ·   {} hits",
        rows,
        cols,
        match c.mode {
            DpMode::TopDown => "top-down",
            DpMode::BottomUp => "bottom-up",
        },
        view.reads.len(),
        view.reads.iter().filter(|r| r.hit).count()
    ));
    if let Some(p) = &state.selected {
        if let Some(cell) = view.cells.iter().find(|v| v.coord == *p) {
            ui.horizontal_wrapped(|ui| {
                ui.monospace(format!(
                    "{}[{}] = {}   {}",
                    c.name,
                    cell.label.clone().unwrap_or_else(|| coord(p)),
                    cell.value,
                    cell.write_step
                        .map(|n| format!("written at step {}", n + 1))
                        .unwrap_or_default()
                ));
                if let Some(edges) = adjacent {
                    ui.monospace(format!(
                        "{} inputs · {} dependents",
                        edges.operands.len(),
                        edges.dependents.len()
                    ));
                }
            });
            if let Some(reason) = cell.write_step.and_then(|w| explain_write(s, &c, p, w)) {
                if reason.operands.len() > 1 {
                    ui.horizontal_wrapped(|ui| {
                        for (i, op) in reason.operands.iter().enumerate() {
                            let label = format!(
                                "{} = {}",
                                op.text,
                                op.value
                                    .map(|n| n.to_string())
                                    .unwrap_or_else(|| "?".into())
                            );
                            ui.label(RichText::new(label).monospace().color(
                                if reason.winner == Some(i) {
                                    T::BLUE
                                } else {
                                    T::INK_SOFT
                                },
                            ));
                        }
                    });
                }
                ui.monospace(format!(
                    "{} {} {}   →   {}",
                    reason.lhs, reason.assign, reason.rhs, reason.written
                ));
            }
        }
    }
    ui.add_space(8.);
    let d = grid_pitch(cols, rows, ui.available_width() - 34.);
    ScrollArea::both().id_salt("dp-grid").show(ui, |ui| {
        let (canvas, _) = ui.allocate_exact_size(
            vec2(34. + cols as f32 * d, 26. + rows as f32 * d),
            Sense::hover(),
        );
        let origin = canvas.min + vec2(34., 26.);
        let painter = ui.painter_at(canvas);
        let center = |(r, c): (usize, usize)| origin + vec2(c as f32 + 0.5, r as f32 + 0.5) * d;
        for cell in &view.cells {
            let rect = Rect::from_center_size(center(rc(&cell.coord)), Vec2::splat(d - 2.));
            if !painter.clip_rect().intersects(rect) {
                continue;
            }
            let k = coord(&cell.coord);
            let ratio = heat.get(&k).copied().unwrap_or(0) as f32 / max;
            // `.dp-cell`: --yellow mixed into --panel by up to 55% heat.
            let mut color = T::PANEL.lerp_to_gamma(T::YELLOW, 0.55 * ratio);
            // `.dp-cone-operand` / `.dp-cone-dependent`: an inset 2px ring.
            let cone = adjacent.and_then(|edges| {
                if edges.dependents.contains(&cell.coord) {
                    Some(T::BLUE_PALE)
                } else if edges.operands.contains(&cell.coord) {
                    Some(T::BLUE)
                } else {
                    None
                }
            });
            if cell.write_step == Some(step) {
                color = T::YELLOW
            }
            let hit = view.reads.iter().any(|r| r.coord == cell.coord && r.hit);
            let miss = view.reads.iter().any(|r| r.coord == cell.coord && !r.hit);
            painter.rect_filled(rect, 0., color);
            dotted(&painter, rect);
            if let Some(ring) = cone {
                painter.rect_stroke(rect, 0., Stroke::new(2., ring), StrokeKind::Inside);
            }
            if hit {
                painter.rect_stroke(rect, 0., Stroke::new(2., T::BLUE), StrokeKind::Inside);
            }
            if miss {
                painter.circle_filled(rect.right_top() + vec2(-4., 4.), 3., T::RED);
            }
            if state.selected.as_ref() == Some(&cell.coord) {
                painter.rect_stroke(
                    rect.expand(1.),
                    0.,
                    Stroke::new(2., T::INK),
                    StrokeKind::Inside,
                );
            }
            if d >= DIGIT_MIN {
                let label = if state.order {
                    order.get(&k).map(usize::to_string).unwrap_or_default()
                } else {
                    cell.value.clone()
                };
                painter
                    .with_clip_rect(rect.intersect(painter.clip_rect()))
                    .text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        &label,
                        FontId::monospace(12.),
                        T::INK,
                    );
            }
            let response = ui
                .interact(rect, ui.id().with(&cell.id), Sense::click())
                .on_hover_text(format!(
                    "{}[{}] = {} ",
                    c.name,
                    cell.label.as_deref().unwrap_or(&k),
                    cell.value
                ));
            if response.clicked() {
                state.selected = if state.selected.as_ref() == Some(&cell.coord) {
                    None
                } else {
                    Some(cell.coord.clone())
                };
            }
        }
        if let Some(write) = &view.current_write {
            for read in view.reads.iter().filter(|r| r.hit && &r.coord != write) {
                let [a, b, end] =
                    arrow_path(rc(&read.coord), rc(write), d).map(|(x, y)| origin + vec2(x, y));
                let stroke = Stroke::new(1.4, T::BLUE);
                let tip = end - (end - b).normalized() * d * 0.36;
                painter.add(epaint::QuadraticBezierShape::from_points_stroke(
                    [a, b, tip],
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ));
                let delta = (tip - b).normalized() * 5.;
                painter.arrow(tip - delta, delta, stroke);
            }
        }
        let top = canvas.top().max(ui.clip_rect().top());
        let left = canvas.left().max(ui.clip_rect().left());
        painter.rect_filled(
            Rect::from_min_size(pos2(canvas.left(), top), vec2(canvas.width(), 24.)),
            0.,
            T::PANEL,
        );
        painter.rect_filled(
            Rect::from_min_size(pos2(left, canvas.top()), vec2(32., canvas.height())),
            0.,
            T::PANEL,
        );
        for col in 0..cols {
            let x = center((0, col)).x;
            if x > left + 31. {
                painter.text(
                    pos2(x, top + 12.),
                    Align2::CENTER_CENTER,
                    col,
                    FontId::monospace(10.),
                    T::INK_SOFT,
                );
            }
        }
        for row in 0..rows {
            let y = center((row, 0)).y;
            if y > top + 24. {
                painter.text(
                    pos2(left + 19., y),
                    Align2::CENTER_CENTER,
                    row,
                    FontId::monospace(10.),
                    T::INK_SOFT,
                );
            }
        }
    });
}
