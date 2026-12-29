//! Configuration schema and loader for `maclike-app`.

use std::fs;
use std::path::Path;

use serde::Deserialize;
use tracing::{info, warn};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub general: GeneralConfig,
    pub top_bar: TopBarConfig,
    pub dock: DockConfig,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BackgroundMode {
    #[default]
    Transparent,
    Glass,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub hide_windows_taskbar: bool,
    pub theme: String,
    pub background_mode: BackgroundMode,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            hide_windows_taskbar: false,
            theme: "dark".to_string(),
            background_mode: BackgroundMode::Transparent,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct TopBarConfig {
    pub enabled: bool,
    pub height: f32,
    pub reserve_space: bool,
    pub hide_on_fullscreen: bool,
    pub show_active_app: bool,
    pub show_clock: bool,
}

impl Default for TopBarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            height: 28.0,
            reserve_space: true,
            hide_on_fullscreen: true,
            show_active_app: true,
            show_clock: true,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct DockConfig {
    pub enabled: bool,
    pub icon_size: f32,
    pub magnification: bool,
    pub auto_hide: bool,
    pub pinned_apps: Vec<String>,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            icon_size: 48.0,
            magnification: true,
            auto_hide: false,
            pinned_apps: vec!["explorer.exe".to_string(), "cmd.exe".to_string()],
        }
    }
}

impl AppConfig {
    /// Loads configuration from `config/default.toml`, falling back to defaults on error.
    pub fn load(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref();
        match fs::read_to_string(path) {
            Ok(raw) => match toml::from_str::<Self>(&raw) {
                Ok(cfg) => {
                    info!("Loaded config from {}", path.display());
                    cfg
                }
                Err(err) => {
                    warn!("Invalid TOML in {} ({err}); using defaults", path.display());
                    Self::default()
                }
            },
            Err(_) => {
                info!("No config at {}; using defaults", path.display());
                Self::default()
            }
        }
    }
}
