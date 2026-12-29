//! Active window inspection, local clock, AppBar work-area reservation,
//! fullscreen detection, and Win32 overlay pinning helpers.

use std::ffi::{c_void, OsString};
use std::mem::size_of;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;

use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, SHQueryUserNotificationState, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE,
    ABM_SETPOS, APPBARDATA, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST, SM_CXSCREEN, SWP_FRAMECHANGED, SWP_NOACTIVATE, SW_HIDE,
    SW_SHOWNA, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_THICKFRAME,
};

/// Metadata about a Windows desktop window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub process_name: String,
    pub class_name: String,
    pub pid: u32,
}

/// Physical pixel bounds of a monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl MonitorRect {
    pub fn width(self) -> i32 {
        (self.right - self.left).max(1)
    }

    pub fn height(self) -> i32 {
        (self.bottom - self.top).max(1)
    }
}

/// Returns the primary display width in physical pixels (when DPI-aware) or logical fallback.
pub fn primary_screen_width() -> i32 {
    unsafe { GetSystemMetrics(SM_CXSCREEN) }
}

/// Returns the exact physical monitor rectangle for `hwnd_raw` (falling back to primary monitor).
pub fn monitor_rect_for_window(hwnd_raw: isize) -> MonitorRect {
    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            MonitorRect {
                left: info.rcMonitor.left,
                top: info.rcMonitor.top,
                right: info.rcMonitor.right,
                bottom: info.rcMonitor.bottom,
            }
        } else {
            MonitorRect {
                left: 0,
                top: 0,
                right: primary_screen_width().max(800),
                bottom: 1080,
            }
        }
    }
}

/// Configures a top-bar `HWND` as a non-activating, taskbar-hidden, locked topmost overlay.
pub fn configure_overlay_bar(hwnd_raw: isize, mon: MonitorRect, height_px: i32) {
    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe {
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_ex_style = (ex_style & !(WS_EX_APPWINDOW.0 as isize))
            | (WS_EX_TOOLWINDOW.0 as isize)
            | (WS_EX_NOACTIVATE.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex_style);

        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let new_style = style & !(WS_CAPTION.0 as isize) & !(WS_THICKFRAME.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);

        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            mon.left,
            mon.top,
            mon.width(),
            height_px,
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// Ensures a top-bar `HWND` stays pinned at `(mon.left, mon.top)` with full monitor width.
pub fn pin_top_bar(hwnd_raw: isize, mon: MonitorRect, height_px: i32) {
    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            mon.left,
            mon.top,
            mon.width(),
            height_px,
            SWP_NOACTIVATE,
        );
    }
}

/// Returns the current window bounds `(left, top, width, height)` in physical pixels.
pub fn window_rect_px(hwnd_raw: isize) -> Option<(i32, i32, i32, i32)> {
    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe {
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).ok()?;
        Some((
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
        ))
    }
}

/// Shows or hides the overlay bar without stealing focus.
pub fn set_overlay_visible(hwnd_raw: isize, visible: bool, mon: MonitorRect, height_px: i32) {
    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe {
        if visible {
            let _ = ShowWindow(hwnd, SW_SHOWNA);
            pin_top_bar(hwnd_raw, mon, height_px);
        } else {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
}

/// Registers a top-edge Windows AppBar so maximized windows and desktop icons stay below the bar.
pub fn register_top_appbar(hwnd_raw: isize, mon: MonitorRect, height_px: i32) -> bool {
    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe {
        let mut abd = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uEdge: ABE_TOP,
            rc: RECT {
                left: mon.left,
                top: mon.top,
                right: mon.right,
                bottom: mon.top + height_px,
            },
            ..Default::default()
        };

        if SHAppBarMessage(ABM_NEW, &mut abd) == 0 {
            return false;
        }

        SHAppBarMessage(ABM_QUERYPOS, &mut abd);
        abd.rc.bottom = abd.rc.top + height_px;
        SHAppBarMessage(ABM_SETPOS, &mut abd);

        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            abd.rc.left,
            abd.rc.top,
            abd.rc.right - abd.rc.left,
            abd.rc.bottom - abd.rc.top,
            SWP_NOACTIVATE,
        );
        true
    }
}

/// Unregisters the Windows AppBar reservation and restores normal desktop work area.
pub fn unregister_appbar(hwnd_raw: isize) {
    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe {
        let mut abd = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            ..Default::default()
        };
        SHAppBarMessage(ABM_REMOVE, &mut abd);
    }
}

/// Returns `true` when a third-party app/game/video is occupying the full monitor.
pub fn is_fullscreen_active(self_hwnd_raw: isize) -> bool {
    unsafe {
        if let Ok(state) = SHQueryUserNotificationState() {
            if state == QUNS_BUSY
                || state == QUNS_RUNNING_D3D_FULL_SCREEN
                || state == QUNS_PRESENTATION_MODE
            {
                return true;
            }
        }

        let fg = GetForegroundWindow();
        if fg.is_invalid() || fg.0.is_null() || fg.0 as isize == self_hwnd_raw {
            return false;
        }

        let class_name = read_class_name(fg);
        if matches!(
            class_name.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return false;
        }

        let mut fg_rect = RECT::default();
        if GetWindowRect(fg, &mut fg_rect).is_err() {
            return false;
        }

        let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(fg_mon, &mut info).as_bool() {
            return false;
        }

        let mon = info.rcMonitor;
        fg_rect.left <= mon.left
            && fg_rect.top <= mon.top
            && fg_rect.right >= mon.right
            && fg_rect.bottom >= mon.bottom
    }
}

/// Formats the system local date & time like macOS's menu bar (`Tue 29 Dec  22:06`).
pub fn format_local_datetime() -> String {
    let st = unsafe { GetLocalTime() };
    let weekday = match st.wDayOfWeek {
        0 => "Sun",
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        6 => "Sat",
        _ => "",
    };
    let month = match st.wMonth {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "",
    };
    format!(
        "{weekday} {} {month}  {:02}:{:02}",
        st.wDay, st.wHour, st.wMinute
    )
}

/// Returns metadata for the currently focused foreground window, if available.
pub fn active_window() -> Option<WindowInfo> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() || hwnd.0.is_null() {
            return None;
        }

        let title = read_window_title(hwnd);
        let class_name = read_class_name(hwnd);
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));

        let process_name = read_process_name(pid).unwrap_or_else(|| "Finder".to_string());

        Some(WindowInfo {
            hwnd: hwnd.0 as isize,
            title,
            process_name,
            class_name,
            pid,
        })
    }
}

unsafe fn read_window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let len = GetWindowTextW(hwnd, &mut buf);
    if len > 0 {
        String::from_utf16_lossy(&buf[..len as usize])
    } else {
        String::new()
    }
}

unsafe fn read_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = GetClassNameW(hwnd, &mut buf);
    if len > 0 {
        String::from_utf16_lossy(&buf[..len as usize])
    } else {
        String::new()
    }
}

unsafe fn read_process_name(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }

    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let mut buf = [0u16; 1024];
    let mut size = buf.len() as u32;

    let query_result = QueryFullProcessImageNameW(
        handle,
        PROCESS_NAME_FORMAT(0),
        PWSTR(buf.as_mut_ptr()),
        &mut size,
    );
    let _ = CloseHandle(handle);

    query_result.ok()?;

    let full_path = OsString::from_wide(&buf[..size as usize])
        .to_string_lossy()
        .into_owned();

    Path::new(&full_path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
}
