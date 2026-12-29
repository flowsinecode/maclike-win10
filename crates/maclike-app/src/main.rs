//! Entry point for `maclike-win10`: transparent, fullscreen-aware, AppBar-pinned macOS Top Bar.

mod config;
mod fonts;

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Stroke,
    StrokeKind, Vec2,
};
use maclike_core::{
    actions,
    blur::{self, AccentState},
    taskbar,
    window::{self, MonitorRect},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tracing::{error, info};

use config::{AppConfig, BackgroundMode};

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let cfg = AppConfig::load("config/default.toml");
    let initial_width = window::primary_screen_width().max(800) as f32;
    let bar_height = cfg.top_bar.height.max(24.0);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_position([0.0, 0.0])
            .with_inner_size([initial_width, bar_height])
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_taskbar(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop),
        ..Default::default()
    };

    info!("Starting maclike-win10 top bar");

    eframe::run_native(
        "maclike-win10",
        options,
        Box::new(move |cc| Ok(Box::new(TopBarApp::new(cc, cfg)))),
    )
}

fn extract_hwnd(handle: &impl HasWindowHandle) -> Option<isize> {
    let raw = handle.window_handle().ok()?.as_raw();
    match raw {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    }
}

/// Ensures the Windows taskbar is restored when the app exits.
struct TaskbarGuard {
    hidden: bool,
}

impl TaskbarGuard {
    fn new(hide: bool) -> Self {
        let mut guard = Self { hidden: false };
        guard.set_hidden(hide);
        guard
    }

    fn set_hidden(&mut self, hide: bool) {
        if self.hidden == hide {
            return;
        }
        match taskbar::set_taskbar_visible(!hide) {
            Ok(()) => self.hidden = hide,
            Err(err) => error!("Failed to toggle Windows taskbar: {err}"),
        }
    }
}

impl Drop for TaskbarGuard {
    fn drop(&mut self) {
        if self.hidden {
            let _ = taskbar::set_taskbar_visible(true);
        }
    }
}

/// Registers a Windows AppBar top reservation and cleans it up on exit.
struct AppBarGuard {
    hwnd: Option<isize>,
    registered: bool,
}

impl AppBarGuard {
    fn new(hwnd: Option<isize>, mon: MonitorRect, height_px: i32, reserve: bool) -> Self {
        let mut guard = Self {
            hwnd,
            registered: false,
        };
        guard.set_reserved(reserve, mon, height_px);
        guard
    }

    fn set_reserved(&mut self, reserve: bool, mon: MonitorRect, height_px: i32) {
        let Some(hwnd_raw) = self.hwnd else {
            return;
        };
        if reserve && !self.registered {
            self.registered = window::register_top_appbar(hwnd_raw, mon, height_px);
        } else if !reserve && self.registered {
            window::unregister_appbar(hwnd_raw);
            self.registered = false;
            window::pin_top_bar(hwnd_raw, mon, height_px);
        }
    }
}

impl Drop for AppBarGuard {
    fn drop(&mut self) {
        if self.registered {
            if let Some(hwnd_raw) = self.hwnd {
                window::unregister_appbar(hwnd_raw);
            }
        }
    }
}

/// Polls for fullscreen apps even while the Top Bar is hidden so it restores promptly.
struct FullscreenWatcher {
    stop: Arc<AtomicBool>,
    enabled: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl FullscreenWatcher {
    fn spawn(
        hwnd: Option<isize>,
        mon: MonitorRect,
        height_px: i32,
        enabled_init: bool,
        ctx: egui::Context,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let enabled = Arc::new(AtomicBool::new(enabled_init));

        let Some(hwnd_raw) = hwnd else {
            return Self {
                stop,
                enabled,
                handle: None,
            };
        };

        let stop_ref = Arc::clone(&stop);
        let enabled_ref = Arc::clone(&enabled);

        let handle = thread::spawn(move || {
            let mut hidden_for_fs = false;
            while !stop_ref.load(Ordering::Relaxed) {
                let should_hide =
                    enabled_ref.load(Ordering::Relaxed) && window::is_fullscreen_active(hwnd_raw);

                if should_hide != hidden_for_fs {
                    window::set_overlay_visible(hwnd_raw, !should_hide, mon, height_px);
                    hidden_for_fs = should_hide;
                    if !should_hide {
                        ctx.request_repaint();
                    }
                }
                thread::sleep(Duration::from_millis(250));
            }
        });

        Self {
            stop,
            enabled,
            handle: Some(handle),
        }
    }
}

impl Drop for FullscreenWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActivePopover {
    None,
    LogoMenu,
    ControlCenter,
}

enum PopoverAction {
    ToggleBackground,
    ToggleReserveSpace,
    ToggleFullscreenHide,
    ToggleTaskbar,
    ShowDesktop,
    OpenTaskManager,
    OpenSettings,
    LockScreen,
    Quit,
}

struct TopBarApp {
    cfg: AppConfig,
    hwnd: Option<isize>,
    monitor: MonitorRect,
    bar_height_px: i32,
    taskbar_guard: TaskbarGuard,
    appbar_guard: AppBarGuard,
    fs_watcher: FullscreenWatcher,
    active_app: String,
    clock_text: String,
    last_poll: Instant,
    popover: ActivePopover,
    popover_anchor_x: f32,
}

impl TopBarApp {
    fn new(cc: &eframe::CreationContext<'_>, cfg: AppConfig) -> Self {
        fonts::configure_fonts_and_style(&cc.egui_ctx);

        let scale = cc.egui_ctx.pixels_per_point().max(1.0);
        let bar_height_pts = cfg.top_bar.height.max(24.0);
        let bar_height_px = (bar_height_pts * scale).round() as i32;
        let hwnd = extract_hwnd(cc);

        let monitor = match hwnd {
            Some(hwnd_raw) => window::monitor_rect_for_window(hwnd_raw),
            None => MonitorRect {
                left: 0,
                top: 0,
                right: window::primary_screen_width().max(800),
                bottom: 1080,
            },
        };

        if let Some(hwnd_raw) = hwnd {
            window::configure_overlay_bar(hwnd_raw, monitor, bar_height_px);
            apply_background_mode(hwnd_raw, &cfg.general.background_mode);
        }

        cc.egui_ctx
            .send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(
                monitor.left as f32 / scale,
                monitor.top as f32 / scale,
            )));
        cc.egui_ctx
            .send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(
                monitor.width() as f32 / scale,
                bar_height_pts,
            )));

        let taskbar_guard = TaskbarGuard::new(cfg.general.hide_windows_taskbar);
        let appbar_guard =
            AppBarGuard::new(hwnd, monitor, bar_height_px, cfg.top_bar.reserve_space);
        let fs_watcher = FullscreenWatcher::spawn(
            hwnd,
            monitor,
            bar_height_px,
            cfg.top_bar.hide_on_fullscreen,
            cc.egui_ctx.clone(),
        );

        let active_app = Self::poll_active_app("Finder");
        let clock_text = window::format_local_datetime();

        Self {
            cfg,
            hwnd,
            monitor,
            bar_height_px,
            taskbar_guard,
            appbar_guard,
            fs_watcher,
            active_app,
            clock_text,
            last_poll: Instant::now(),
            popover: ActivePopover::None,
            popover_anchor_x: 8.0,
        }
    }

    fn poll_active_app(fallback: &str) -> String {
        match window::active_window() {
            Some(info) => {
                if info.process_name.eq_ignore_ascii_case("maclike-app") {
                    return fallback.to_string();
                }
                if info.class_name == "Progman"
                    || info.class_name == "WorkerW"
                    || info.class_name == "Shell_TrayWnd"
                    || info.class_name == "Shell_SecondaryTrayWnd"
                {
                    return "Finder".to_string();
                }
                friendly_app_name(&info.process_name)
            }
            None => "Finder".to_string(),
        }
    }

    fn sync_background_mode(&self) {
        if let Some(hwnd_raw) = self.hwnd {
            apply_background_mode(hwnd_raw, &self.cfg.general.background_mode);
        }
    }

    fn enforce_locked_bounds(&mut self, ctx: &egui::Context) {
        let Some(hwnd_raw) = self.hwnd else {
            return;
        };
        let scale = ctx.pixels_per_point().max(1.0);
        let latest_mon = window::monitor_rect_for_window(hwnd_raw);
        let expected_h = (self.cfg.top_bar.height.max(24.0) * scale).round() as i32;

        if latest_mon != self.monitor || expected_h != self.bar_height_px {
            self.monitor = latest_mon;
            self.bar_height_px = expected_h;
            if self.cfg.top_bar.reserve_space {
                self.appbar_guard.set_reserved(false, latest_mon, expected_h);
                self.appbar_guard.set_reserved(true, latest_mon, expected_h);
            }
        }

        if let Some((x, y, w, h)) = window::window_rect_px(hwnd_raw) {
            if x != self.monitor.left
                || y != self.monitor.top
                || w != self.monitor.width()
                || h != self.bar_height_px
            {
                window::pin_top_bar(hwnd_raw, self.monitor, self.bar_height_px);
            }
        }
    }

    fn apply_popover_action(&mut self, ctx: &egui::Context, action: PopoverAction) {
        match action {
            PopoverAction::ToggleBackground => {
                self.cfg.general.background_mode = match self.cfg.general.background_mode {
                    BackgroundMode::Transparent => BackgroundMode::Glass,
                    BackgroundMode::Glass => BackgroundMode::Transparent,
                };
                self.sync_background_mode();
            }
            PopoverAction::ToggleReserveSpace => {
                self.cfg.top_bar.reserve_space = !self.cfg.top_bar.reserve_space;
                self.appbar_guard.set_reserved(
                    self.cfg.top_bar.reserve_space,
                    self.monitor,
                    self.bar_height_px,
                );
            }
            PopoverAction::ToggleFullscreenHide => {
                self.cfg.top_bar.hide_on_fullscreen = !self.cfg.top_bar.hide_on_fullscreen;
                self.fs_watcher
                    .enabled
                    .store(self.cfg.top_bar.hide_on_fullscreen, Ordering::Relaxed);
            }
            PopoverAction::ToggleTaskbar => {
                let next = !self.taskbar_guard.hidden;
                self.taskbar_guard.set_hidden(next);
            }
            PopoverAction::ShowDesktop => actions::show_desktop(),
            PopoverAction::OpenTaskManager => actions::open_task_manager(),
            PopoverAction::OpenSettings => actions::open_windows_settings(),
            PopoverAction::LockScreen => {
                if let Err(err) = actions::lock_screen() {
                    error!("Failed to lock workstation: {err}");
                }
            }
            PopoverAction::Quit => {
                self.popover = ActivePopover::None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn render_popover(&mut self, ctx: &egui::Context) {
        if self.popover == ActivePopover::None {
            return;
        }

        let bar_h = self.cfg.top_bar.height.max(24.0);
        let (width, height) = match self.popover {
            ActivePopover::LogoMenu => (246.0, 326.0),
            ActivePopover::ControlCenter => (238.0, 158.0),
            ActivePopover::None => return,
        };

        let scale = ctx.pixels_per_point().max(1.0);
        let screen_w_pts = self.monitor.width() as f32 / scale;
        let mon_left_pts = self.monitor.left as f32 / scale;
        let mon_top_pts = self.monitor.top as f32 / scale;

        let pos_x = self
            .popover_anchor_x
            .clamp(mon_left_pts + 8.0, (mon_left_pts + screen_w_pts - width - 8.0).max(8.0));
        let pos_y = mon_top_pts + bar_h + 4.0;

        let vp_id = egui::ViewportId::from_hash_of("maclike_topbar_popover");
        let builder = egui::ViewportBuilder::default()
            .with_position([pos_x, pos_y])
            .with_inner_size([width, height])
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_taskbar(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);

        let mut close_requested = false;
        let mut pending_action: Option<PopoverAction> = None;

        let popover_kind = self.popover;
        let bg_mode = self.cfg.general.background_mode.clone();
        let taskbar_hidden = self.taskbar_guard.hidden;
        let reserve_space = self.cfg.top_bar.reserve_space;
        let hide_on_fs = self.cfg.top_bar.hide_on_fullscreen;

        ctx.show_viewport_immediate(vp_id, builder, |ui, _class| {
            if ui.ctx().input(|i| {
                i.key_pressed(egui::Key::Escape) || i.viewport().focused == Some(false)
            }) {
                close_requested = true;
            }

            let panel_frame = egui::Frame::NONE
                .fill(Color32::from_rgba_unmultiplied(32, 34, 40, 240))
                .stroke(Stroke::new(1.0, Color32::from_white_alpha(36)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(8));

            egui::CentralPanel::default()
                .frame(panel_frame)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                    match popover_kind {
                        ActivePopover::LogoMenu => {
                            if menu_row(ui, "About maclike-win10", Some("v0.1")) {
                                close_requested = true;
                            }
                            ui.separator();
                            let bg_label = match bg_mode {
                                BackgroundMode::Transparent => "Background: Transparent",
                                BackgroundMode::Glass => "Background: Glass Blur",
                            };
                            if menu_row(ui, bg_label, Some("Switch")) {
                                pending_action = Some(PopoverAction::ToggleBackground);
                                close_requested = true;
                            }
                            let reserve_label = if reserve_space {
                                "Reserve Top Space: On"
                            } else {
                                "Reserve Top Space: Off"
                            };
                            if menu_row(ui, reserve_label, None) {
                                pending_action = Some(PopoverAction::ToggleReserveSpace);
                                close_requested = true;
                            }
                            let fs_label = if hide_on_fs {
                                "Hide on Fullscreen: On"
                            } else {
                                "Hide on Fullscreen: Off"
                            };
                            if menu_row(ui, fs_label, None) {
                                pending_action = Some(PopoverAction::ToggleFullscreenHide);
                                close_requested = true;
                            }
                            let tb_label = if taskbar_hidden {
                                "Show Windows Taskbar"
                            } else {
                                "Hide Windows Taskbar"
                            };
                            if menu_row(ui, tb_label, None) {
                                pending_action = Some(PopoverAction::ToggleTaskbar);
                                close_requested = true;
                            }
                            ui.separator();
                            if menu_row(ui, "Show Desktop", Some("Win+D")) {
                                pending_action = Some(PopoverAction::ShowDesktop);
                                close_requested = true;
                            }
                            if menu_row(ui, "Task Manager", Some("Ctrl+Shift+Esc")) {
                                pending_action = Some(PopoverAction::OpenTaskManager);
                                close_requested = true;
                            }
                            if menu_row(ui, "Windows Settings", Some("Win+I")) {
                                pending_action = Some(PopoverAction::OpenSettings);
                                close_requested = true;
                            }
                            if menu_row(ui, "Lock Screen", Some("Win+L")) {
                                pending_action = Some(PopoverAction::LockScreen);
                                close_requested = true;
                            }
                            ui.separator();
                            if menu_row(ui, "Quit maclike-win10", Some("Esc")) {
                                pending_action = Some(PopoverAction::Quit);
                            }
                        }
                        ActivePopover::ControlCenter => {
                            ui.label(
                                egui::RichText::new("Control Center")
                                    .font(FontId::new(13.0, fonts::semibold_family()))
                                    .color(Color32::WHITE),
                            );
                            ui.add_space(2.0);
                            let bg_label = match bg_mode {
                                BackgroundMode::Transparent => "Style: Transparent",
                                BackgroundMode::Glass => "Style: Frosted Glass",
                            };
                            if menu_row(ui, bg_label, Some("Toggle")) {
                                pending_action = Some(PopoverAction::ToggleBackground);
                            }
                            let fs_label = if hide_on_fs {
                                "Hide on Fullscreen: On"
                            } else {
                                "Hide on Fullscreen: Off"
                            };
                            if menu_row(ui, fs_label, Some("Toggle")) {
                                pending_action = Some(PopoverAction::ToggleFullscreenHide);
                            }
                            let tb_label = if taskbar_hidden {
                                "Taskbar: Hidden"
                            } else {
                                "Taskbar: Visible"
                            };
                            if menu_row(ui, tb_label, Some("Toggle")) {
                                pending_action = Some(PopoverAction::ToggleTaskbar);
                            }
                            ui.separator();
                            if menu_row(ui, "Quit maclike-win10", None) {
                                pending_action = Some(PopoverAction::Quit);
                            }
                        }
                        ActivePopover::None => {}
                    }
                });
        });

        if let Some(action) = pending_action {
            self.apply_popover_action(ctx, action);
        }
        if close_requested {
            self.popover = ActivePopover::None;
        }
    }
}

impl eframe::App for TopBarApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.enforce_locked_bounds(&ctx);

        if self.last_poll.elapsed() >= Duration::from_millis(250) {
            if self.cfg.top_bar.show_active_app {
                self.active_app = Self::poll_active_app(&self.active_app);
            }
            if self.cfg.top_bar.show_clock {
                self.clock_text = window::format_local_datetime();
            }
            self.last_poll = Instant::now();
        }

        ctx.request_repaint_after(Duration::from_millis(250));

        let bar_fill = match self.cfg.general.background_mode {
            BackgroundMode::Transparent => Color32::TRANSPARENT,
            BackgroundMode::Glass => Color32::from_rgba_unmultiplied(18, 20, 26, 56),
        };

        let frame = egui::Frame::NONE
            .fill(bar_fill)
            .inner_margin(egui::Margin::symmetric(10, 0));

        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let bar_rect = ui.max_rect();

            if self.cfg.general.background_mode == BackgroundMode::Glass {
                ui.painter().line_segment(
                    [
                        Pos2::new(bar_rect.left(), bar_rect.bottom() - 0.5),
                        Pos2::new(bar_rect.right(), bar_rect.bottom() - 0.5),
                    ],
                    Stroke::new(1.0, Color32::from_white_alpha(28)),
                );
            }

            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;

                // Leading: Maclike actions menu + Windows left taskbar icons (Start, Search, Task View)
                let logo_resp = bar_logo_button(ui, self.popover == ActivePopover::LogoMenu);
                if logo_resp.clicked() {
                    self.popover = if self.popover == ActivePopover::LogoMenu {
                        ActivePopover::None
                    } else {
                        self.popover_anchor_x = logo_resp.rect.left();
                        ActivePopover::LogoMenu
                    };
                }

                if bar_windows_start_button(ui).clicked() {
                    self.popover = ActivePopover::None;
                    actions::open_start_menu();
                }

                if bar_search_button(ui).clicked() {
                    self.popover = ActivePopover::None;
                    actions::open_search();
                }

                if bar_task_view_button(ui).clicked() {
                    self.popover = ActivePopover::None;
                    actions::open_task_view();
                }

                if self.cfg.top_bar.show_active_app {
                    ui.add_space(4.0);
                    bar_app_label(ui, &self.active_app);
                }

                // Trailing: Control Center & Live Clock
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    if self.cfg.top_bar.show_clock {
                        let clock_resp = bar_text_button(
                            ui,
                            &self.clock_text,
                            self.popover == ActivePopover::ControlCenter,
                        );
                        if clock_resp.clicked() {
                            self.popover = if self.popover == ActivePopover::ControlCenter {
                                ActivePopover::None
                            } else {
                                self.popover_anchor_x = clock_resp.rect.right() - 238.0;
                                ActivePopover::ControlCenter
                            };
                        }
                    }

                    let cc_resp =
                        bar_control_center_button(ui, self.popover == ActivePopover::ControlCenter);
                    if cc_resp.clicked() {
                        self.popover = if self.popover == ActivePopover::ControlCenter {
                            ActivePopover::None
                        } else {
                            self.popover_anchor_x = cc_resp.rect.right() - 238.0;
                            ActivePopover::ControlCenter
                        };
                    }
                });
            });
        });

        self.render_popover(&ctx);
    }
}

fn apply_background_mode(hwnd_raw: isize, mode: &BackgroundMode) {
    let result = match mode {
        BackgroundMode::Transparent => blur::apply_window_blur(hwnd_raw, AccentState::Disabled, 0),
        BackgroundMode::Glass => {
            blur::apply_window_blur(hwnd_raw, AccentState::EnableAcrylicBlurBehind, 0x2614_161A)
        }
    };
    if let Err(err) = result {
        error!("Failed to apply background mode: {err}");
    }
}

fn friendly_app_name(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    match lower.as_str() {
        "explorer" => "Finder".to_string(),
        "code" => "VS Code".to_string(),
        "windowsterminal" => "Terminal".to_string(),
        "cmd" => "Command Prompt".to_string(),
        "powershell" | "pwsh" => "PowerShell".to_string(),
        "chrome" => "Google Chrome".to_string(),
        "msedge" => "Microsoft Edge".to_string(),
        "firefox" => "Firefox".to_string(),
        "zen" => "Zen".to_string(),
        _ => {
            let mut chars = raw.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => "Finder".to_string(),
            }
        }
    }
}

fn bar_pill_background(
    ui: &egui::Ui,
    id: egui::Id,
    rect: Rect,
    active: bool,
    hovered: bool,
    pressed: bool,
) {
    let hover_t = ui.ctx().animate_bool_with_time(id, hovered || active, 0.14);
    let alpha = if pressed {
        72
    } else if active {
        56
    } else {
        (hover_t * 44.0).round() as u8
    };
    if alpha > 0 {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(5),
            Color32::from_white_alpha(alpha),
        );
    }
}

fn draw_shadowed_galley(
    ui: &egui::Ui,
    text: &str,
    font: FontId,
    rect: Rect,
) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE);
    let text_pos = Pos2::new(
        rect.center().x - galley.size().x * 0.5,
        rect.center().y - galley.size().y * 0.5 - 0.5,
    );
    let shadow = ui
        .painter()
        .layout_no_wrap(text.to_string(), font, Color32::from_black_alpha(150));
    ui.painter()
        .galley(text_pos + Vec2::new(0.0, 1.0), shadow, Color32::TRANSPARENT);
    ui.painter().galley(text_pos, galley, Color32::WHITE);
}

/// Non-interactive active application label: clicking does not open any menu.
fn bar_app_label(ui: &mut egui::Ui, text: &str) {
    let font = FontId::new(13.0, fonts::semibold_family());
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE);
    let desired_size = Vec2::new(galley.size().x + 12.0, 22.0);
    let (rect, _) = ui.allocate_exact_size(desired_size, Sense::hover());
    draw_shadowed_galley(ui, text, font, rect);
}

fn bar_text_button(ui: &mut egui::Ui, text: &str, active: bool) -> egui::Response {
    let font = FontId::new(13.0, FontFamily::Proportional);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE);
    let desired_size = Vec2::new(galley.size().x + 16.0, 22.0);
    let (rect, response) = ui.allocate_exact_size(desired_size, Sense::click());

    bar_pill_background(
        ui,
        response.id,
        rect,
        active,
        response.hovered(),
        response.is_pointer_button_down_on(),
    );
    draw_shadowed_galley(ui, text, font, rect);
    response
}

fn bar_logo_button(ui: &mut egui::Ui, active: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(28.0, 22.0), Sense::click());
    bar_pill_background(
        ui,
        response.id,
        rect,
        active,
        response.hovered(),
        response.is_pointer_button_down_on(),
    );

    let c = rect.center();
    let draw_mark = |offset: Vec2, color: Color32| {
        let p = c + offset;
        let r = 2.1;
        let d = 3.2;
        let stroke = Stroke::new(1.3, color);
        ui.painter().rect_stroke(
            Rect::from_center_size(p, Vec2::splat(d * 2.0)),
            CornerRadius::ZERO,
            stroke,
            StrokeKind::Middle,
        );
        for (dx, dy) in [(-d, -d), (d, -d), (-d, d), (d, d)] {
            ui.painter()
                .circle_stroke(p + Vec2::new(dx, dy), r, stroke);
        }
    };

    draw_mark(Vec2::new(0.0, 1.0), Color32::from_black_alpha(145));
    draw_mark(Vec2::ZERO, Color32::WHITE);

    response.on_hover_text("maclike Menu")
}

/// Windows Start icon (four-pane grid) commonly placed on the left of Windows taskbar.
fn bar_windows_start_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(26.0, 22.0), Sense::click());
    bar_pill_background(
        ui,
        response.id,
        rect,
        false,
        response.hovered(),
        response.is_pointer_button_down_on(),
    );

    let c = rect.center();
    let draw_grid = |offset: Vec2, color: Color32| {
        let p = c + offset;
        let s = 4.5;
        let g = 1.4;
        for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let pane_center = p + Vec2::new(dx * (s * 0.5 + g * 0.5), dy * (s * 0.5 + g * 0.5));
            ui.painter().rect_filled(
                Rect::from_center_size(pane_center, Vec2::splat(s)),
                CornerRadius::same(1),
                color,
            );
        }
    };

    draw_grid(Vec2::new(0.0, 1.0), Color32::from_black_alpha(145));
    draw_grid(Vec2::ZERO, Color32::WHITE);

    response.on_hover_text("Start")
}

/// Windows Search icon (magnifying glass).
fn bar_search_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(26.0, 22.0), Sense::click());
    bar_pill_background(
        ui,
        response.id,
        rect,
        false,
        response.hovered(),
        response.is_pointer_button_down_on(),
    );

    let c = rect.center();
    let draw_lens = |offset: Vec2, color: Color32| {
        let p = c + offset;
        let stroke = Stroke::new(1.35, color);
        let center = p + Vec2::new(-1.2, -1.2);
        ui.painter().circle_stroke(center, 4.0, stroke);
        ui.painter()
            .line_segment([p + Vec2::new(1.7, 1.7), p + Vec2::new(5.0, 5.0)], stroke);
    };

    draw_lens(Vec2::new(0.0, 1.0), Color32::from_black_alpha(145));
    draw_lens(Vec2::ZERO, Color32::WHITE);

    response.on_hover_text("Search (Win+S)")
}

/// Windows Task View icon (overlapping window frames).
fn bar_task_view_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(26.0, 22.0), Sense::click());
    bar_pill_background(
        ui,
        response.id,
        rect,
        false,
        response.hovered(),
        response.is_pointer_button_down_on(),
    );

    let c = rect.center();
    let draw_frames = |offset: Vec2, color: Color32| {
        let p = c + offset;
        let stroke = Stroke::new(1.2, color);
        ui.painter().rect_stroke(
            Rect::from_center_size(p + Vec2::new(-1.8, -1.2), Vec2::new(8.0, 6.5)),
            CornerRadius::same(1),
            stroke,
            StrokeKind::Middle,
        );
        ui.painter().rect_stroke(
            Rect::from_center_size(p + Vec2::new(2.0, 1.8), Vec2::new(7.5, 6.0)),
            CornerRadius::same(1),
            stroke,
            StrokeKind::Middle,
        );
    };

    draw_frames(Vec2::new(0.0, 1.0), Color32::from_black_alpha(145));
    draw_frames(Vec2::ZERO, Color32::WHITE);

    response.on_hover_text("Task View (Win+Tab)")
}

fn bar_control_center_button(ui: &mut egui::Ui, active: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(28.0, 22.0), Sense::click());
    bar_pill_background(
        ui,
        response.id,
        rect,
        active,
        response.hovered(),
        response.is_pointer_button_down_on(),
    );

    let c = rect.center();
    let draw_toggles = |offset: Vec2, color: Color32| {
        let p = c + offset;
        let stroke = Stroke::new(1.1, color);
        let top_pill = Rect::from_center_size(p + Vec2::new(0.0, -3.0), Vec2::new(12.0, 5.0));
        let bot_pill = Rect::from_center_size(p + Vec2::new(0.0, 3.0), Vec2::new(12.0, 5.0));
        ui.painter()
            .rect_stroke(top_pill, CornerRadius::same(3), stroke, StrokeKind::Middle);
        ui.painter()
            .circle_filled(p + Vec2::new(-3.2, -3.0), 1.6, color);
        ui.painter()
            .rect_stroke(bot_pill, CornerRadius::same(3), stroke, StrokeKind::Middle);
        ui.painter()
            .circle_filled(p + Vec2::new(3.2, 3.0), 1.6, color);
    };

    draw_toggles(Vec2::new(0.0, 1.0), Color32::from_black_alpha(145));
    draw_toggles(Vec2::ZERO, Color32::WHITE);

    response.on_hover_text("Control Center")
}

fn menu_row(ui: &mut egui::Ui, label: &str, shortcut: Option<&str>) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click());

    let hover_t = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered(), 0.12);
    if response.is_pointer_button_down_on() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(5),
            Color32::from_rgb(10, 132, 255),
        );
    } else if hover_t > 0.01 {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(5),
            Color32::from_rgba_unmultiplied(10, 132, 255, (hover_t * 210.0) as u8),
        );
    }

    let font = FontId::new(13.0, FontFamily::Proportional);
    ui.painter().text(
        Pos2::new(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        Color32::WHITE,
    );

    if let Some(hint) = shortcut {
        ui.painter().text(
            Pos2::new(rect.right() - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
            hint,
            FontId::new(11.5, FontFamily::Proportional),
            Color32::from_white_alpha(170),
        );
    }

    response.clicked()
}
