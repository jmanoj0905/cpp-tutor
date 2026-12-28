mod drive;
mod grid;
mod shot;
use cpp_tutor_app::{
    settings::{Settings, MIN_WINDOW},
    state::AppState,
    views::{editor_pane::Editor, root},
};
use eframe::egui::*;
use std::time::Instant;
struct Tutor {
    state: AppState,
    editor: Editor,
    automation: shot::Automation,
    #[cfg(target_os = "macos")]
    menu: Option<cpp_tutor_app::menu::MenuBar>,
}
impl eframe::App for Tutor {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        let t = Instant::now();
        self.state.poll(ctx);
        self.state.speculate(ctx);
        if self.automation.before(ctx, &mut self.state) {
            return;
        }
        #[cfg(target_os = "macos")]
        if let Some(menu) = self.menu.as_mut() {
            menu.poll(&mut self.state)
        }
        if !self.automation.active() {
            self.state.closing()
        }
        root::show(ctx, &mut self.state, &mut self.editor);
        self.state.window(ctx);
        self.state.autosave(ctx);
        self.automation.after(ctx, &mut self.state, t)
    }
    fn on_exit(&mut self) {
        self.state.keep_unsaved()
    }
    fn raw_input_hook(&mut self, _: &Context, raw: &mut RawInput) {
        self.automation.raw_input(raw)
    }
}
fn main() -> eframe::Result<()> {
    let start = Instant::now();
    // Finder launches do not inherit the interactive shell's PATH.
    if let Some(home) = std::env::var_os("HOME") {
        let home = std::path::PathBuf::from(home);
        let mut paths: Vec<_> =
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
        paths.extend([
            "/opt/homebrew/bin".into(),
            "/usr/local/bin".into(),
            home.join(".docker/bin"),
            home.join(".orbstack/bin"),
        ]);
        if let Ok(path) = std::env::join_paths(paths) {
            std::env::set_var("PATH", path)
        }
    }
    let automation = shot::Automation::parse(start);
    let test = automation.active();
    let size = if test {
        automation.window_size()
    } else {
        // The size it was left at.
        Settings::path()
            .and_then(|p| Settings::load(&p).window)
            .unwrap_or_else(|| automation.window_size())
    };
    let mut options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: ViewportBuilder::default()
            // Empty: keep the bundle's icon, not eframe's stock one.
            .with_icon(IconData::default())
            .with_inner_size(size)
            .with_min_inner_size(if test { size } else { MIN_WINDOW })
            .with_resizable(!test)
            // The app's own strip is the title bar.
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
            .with_active(!test),
        persist_window: false,
        ..Default::default()
    };
    options.wgpu_options.present_mode = wgpu::PresentMode::AutoNoVsync;
    let failed = automation.failed.clone();
    let done = automation.done.clone();
    let dumping = automation.dumping();
    eframe::run_native(
        "CPP-TUTOR",
        options,
        Box::new(move |cc| {
            let ctx = &cc.egui_ctx;
            let mut style = Style {
                visuals: Visuals::light(),
                ..Default::default()
            };
            style.visuals.window_corner_radius = CornerRadius::ZERO;
            style.visuals.menu_corner_radius = CornerRadius::ZERO;
            style.visuals.override_text_color = Some(cpp_tutor_app::theme::Theme::INK);
            for v in [
                &mut style.visuals.widgets.inactive,
                &mut style.visuals.widgets.hovered,
                &mut style.visuals.widgets.active,
                &mut style.visuals.widgets.open,
                &mut style.visuals.widgets.noninteractive,
            ] {
                v.corner_radius = CornerRadius::ZERO
            }
            style.animation_time = 0.;
            style.scroll_animation = eframe::egui::style::ScrollAnimation::none();
            ctx.set_style(style);
            if test {
                eprintln!(
                    "wgpu {:?}",
                    cc.wgpu_render_state
                        .as_ref()
                        .unwrap()
                        .adapter
                        .get_info()
                        .backend
                )
            }
            Ok(Box::new(Tutor {
                state: AppState::new(ctx, test),
                editor: Editor::default(),
                automation,
                // Scripted runs (dumps, benches) keep the default menu.
                #[cfg(target_os = "macos")]
                menu: (!test).then(|| cpp_tutor_app::menu::MenuBar::install(ctx)),
            }))
        }),
    )?;
    let failed = failed.load(std::sync::atomic::Ordering::Relaxed);
    if shot::interrupted(
        test,
        failed,
        done.load(std::sync::atomic::Ordering::Relaxed),
    ) {
        eprintln!("ERROR {} interrupted", if dumping { "dump" } else { "run" });
        std::process::exit(1)
    }
    if failed {
        std::process::exit(1)
    }
    Ok(())
}
