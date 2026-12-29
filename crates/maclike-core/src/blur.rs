//! Windows 10 Acrylic / BlurBehind effect via `SetWindowCompositionAttribute`.

use std::ffi::c_void;
use std::mem::size_of;

use windows::core::{s, w, BOOL};
use windows::Win32::Foundation::{FreeLibrary, HWND};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use crate::{CoreError, Result};

/// Blur style supported by Windows 10 composition attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum AccentState {
    Disabled = 0,
    EnableBlurBehind = 3,
    EnableAcrylicBlurBehind = 4,
}

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attribute: u32,
    data: *mut c_void,
    size_of_data: usize,
}

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;

const WCA_ACCENT_POLICY: u32 = 19;

/// Applies a Windows 10 blur or acrylic tint (`AABBGGRR`) to an `HWND`.
pub fn apply_window_blur(hwnd_raw: isize, state: AccentState, abgr_tint: u32) -> Result<()> {
    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe {
        let user32 = LoadLibraryW(w!("user32.dll"))?;
        let proc = GetProcAddress(user32, s!("SetWindowCompositionAttribute"));

        let Some(addr) = proc else {
            let _ = FreeLibrary(user32);
            return Err(CoreError::MissingSymbol("SetWindowCompositionAttribute"));
        };

        let set_attr: SetWindowCompositionAttributeFn = std::mem::transmute(addr);
        let mut policy = AccentPolicy {
            accent_state: state as u32,
            accent_flags: 2,
            gradient_color: abgr_tint,
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attribute: WCA_ACCENT_POLICY,
            data: &mut policy as *mut _ as *mut c_void,
            size_of_data: size_of::<AccentPolicy>(),
        };

        let _ = set_attr(hwnd, &mut data);
        let _ = FreeLibrary(user32);
    }
    Ok(())
}
