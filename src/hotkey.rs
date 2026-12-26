use crate::error::AppError;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use tauri::AppHandle;

pub const MOD_ALT_BIT: u32 = 0x0001;
pub const MOD_CONTROL_BIT: u32 = 0x0002;
pub const MOD_SHIFT_BIT: u32 = 0x0004;
pub const MOD_WIN_BIT: u32 = 0x0008;
pub const MOD_NOREPEAT_BIT: u32 = 0x4000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeySpec {
    pub modifiers: u32,
    pub vk: u32,
    pub normalized: String,
}

fn parse_primary_key(token: &str) -> Option<(u32, String)> {
    let upper = token.trim().to_ascii_uppercase();
    if upper.len() == 1 {
        let b = upper.as_bytes()[0];
        if b.is_ascii_uppercase() || b.is_ascii_digit() {
            return Some((u32::from(b), upper));
        }
        if b == b'`' || b == b'~' {
            return Some((0xC0, "`".to_string()));
        }
    }

    match upper.as_str() {
        "SPACE" | "SPACEBAR" => Some((0x20, "Space".to_string())),
        "TAB" => Some((0x09, "Tab".to_string())),
        "INSERT" | "INS" => Some((0x2D, "Insert".to_string())),
        "HOME" => Some((0x24, "Home".to_string())),
        "END" => Some((0x23, "End".to_string())),
        "PAGEUP" | "PGUP" => Some((0x21, "PageUp".to_string())),
        "PAGEDOWN" | "PGDN" => Some((0x22, "PageDown".to_string())),
        "BACKQUOTE" | "TILDE" => Some((0xC0, "`".to_string())),
        "F1" => Some((0x70, "F1".to_string())),
        "F2" => Some((0x71, "F2".to_string())),
        "F3" => Some((0x72, "F3".to_string())),
        "F4" => Some((0x73, "F4".to_string())),
        "F5" => Some((0x74, "F5".to_string())),
        "F6" => Some((0x75, "F6".to_string())),
        "F7" => Some((0x76, "F7".to_string())),
        "F8" => Some((0x77, "F8".to_string())),
        "F9" => Some((0x78, "F9".to_string())),
        "F10" => Some((0x79, "F10".to_string())),
        "F11" => Some((0x7A, "F11".to_string())),
        "F12" => Some((0x7B, "F12".to_string())),
        _ => None,
    }
}

pub fn parse_hotkey_combo(input: &str) -> Result<Option<HotkeySpec>, AppError> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return Ok(None);
    }

    let mut modifiers: u32 = 0;
    let mut primary: Option<(u32, String)> = None;

    for raw_part in trimmed.split('+') {
        let part = raw_part.trim();
        if part.is_empty() {
            continue;
        }
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers |= MOD_CONTROL_BIT,
            "alt" | "option" => modifiers |= MOD_ALT_BIT,
            "shift" => modifiers |= MOD_SHIFT_BIT,
            "win" | "super" | "meta" | "cmd" => modifiers |= MOD_WIN_BIT,
            _ => {
                if primary.is_some() {
                    return Err(AppError::HotkeyMultiplePrimaryKeys);
                }
                let parsed = parse_primary_key(part).ok_or_else(|| AppError::HotkeyUnsupportedKey {
                    key: part.to_string(),
                })?;
                primary = Some(parsed);
            }
        }
    }

    if modifiers == 0 {
        return Err(AppError::HotkeyMissingModifier);
    }

    let (vk, key_label) = primary.ok_or(AppError::HotkeyMissingPrimaryKey)?;

    let mut parts: Vec<&str> = Vec::with_capacity(5);
    if modifiers & MOD_CONTROL_BIT != 0 {
        parts.push("Ctrl");
    }
    if modifiers & MOD_ALT_BIT != 0 {
        parts.push("Alt");
    }
    if modifiers & MOD_SHIFT_BIT != 0 {
        parts.push("Shift");
    }
    if modifiers & MOD_WIN_BIT != 0 {
        parts.push("Win");
    }
    parts.push(&key_label);

    Ok(Some(HotkeySpec {
        modifiers,
        vk,
        normalized: parts.join("+"),
    }))
}

#[cfg(windows)]
struct ReconfigureRequest {
    spec: Option<HotkeySpec>,
    reply: mpsc::Sender<Result<(), AppError>>,
}

pub struct GlobalHotkeyManager {
    #[cfg(windows)]
    thread_id: u32,
    #[cfg(windows)]
    pending: Arc<Mutex<Option<ReconfigureRequest>>>,
}

impl GlobalHotkeyManager {
    #[cfg(windows)]
    pub fn start(app: AppHandle, initial_combo: &str) -> Self {
        use std::thread;
        use windows::Win32::Foundation::{HWND, WPARAM};
        use windows::Win32::System::Threading::GetCurrentThreadId;
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            GetMessageW, PeekMessageW, MSG, PM_NOREMOVE, WM_APP, WM_HOTKEY,
        };

        const HOTKEY_ID: i32 = 1;
        const WM_RECONFIGURE: u32 = WM_APP + 1;
        const WM_SET_SUSPENDED: u32 = WM_APP + 2;

        let pending: Arc<Mutex<Option<ReconfigureRequest>>> = Arc::new(Mutex::new(None));
        let pending_thread = pending.clone();
        let initial_spec = parse_hotkey_combo(initial_combo).ok().flatten();
        let (tid_tx, tid_rx) = mpsc::channel::<u32>();

        thread::spawn(move || unsafe {
            let tid = GetCurrentThreadId();
            let mut init_msg = MSG::default();
            let _ = PeekMessageW(&mut init_msg, HWND::default(), 0, 0, PM_NOREMOVE);

            let mut active_spec: Option<HotkeySpec> = None;
            let mut is_registered = false;
            let mut is_suspended = false;
            if let Some(spec) = initial_spec {
                if RegisterHotKey(
                    HWND::default(),
                    HOTKEY_ID,
                    HOT_KEY_MODIFIERS(spec.modifiers | MOD_NOREPEAT_BIT),
                    spec.vk,
                )
                .is_ok()
                {
                    active_spec = Some(spec);
                    is_registered = true;
                }
            }

            let _ = tid_tx.send(tid);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
                if msg.message == WM_HOTKEY && msg.wParam == WPARAM(HOTKEY_ID as usize) {
                    if !is_suspended {
                        toggle_hub_window(&app);
                    }
                } else if msg.message == WM_SET_SUSPENDED {
                    let suspend = msg.wParam.0 != 0;
                    if suspend {
                        is_suspended = true;
                        if is_registered {
                            let _ = UnregisterHotKey(HWND::default(), HOTKEY_ID);
                            is_registered = false;
                        }
                    } else {
                        is_suspended = false;
                        if !is_registered {
                            if let Some(ref spec) = active_spec {
                                if RegisterHotKey(
                                    HWND::default(),
                                    HOTKEY_ID,
                                    HOT_KEY_MODIFIERS(spec.modifiers | MOD_NOREPEAT_BIT),
                                    spec.vk,
                                )
                                .is_ok()
                                {
                                    is_registered = true;
                                }
                            }
                        }
                    }
                } else if msg.message == WM_RECONFIGURE {
                    let req_opt = pending_thread.lock().ok().and_then(|mut slot| slot.take());
                    if let Some(req) = req_opt {
                        is_suspended = false;
                        let prev_spec = active_spec.take();
                        if is_registered {
                            let _ = UnregisterHotKey(HWND::default(), HOTKEY_ID);
                            is_registered = false;
                        }
                        let res = match req.spec {
                            Some(spec) => match RegisterHotKey(
                                HWND::default(),
                                HOTKEY_ID,
                                HOT_KEY_MODIFIERS(spec.modifiers | MOD_NOREPEAT_BIT),
                                spec.vk,
                            ) {
                                Ok(()) => {
                                    active_spec = Some(spec);
                                    is_registered = true;
                                    Ok(())
                                }
                                Err(_) => {
                                    if let Some(prev) = prev_spec {
                                        if RegisterHotKey(
                                            HWND::default(),
                                            HOTKEY_ID,
                                            HOT_KEY_MODIFIERS(prev.modifiers | MOD_NOREPEAT_BIT),
                                            prev.vk,
                                        )
                                        .is_ok()
                                        {
                                            active_spec = Some(prev);
                                            is_registered = true;
                                        }
                                    }
                                    Err(AppError::HotkeyAlreadyInUse {
                                        combo: spec.normalized,
                                    })
                                }
                            },
                            None => Ok(()),
                        };
                        let _ = req.reply.send(res);
                    }
                }
            }
        });

        let thread_id = tid_rx.recv().unwrap_or(0);
        Self { thread_id, pending }
    }

    #[cfg(not(windows))]
    pub fn start(_app: AppHandle, _initial_combo: &str) -> Self {
        Self {}
    }

    #[cfg(windows)]
    pub fn update(&self, combo: &str) -> Result<String, AppError> {
        use std::time::Duration;
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};

        const WM_RECONFIGURE: u32 = WM_APP + 1;

        let parsed = parse_hotkey_combo(combo)?;
        let normalized = parsed
            .as_ref()
            .map(|s| s.normalized.clone())
            .unwrap_or_default();

        if self.thread_id == 0 {
            return Ok(normalized);
        }

        let (tx, rx) = mpsc::channel();
        {
            let mut slot = self.pending.lock().map_err(|_| AppError::HotkeyLockError)?;
            *slot = Some(ReconfigureRequest {
                spec: parsed,
                reply: tx,
            });
        }

        unsafe {
            PostThreadMessageW(self.thread_id, WM_RECONFIGURE, WPARAM(0), LPARAM(0)).map_err(
                |e| AppError::HotkeyUpdateFailed {
                    details: e.to_string(),
                },
            )?;
        }

        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(())) => Ok(normalized),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(AppError::HotkeyTimeout),
        }
    }

    #[cfg(not(windows))]
    pub fn update(&self, combo: &str) -> Result<String, AppError> {
        let parsed = parse_hotkey_combo(combo)?;
        Ok(parsed.map(|s| s.normalized).unwrap_or_default())
    }

    #[cfg(windows)]
    pub fn set_suspended(&self, suspended: bool) {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};

        const WM_SET_SUSPENDED: u32 = WM_APP + 2;

        if self.thread_id == 0 {
            return;
        }
        unsafe {
            let _ = PostThreadMessageW(
                self.thread_id,
                WM_SET_SUSPENDED,
                WPARAM(usize::from(suspended)),
                LPARAM(0),
            );
        }
    }

    #[cfg(not(windows))]
    pub fn set_suspended(&self, _suspended: bool) {}
}

#[cfg(windows)]
fn toggle_hub_window(app: &AppHandle) {
    use tauri::Manager;

    if let Some(window) = app.get_webview_window("main") {
        let is_visible = window.is_visible().unwrap_or(false);
        let is_minimized = window.is_minimized().unwrap_or(false);
        let is_focused = window.is_focused().unwrap_or(false);

        if is_visible && !is_minimized && is_focused {
            let hide_to_tray = app
                .try_state::<crate::commands::State>()
                .and_then(|s| s.config.try_lock().ok().map(|c| c.minimize_to_tray))
                .unwrap_or(true);
            if hide_to_tray {
                crate::tray::hide_main_window(app);
            } else {
                let _ = window.minimize();
            }
        } else {
            crate::tray::show_main_window(app);
        }
    } else {
        crate::tray::show_main_window(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_valid_hotkeys() {
        let spec = parse_hotkey_combo("ctrl+alt+h").unwrap().unwrap();
        assert_eq!(spec.normalized, "Ctrl+Alt+H");
        assert_eq!(spec.modifiers, MOD_CONTROL_BIT | MOD_ALT_BIT);
        assert_eq!(spec.vk, u32::from(b'H'));

        let spec2 = parse_hotkey_combo("Shift + Ctrl + Space").unwrap().unwrap();
        assert_eq!(spec2.normalized, "Ctrl+Shift+Space");
        assert_eq!(spec2.modifiers, MOD_CONTROL_BIT | MOD_SHIFT_BIT);
        assert_eq!(spec2.vk, 0x20);

        let spec3 = parse_hotkey_combo("Alt+F12").unwrap().unwrap();
        assert_eq!(spec3.normalized, "Alt+F12");
        assert_eq!(spec3.vk, 0x7B);

        let expected_keys: &[(&str, &str, u32)] = &[
            ("Ctrl+0", "Ctrl+0", u32::from(b'0')),
            ("Ctrl+9", "Ctrl+9", u32::from(b'9')),
            ("Ctrl+`", "Ctrl+`", 0xC0),
            ("Ctrl+Backquote", "Ctrl+`", 0xC0),
            ("Ctrl+Tab", "Ctrl+Tab", 0x09),
            ("Ctrl+Insert", "Ctrl+Insert", 0x2D),
            ("Ctrl+Home", "Ctrl+Home", 0x24),
            ("Ctrl+End", "Ctrl+End", 0x23),
            ("Ctrl+PageUp", "Ctrl+PageUp", 0x21),
            ("Ctrl+PageDown", "Ctrl+PageDown", 0x22),
            ("Alt+F1", "Alt+F1", 0x70),
        ];
        for (input, norm, vk) in expected_keys {
            let parsed = parse_hotkey_combo(input).unwrap().unwrap();
            assert_eq!(parsed.normalized, *norm);
            assert_eq!(parsed.vk, *vk);
        }
    }

    #[test]
    fn test_parse_disabled_and_invalid_hotkeys() {
        assert!(parse_hotkey_combo("").unwrap().is_none());
        assert!(parse_hotkey_combo("none").unwrap().is_none());
        assert!(parse_hotkey_combo("H").is_err());
        assert!(parse_hotkey_combo("Ctrl+Alt").is_err());
        assert!(parse_hotkey_combo("Ctrl+A+B").is_err());
        assert!(parse_hotkey_combo("Ctrl+UnknownKey").is_err());
    }
}
