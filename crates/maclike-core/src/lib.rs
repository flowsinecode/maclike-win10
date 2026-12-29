//! Win32 system integration layer for `maclike-win10`.
//!
//! Provides safe wrappers over Windows 10 APIs for window inspection,
//! taskbar visibility control, and DWM/Acrylic blur effects.

pub mod actions;
pub mod blur;
pub mod taskbar;
pub mod window;

use thiserror::Error;

/// Errors returned by Win32 integration helpers.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("windows API error: {0}")]
    Win32(#[from] windows::core::Error),
    #[error("API symbol `{0}` was not found in user32.dll")]
    MissingSymbol(&'static str),
}

pub type Result<T> = std::result::Result<T, CoreError>;
