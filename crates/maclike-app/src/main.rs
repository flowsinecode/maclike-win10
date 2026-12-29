//! Entry point for `maclike-win10`: renders the macOS-style Top Bar prototype.

mod config;

use std::time::{Duration, Instant};

use eframe::egui;
use maclike_core::{taskbar, window};
use tracing::{error, info};

use config::AppConfig;

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let cfg = AppConfig::load("config/default.toml");
    let _taskbar_guard = TaskbarGuard::new(cfg.general.hide_windows_taskbar);

    let screen_width = window::primary_screen_width().max(800) as f32;
    let bar_height = cfg.top_bar.height.max(24.0);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_position([0.0, 0.0])
            .with_inner_size([screen_width, bar_height])
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop),
        ..Default::default()
    };

    info!("Starting maclike-win10 top bar ({screen_width}x{bar_height})");

    eframe::run_native(
        "maclike-win10",
        options,
        Box::new(move |_cc| Ok(Box::new(TopBarApp::new(cfg)))),
    )
}

/// Ensures the Windows taskbar is restored if `maclike-app` exits cleanly or panics.
struct TaskbarGuard {
    was_hidden: bool,
}

impl TaskbarGuard {
    fn new(hide: bool) -> Self {
        if hide {
            if let Err(err) = taskbar::set_taskbar_visible(false) {
                error!("Failed to hide Windows taskbar: {err}");
            }
        }
        Self { was_hidden: hide }
    }
}

impl Drop for TaskbarGuard {
    fn drop(&mut self) {
        if self.was_hidden {
            let _ = taskbar::set_taskbar_visible(true);
        }
    }
}

struct TopBarApp {
    cfg: AppConfig,
    active_app: String,
    last_poll: Instant,
}

impl TopBarApp {
    fn new(cfg: AppConfig) -> Self {
        let active_app = Self::poll_active_app();
        Self {
            cfg,
            active_app,
            last_poll: Instant::now(),
        }
    }

    fn poll_active_app() -> String {
        match window::active_window() {
            Some(info) if info.process_name != "maclike-app" => info.process_name,
            _ => "Finder".to_string(),
        }
    }
}

impl eframe::App for TopBarApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.cfg.top_bar.show_active_app
            && self.last_poll.elapsed() >= Duration::from_millis(250)
        {
            self.active_app = Self::poll_active_app();
            self.last_poll = Instant::now();
        }

        // Keep polling periodically without spinning at 100% CPU.
        ui.ctx().request_repaint_after(Duration::from_millis(250));

        let frame = egui::Frame::NONE
            .fill(egui::Color32::from_rgba_unmultiplied(24, 24, 28, 215))
            .inner_margin(egui::Margin::symmetric(12, 4));

        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.strong("◆");
                ui.add_space(8.0);
                if self.cfg.top_bar.show_active_app {
                    ui.strong(&self.active_app);
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Quit").clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    ui.add_space(8.0);
                    ui.label("maclike-win10");
                });
            });
        });
    }
}
