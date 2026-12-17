use eframe::{egui::*, egui_wgpu};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};
fn digits(y: usize, step: usize, mixed: bool) -> String {
    (0..100)
        .map(|x| {
            let seed = if mixed {
                let mut n = (y * 100 + x) as u32;
                n = ((n >> 16) ^ n).wrapping_mul(0x45d9f3b);
                n = ((n >> 16) ^ n).wrapping_mul(0x45d9f3b);
                (n ^ (n >> 16)) as usize
            } else {
                y + x
            };
            (b'0' + ((seed + step) % 10) as u8) as char
        })
        .collect()
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn ten_thousand_changed_cells() {
    for mixed in [false, true] {
        for step in 0..100 {
            let mut changes = 0;
            for y in 0..100 {
                let a = digits(y, step, mixed);
                let b = digits(y, step + 1, mixed);
                changes += a.bytes().zip(b.bytes()).filter(|(a, b)| a != b).count();
            }
            assert_eq!(changes, 10000);
        }
    }
}
struct End {
    t: Instant,
    before: std::sync::atomic::AtomicU64,
    times: Arc<Mutex<Vec<f64>>>,
}
impl egui_wgpu::CallbackTrait for End {
    fn prepare(
        &self,
        _: &wgpu::Device,
        _: &wgpu::Queue,
        _: &egui_wgpu::ScreenDescriptor,
        _: &mut wgpu::CommandEncoder,
        _: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        self.before.store(
            self.t.elapsed().as_nanos() as u64,
            std::sync::atomic::Ordering::Relaxed,
        );
        vec![]
    }
    fn paint(
        &self,
        _: epaint::PaintCallbackInfo,
        _: &mut wgpu::RenderPass<'static>,
        _: &egui_wgpu::CallbackResources,
    ) {
        let ms = self.t.elapsed().as_secs_f64() * 1000.;
        let mut v = self.times.lock().unwrap();
        v.push(ms);
        eprintln!(
            "FRAME_MS {} {:.4} prepare={:.4}",
            v.len(),
            ms,
            self.before.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1e6
        );
    }
}
#[derive(Default)]
pub struct Grid {
    times: Arc<Mutex<Vec<f64>>>,
    size: Vec2,
    done: bool,
    step: usize,
    mixed: bool,
}
impl Grid {
    /// The mixed pass has reported its RESULT.
    pub fn finished(&self) -> bool {
        self.done
    }
    pub fn draw(&mut self, ctx: &Context) {
        if self.done {
            return;
        }
        let mut v = self.times.lock().unwrap();
        if self.size != ctx.content_rect().size() {
            self.size = ctx.content_rect().size();
            self.step = 0;
            if !v.is_empty() {
                eprintln!("RESIZED discard={} frames", v.len());
                v.clear();
            }
        }
        if v.len() >= 100 {
            v.sort_by(f64::total_cmp);
            eprintln!(
                "RESULT mixed={} samples={} median={:.4} p95={:.4} max={:.4} under_16={}",
                self.mixed,
                v.len(),
                (v[49] + v[50]) / 2.,
                v[94],
                v[99],
                v.iter().filter(|ms| **ms < 16.).count()
            );
            if self.mixed {
                self.done = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            }
            v.clear();
            self.mixed = true;
            self.step = 0;
        }
        drop(v);
        let t = Instant::now();
        let bounds = ctx.content_rect();
        let painter = ctx.layer_painter(LayerId::background());
        let pitch = bounds.width() / 100.;
        let h = bounds.height() / 100.;
        let font = FontId::monospace(h * 0.78);
        let advance = ctx.fonts_mut(|f| f.glyph_width(&font, '0'));
        let fmt = TextFormat {
            font_id: font,
            extra_letter_spacing: pitch - advance,
            line_height: Some(h),
            color: Color32::BLACK,
            ..Default::default()
        };
        if self.step == 0 {
            eprintln!("START mixed={} size={:?}", self.mixed, bounds.size());
        }
        painter.rect_filled(bounds, 0., Color32::WHITE);
        for n in 0..=100 {
            let x = bounds.min.x + (n as f32) * pitch;
            let y = bounds.min.y + (n as f32) * h;
            painter.vline(x, bounds.y_range(), Stroke::new(1., Color32::GRAY));
            painter.hline(bounds.x_range(), y, Stroke::new(1., Color32::GRAY));
        }
        for row in 0..100 {
            let mut job = text::LayoutJob::default();
            job.append(&digits(row, self.step, self.mixed), 0., fmt.clone());
            let galley = painter.layout_job(job);
            if self.step == 0 {
                assert_eq!(galley.rows.len(), 1);
                let glyphs = &galley.rows[0].glyphs;
                assert_eq!(glyphs.len(), 100);
                assert!(glyphs[99].pos.x + advance + (pitch - advance) / 2. <= bounds.width());
            }
            let pos = bounds.min + vec2((pitch - advance) / 2., row as f32 * h);
            painter.galley(pos, galley, Color32::BLACK);
        }
        if self.step >= 20 {
            painter.add(egui_wgpu::Callback::new_paint_callback(
                bounds,
                End {
                    t,
                    before: Default::default(),
                    times: self.times.clone(),
                },
            ));
        }
        self.step += 1;

        ctx.request_repaint();
    }
}
