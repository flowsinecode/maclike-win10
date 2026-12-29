//! System shell shortcuts and Windows quick actions.

use std::mem::size_of;

use windows::core::{w, PCWSTR};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_D, VK_LWIN, VK_S, VK_TAB,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::Result;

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

/// Launches Windows Settings (`ms-settings:`).
pub fn open_windows_settings() {
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            w!("ms-settings:"),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Launches Windows Task Manager (`taskmgr.exe`).
pub fn open_task_manager() {
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            w!("taskmgr.exe"),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Locks the Windows workstation.
pub fn lock_screen() -> Result<()> {
    unsafe { LockWorkStation()? };
    Ok(())
}
