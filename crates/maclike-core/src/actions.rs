//! System shell shortcuts and Windows quick actions.

use std::ffi::OsStr;
use std::fs;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use windows::core::{w, PCWSTR};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::{
    ExitWindowsEx, LockWorkStation, EWX_LOGOFF, SHTDN_REASON_MAJOR_OTHER,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_D, VK_LWIN, VK_S, VK_TAB,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::Result;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Entry from Windows Recent Items (`%APPDATA%\Microsoft\Windows\Recent`).
#[derive(Debug, Clone)]
pub struct RecentItem {
    pub name: String,
    pub path: PathBuf,
}

fn key_input(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

fn send_win_chord(extra: Option<VIRTUAL_KEY>) {
    unsafe {
        if let Some(vk) = extra {
            let inputs = [
                key_input(VK_LWIN, KEYBD_EVENT_FLAGS(0)),
                key_input(vk, KEYBD_EVENT_FLAGS(0)),
                key_input(vk, KEYEVENTF_KEYUP),
                key_input(VK_LWIN, KEYEVENTF_KEYUP),
            ];
            let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
        } else {
            let inputs = [
                key_input(VK_LWIN, KEYBD_EVENT_FLAGS(0)),
                key_input(VK_LWIN, KEYEVENTF_KEYUP),
            ];
            let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
        }
    }
}

/// Opens the Windows Start Menu (`Win`).
pub fn open_start_menu() {
    send_win_chord(None);
}

/// Opens Windows Search (`Win + S`).
pub fn open_search() {
    send_win_chord(Some(VK_S));
}

/// Opens Windows Task View (`Win + Tab`).
pub fn open_task_view() {
    send_win_chord(Some(VK_TAB));
}

/// Toggles Show Desktop (`Win + D`).
pub fn show_desktop() {
    send_win_chord(Some(VK_D));
}

fn to_wide_null(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn shell_open(target: PCWSTR) {
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            target,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Opens "About Windows" by running `winver` via cmd.
pub fn open_about_windows() {
    let _ = Command::new("cmd")
        .args(["/C", "start", "", "winver"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// Launches Windows Settings (`ms-settings:`).
pub fn open_windows_settings() {
    shell_open(w!("ms-settings:"));
}

/// Launches Microsoft Store (`ms-windows-store:`).
pub fn open_microsoft_store() {
    shell_open(w!("ms-windows-store:"));
}

/// Opens the Windows Recent Items folder (`shell:Recent`).
pub fn open_recent_folder() {
    shell_open(w!("shell:Recent"));
}

/// Opens a file or shortcut path using the Windows shell.
pub fn open_path(path: &Path) {
    let wide = to_wide_null(path.as_os_str());
    shell_open(PCWSTR(wide.as_ptr()));
}

/// Lists the most recently modified `.lnk` shortcuts from `%APPDATA%\Microsoft\Windows\Recent`.
pub fn list_recent_items(limit: usize) -> Vec<RecentItem> {
    let Some(appdata) = std::env::var_os("APPDATA") else {
        return Vec::new();
    };
    let recent_dir = PathBuf::from(appdata).join(r"Microsoft\Windows\Recent");
    let Ok(entries) = fs::read_dir(recent_dir) else {
        return Vec::new();
    };

    let mut items: Vec<(SystemTime, RecentItem)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let is_lnk = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
            if !is_lnk {
                return None;
            }
            let meta = entry.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let name = path.file_stem()?.to_string_lossy().into_owned();
            if name.is_empty() {
                return None;
            }
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            Some((modified, RecentItem { name, path }))
        })
        .collect();

    items.sort_by(|a, b| b.0.cmp(&a.0));
    items.into_iter().take(limit).map(|(_, item)| item).collect()
}

/// Launches Windows Task Manager (`taskmgr.exe`).
pub fn open_task_manager() {
    shell_open(w!("taskmgr.exe"));
}

/// Puts the computer to sleep.
pub fn sleep() {
    unsafe {
        let _ = SetSuspendState(0, 0, 0);
    }
}

/// Restarts the computer immediately.
pub fn restart() {
    let _ = Command::new("shutdown")
        .args(["/r", "/t", "0"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// Shuts down the computer immediately.
pub fn shut_down() {
    let _ = Command::new("shutdown")
        .args(["/s", "/t", "0"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// Locks the Windows workstation.
pub fn lock_screen() -> Result<()> {
    unsafe { LockWorkStation()? };
    Ok(())
}

/// Logs out the current Windows user session.
pub fn log_out() -> Result<()> {
    unsafe { ExitWindowsEx(EWX_LOGOFF, SHTDN_REASON_MAJOR_OTHER)? };
    Ok(())
}

/// Returns the current Windows username for display.
pub fn current_username() -> String {
    std::env::var("USERNAME").unwrap_or_else(|_| "User".to_string())
}
