// No console window beside the app's own.
#![cfg_attr(windows, windows_subsystem = "windows")]
mod drive;
mod grid;
mod shot;
use cpp_tutor_app::{
    settings::{overflows, Settings, MIN_WINDOW},
    state::AppState,
    views::{editor_pane::Editor, root},
};
use eframe::egui::*;
use std::time::Instant;
struct Tutor {
    state: AppState,
    editor: Editor,
    automation: shot::Automation,
    /// Whether the new window has yet to be found small enough for the screen.
    unplaced: bool,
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
        self.place(ctx);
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
impl Tutor {
    /// Windows opens a window as large as asked for, its lower end with the
    /// step controls off a small screen. Such a window fills the screen.
    fn place(&mut self, ctx: &Context) {
        let place = ctx.input(|i| i.viewport().outer_rect.zip(i.viewport().monitor_size));
        let Some((window, screen)) = place.filter(|_| self.unplaced) else {
            return;
        };
        self.unplaced = false;
        if overflows(window, screen) {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(true))
        }
    }
}
/// The window's icon. A Mac takes it from the bundle: an empty one keeps
/// eframe from setting its own.
fn icon() -> IconData {
    if cfg!(target_os = "macos") {
        return IconData::default();
    }
    let png = include_bytes!("../assets/icon/logo-256.png");
    eframe::icon_data::from_png_bytes(png).expect("a valid icon")
}

fn main() -> eframe::Result<()> {
    let start = Instant::now();
    // An app started from the desktop does not have the shell's PATH.
    let mut paths: Vec<_> =
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    paths.extend(runner::docker_dirs());
    if let Ok(path) = std::env::join_paths(paths) {
        std::env::set_var("PATH", path)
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
            .with_icon(icon())
            // Linux finds the icon and the name in the .desktop file by this.
            .with_app_id("cpp-tutor")
            .with_inner_size(size)
            .with_min_inner_size(if test { size } else { MIN_WINDOW })
            .with_resizable(!test)
            // The app's own strip is the title bar.
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
            .with_active(!test),
        persist_window: false,
        centered: cfg!(windows),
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
            let mut state = AppState::new(ctx, test);
            // To see on a Mac what Windows and Linux have.
            state.window_menus |= std::env::args().any(|a| a == "--window-menus");
            Ok(Box::new(Tutor {
                state,
                editor: Editor::default(),
                automation,
                unplaced: cfg!(windows) && !test,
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
