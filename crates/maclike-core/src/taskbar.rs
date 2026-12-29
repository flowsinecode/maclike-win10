//! Windows 10 taskbar visibility helpers (primary and secondary displays).

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, ShowWindow, SW_HIDE, SW_SHOW,
};

use crate::Result;

/// Shows or hides all Windows taskbar windows (`Shell_TrayWnd` and `Shell_SecondaryTrayWnd`).
pub fn set_taskbar_visible(visible: bool) -> Result<()> {
    let mut hwnds: Vec<HWND> = Vec::new();
    unsafe {
        let ptr = &mut hwnds as *mut Vec<HWND> as isize;
        EnumWindows(Some(collect_taskbar_hwnd), LPARAM(ptr))?;

        let cmd = if visible { SW_SHOW } else { SW_HIDE };
        for hwnd in hwnds {
            let _ = ShowWindow(hwnd, cmd);
        }
    }
    Ok(())
}

unsafe extern "system" fn collect_taskbar_hwnd(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let mut class_buf = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut class_buf);
    if len > 0 {
        let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
        if class_name == "Shell_TrayWnd" || class_name == "Shell_SecondaryTrayWnd" {
            let list = &mut *(lparam.0 as *mut Vec<HWND>);
            list.push(hwnd);
        }
    }
    BOOL::from(true)
}
