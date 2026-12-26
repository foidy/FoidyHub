#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_manager;
mod cleanup;
mod commands;
mod config;
mod error;
mod github;
mod hotkey;
mod process;
mod suspend;
mod tray;
mod updater;

use app_manager::AppManager;
use commands::*;
use config::load_config;
use hotkey::GlobalHotkeyManager;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use suspend::WebViewSuspendController;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::Mutex;
use tray::{
    build_tray_menu, handle_tray_menu_event, hide_main_window, show_main_window,
    spawn_hidden_tray_sync_loop, update_tray_menu, TrayAppEntry, TRAY_ID,
};

pub static ALLOW_APP_EXIT: AtomicBool = AtomicBool::new(false);
static MAIN_WINDOW_CREATING: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy)]
pub struct SavedWindowBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub maximized: bool,
}

#[cfg(windows)]
pub fn is_windows_11() -> bool {
    #[repr(C)]
    struct OsVersionInfoExW {
        dw_os_version_info_size: u32,
        dw_major_version: u32,
        dw_minor_version: u32,
        dw_build_number: u32,
        dw_platform_id: u32,
        sz_csd_version: [u16; 128],
        w_service_pack_major: u16,
        w_service_pack_minor: u16,
        w_suite_mask: u16,
        w_product_type: u8,
        w_reserved: u8,
    }

    extern "system" {
        fn RtlGetVersion(info: *mut OsVersionInfoExW) -> u32;
    }

    unsafe {
        let mut info = std::mem::zeroed::<OsVersionInfoExW>();
        info.dw_os_version_info_size = std::mem::size_of::<OsVersionInfoExW>() as u32;
        if RtlGetVersion(&mut info) == 0 {
            return info.dw_build_number >= 22000;
        }
    }
    false
}

#[cfg(windows)]
fn is_windows_system_dark_mode() -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
        REG_VALUE_TYPE,
    };

    let subkey: Vec<u16> = OsStr::new(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let val_name: Vec<u16> = OsStr::new("AppsUseLightTheme")
        .encode_wide()
        .chain(Some(0))
        .collect();

    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return true;
        }

        let mut val_type = REG_VALUE_TYPE(0);
        let mut data: u32 = 0;
        let mut data_len = std::mem::size_of::<u32>() as u32;
        let status = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            Some(&mut val_type),
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut data_len),
        );
        let _ = RegCloseKey(hkey);

        if status.is_ok() && val_type == REG_DWORD {
            return data == 0;
        }
    }
    true
}

#[cfg(not(windows))]
fn is_windows_system_dark_mode() -> bool {
    true
}

fn resolve_initial_is_dark(theme_mode: &str, system_is_dark: bool) -> bool {
    match theme_mode.trim().to_ascii_lowercase().as_str() {
        "light" => false,
        "system" => system_is_dark,
        _ => true,
    }
}

pub(crate) fn initial_webview_bg_rgb(theme: &str, is_dark: bool) -> (u8, u8, u8) {
    let normalized = config::normalize_theme(theme);
    match (normalized.as_str(), is_dark) {
        ("oled", true) => (0, 0, 0),
        ("purple", true) => (23, 23, 28),
        (_, true) => (25, 25, 25),
        ("purple", false) => (249, 248, 252),
        (_, false) => (255, 255, 255),
    }
}

#[cfg(windows)]
pub fn apply_window_effects(window: &tauri::WebviewWindow, is_dark: bool, high_contrast: bool) {
    if let Ok(hwnd_raw) = window.hwnd() {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};

        let hwnd = HWND(hwnd_raw.0 as _);
        let dark: i32 = if is_dark { 1 } else { 0 };

        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(20),
                &dark as *const _ as _,
                std::mem::size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(19),
                &dark as *const _ as _,
                std::mem::size_of::<i32>() as u32,
            );
        }

        if is_windows_11() {
            let round: u32 = 2;
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(33),
                    &round as *const _ as _,
                    std::mem::size_of::<u32>() as u32,
                );
            }

            let border_color: u32 = match (is_dark, high_contrast) {
                (true, true) => 0x00A0_A0A0,
                (false, true) => 0x0033_3333,
                (true, false) => 0x0033_3333,
                (false, false) => 0x00D0_D0D0,
            };
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(34),
                    &border_color as *const _ as _,
                    std::mem::size_of::<u32>() as u32,
                );
            }
        }
    }
}

#[cfg(not(windows))]
pub fn apply_window_effects(_window: &tauri::WebviewWindow, _is_dark: bool, _high_contrast: bool) {}

#[cfg(windows)]
pub fn apply_native_window_icon(window: &tauri::WebviewWindow) {
    if let Ok(hwnd_raw) = window.hwnd() {
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetSystemMetrics, LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON,
            LR_SHARED, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, WM_SETICON,
        };

        const APP_ICON_RESOURCE_ID: u16 = 32512;
        let hwnd = HWND(hwnd_raw.0 as _);
        let res_id = PCWSTR(APP_ICON_RESOURCE_ID as usize as *const u16);

        unsafe {
            let Ok(module) = GetModuleHandleW(None) else {
                return;
            };
            let hinst: HINSTANCE = module.into();

            let sm_w = match GetSystemMetrics(SM_CXSMICON) {
                n if n > 0 => n,
                _ => 16,
            };
            let sm_h = match GetSystemMetrics(SM_CYSMICON) {
                n if n > 0 => n,
                _ => 16,
            };
            let big_w = match GetSystemMetrics(SM_CXICON) {
                n if n > 0 => n,
                _ => 32,
            };
            let big_h = match GetSystemMetrics(SM_CYICON) {
                n if n > 0 => n,
                _ => 32,
            };

            if let Ok(hicon_sm) = LoadImageW(hinst, res_id, IMAGE_ICON, sm_w, sm_h, LR_SHARED) {
                let _ = SendMessageW(
                    hwnd,
                    WM_SETICON,
                    WPARAM(ICON_SMALL as usize),
                    LPARAM(hicon_sm.0 as isize),
                );
            }
            if let Ok(hicon_big) = LoadImageW(hinst, res_id, IMAGE_ICON, big_w, big_h, LR_SHARED) {
                let _ = SendMessageW(
                    hwnd,
                    WM_SETICON,
                    WPARAM(ICON_BIG as usize),
                    LPARAM(hicon_big.0 as isize),
                );
            }
        }
    }
}

#[cfg(windows)]
static SINGLE_INSTANCE_MUTEX: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(windows)]
pub fn hold_installer_mutex() {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::Ordering;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::CreateMutexW;

    if SINGLE_INSTANCE_MUTEX.load(Ordering::Acquire) != 0 {
        return;
    }

    let name: Vec<u16> = OsStr::new("FoidyHub_Rust_SingleInstance")
        .encode_wide()
        .chain(Some(0))
        .collect();
    unsafe {
        if let Ok(handle) = CreateMutexW(None, true, PCWSTR(name.as_ptr())) {
            let raw = handle.0 as usize;
            if raw != 0
                && SINGLE_INSTANCE_MUTEX
                    .compare_exchange(0, raw, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
            {
                let _ = CloseHandle(handle);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn hold_installer_mutex() {}

#[cfg(windows)]
pub fn release_single_instance_mutex() {
    use std::sync::atomic::Ordering;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Threading::ReleaseMutex;

    let raw = SINGLE_INSTANCE_MUTEX.swap(0, Ordering::AcqRel);
    if raw != 0 {
        let handle = HANDLE(raw as *mut std::ffi::c_void);
        unsafe {
            let _ = ReleaseMutex(handle);
            let _ = CloseHandle(handle);
        }
    }
}

#[cfg(not(windows))]
pub fn release_single_instance_mutex() {}

fn is_foidyhub_deep_link(arg: &str) -> bool {
    const PREFIX: &str = "foidyhub://";
    arg.len() >= PREFIX.len()
        && arg
            .get(..PREFIX.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(PREFIX))
}

#[cfg(windows)]
fn configure_webview2_environment() {
    if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
        std::env::set_var(
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            concat!(
                "--disable-webgl ",
                "--disable-webgl2 ",
                "--renderer-process-limit=1 ",
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,",
                "Translate,OptimizationHints,MediaRouter,InterestFeedContentSuggestions,",
                "AutofillServerCommunication,HeavyAdIntervention ",
                "--disable-background-networking ",
                "--disable-component-update ",
                "--disable-extensions ",
                "--disable-sync ",
                "--disable-default-apps ",
                "--disable-spell-checking ",
                "--disable-speech-api ",
                "--no-pings ",
                "--disable-breakpad ",
                "--disk-cache-size=1048576 ",
                "--media-cache-size=1048576 ",
                "--js-flags=\"--max-old-space-size=32 --optimize-for-size\""
            ),
        );
    }
}

#[cfg(not(windows))]
fn configure_webview2_environment() {}

#[cfg(target_os = "windows")]
pub fn update_webview_bg_color(window: &tauri::WebviewWindow, bg_r: u8, bg_g: u8, bg_b: u8) {
    let _ = window.with_webview(move |wv| {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2Controller2, COREWEBVIEW2_COLOR,
        };
        use windows_core::Interface;

        unsafe {
            let controller = wv.controller();
            if let Ok(c2) = controller.cast::<ICoreWebView2Controller2>() {
                let _ = c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                    A: 255,
                    R: bg_r,
                    G: bg_g,
                    B: bg_b,
                });
            }
        }
    });
}

#[cfg(not(target_os = "windows"))]
pub fn update_webview_bg_color(_window: &tauri::WebviewWindow, _bg_r: u8, _bg_g: u8, _bg_b: u8) {}

#[cfg(target_os = "windows")]
fn harden_webview(window: &tauri::WebviewWindow, bg_r: u8, bg_g: u8, bg_b: u8) {
    let _ = window.with_webview(move |wv| {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2Controller2, ICoreWebView2Settings3, ICoreWebView2Settings6,
            ICoreWebView2_19, COREWEBVIEW2_COLOR, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        };
        use windows_core::Interface;

        unsafe {
            let controller = wv.controller();
            if let Ok(c2) = controller.cast::<ICoreWebView2Controller2>() {
                let _ = c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                    A: 255,
                    R: bg_r,
                    G: bg_g,
                    B: bg_b,
                });
            }
            if let Ok(core) = controller.CoreWebView2() {
                if let Ok(core19) = core.cast::<ICoreWebView2_19>() {
                    let _ =
                        core19.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
                }
                if let Ok(settings) = core.Settings() {
                    let _ = settings.SetAreDefaultContextMenusEnabled(false);
                    #[cfg(not(debug_assertions))]
                    let _ = settings.SetAreDevToolsEnabled(false);
                    let _ = settings.SetIsStatusBarEnabled(false);
                    let _ = settings.SetIsZoomControlEnabled(false);
                    if let Ok(settings3) = settings.cast::<ICoreWebView2Settings3>() {
                        let _ = settings3.SetAreBrowserAcceleratorKeysEnabled(false);
                    }
                    if let Ok(settings6) = settings.cast::<ICoreWebView2Settings6>() {
                        let _ = settings6.SetIsSwipeNavigationEnabled(false);
                    }
                }
            }
        }
    });
}

#[cfg(not(target_os = "windows"))]
fn harden_webview(_window: &tauri::WebviewWindow, _bg_r: u8, _bg_g: u8, _bg_b: u8) {}

pub fn capture_main_window_bounds(app: &AppHandle, window: &tauri::WebviewWindow) {
    let Some(st) = app.try_state::<State>() else {
        return;
    };
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    let maximized = window.is_maximized().unwrap_or(false);
    let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
    if let Ok(mut guard) = st.saved_window_bounds.lock() {
        if maximized {
            if let Some(prev) = guard.as_mut() {
                prev.maximized = true;
            } else {
                *guard = Some(SavedWindowBounds {
                    x: 0.0,
                    y: 0.0,
                    width: 1150.0,
                    height: 780.0,
                    maximized: true,
                });
            }
            return;
        }
        if let (Ok(pos), Ok(size)) = (window.outer_position(), window.inner_size()) {
            let lx = (pos.x as f64) / scale;
            let ly = (pos.y as f64) / scale;
            let lw = (size.width as f64) / scale;
            let lh = (size.height as f64) / scale;
            if lw >= 880.0 && lh >= 590.0 && lx > -10_000.0 && ly > -10_000.0 {
                *guard = Some(SavedWindowBounds {
                    x: lx,
                    y: ly,
                    width: lw,
                    height: lh,
                    maximized: false,
                });
            }
        }
    };
}

pub fn create_main_window(app: &AppHandle) {
    if app.get_webview_window("main").is_some() {
        return;
    }
    if MAIN_WINDOW_CREATING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    struct CreatingGuard;
    impl Drop for CreatingGuard {
        fn drop(&mut self) {
            MAIN_WINDOW_CREATING.store(false, Ordering::SeqCst);
        }
    }
    let _guard = CreatingGuard;

    let (is_dark, high_contrast, theme_preset, saved_bounds) = app
        .try_state::<State>()
        .map(|st| {
            (
                st.ui_theme_dark.load(Ordering::Acquire),
                st.ui_theme_hc.load(Ordering::Acquire),
                st.ui_theme_preset
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_else(|_| "monochrome".to_string()),
                st.saved_window_bounds.lock().ok().and_then(|g| *g),
            )
        })
        .unwrap_or((true, false, "monochrome".to_string(), None));

    let (bg_r, bg_g, bg_b) = initial_webview_bg_rgb(&theme_preset, is_dark);

    let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("FoidyHub")
        .min_inner_size(900.0, 600.0)
        .resizable(true)
        .maximizable(true)
        .decorations(false)
        .transparent(false)
        .shadow(true)
        .visible(false)
        .background_color(Color(bg_r, bg_g, bg_b, 255))
        .on_navigation(|url| {
            let scheme = url.scheme();
            let host = url.host_str().unwrap_or("");
            scheme == "tauri"
                || (matches!(scheme, "http" | "https") && host.eq_ignore_ascii_case("tauri.localhost"))
        });

    if let Some(b) = saved_bounds {
        let w = b.width.max(900.0);
        let h = b.height.max(600.0);
        builder = builder.inner_size(w, h);
        if b.maximized && b.x == 0.0 && b.y == 0.0 {
            builder = builder.center();
        } else {
            builder = builder.position(b.x, b.y);
        }
    } else {
        builder = builder.inner_size(1150.0, 780.0).center();
    }

    if let Ok(window) = builder.build() {
        apply_window_effects(&window, is_dark, high_contrast);
        apply_native_window_icon(&window);
        harden_webview(&window, bg_r, bg_g, bg_b);

        let app_handle_fallback = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(tokio::time::Duration::from_millis(650)).await;
            let start_min = app_handle_fallback
                .try_state::<State>()
                .is_some_and(|s| s.start_minimized.load(Ordering::Acquire));
            if start_min {
                return;
            }
            let already_visible = app_handle_fallback
                .get_webview_window("main")
                .is_some_and(|w| w.is_visible().unwrap_or(false));
            if !already_visible && app_handle_fallback.get_webview_window("main").is_some() {
                show_main_window(&app_handle_fallback);
            }
        });
    }
}

fn spawn_headless_autostart_apps(app: AppHandle, autostart_ids: Vec<String>) {
    if autostart_ids.is_empty() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let Some(state) = app.try_state::<State>() else {
            return;
        };
        if state.autostart_apps_launched.swap(true, Ordering::AcqRel) {
            return;
        }
        let (fav_set, auto_set, lang) = {
            let cfg = state.config.lock().await;
            (
                cfg.favorites
                    .iter()
                    .cloned()
                    .collect::<std::collections::HashSet<String>>(),
                cfg.autostart_apps
                    .iter()
                    .cloned()
                    .collect::<std::collections::HashSet<String>>(),
                cfg.language.clone(),
            )
        };
        let mgr = state.app_manager.clone();
        let cached =
            tokio::task::spawn_blocking(move || mgr.load_cached_apps(&fav_set, &auto_set))
                .await
                .unwrap_or_default();

        let targets: Vec<_> = cached
            .into_iter()
            .filter(|a| {
                autostart_ids.contains(&a.id)
                    && a.is_installed
                    && !a.is_corrupted
                    && a.hub_compatible
                    && !a.is_running
            })
            .collect();

        let mut any_launched = false;
        for target in targets {
            let mgr_launch = state.app_manager.clone();
            let id = target.id.clone();
            let req_admin = target.requires_admin;
            let res = tokio::task::spawn_blocking(move || {
                let resolved = mgr_launch.resolve_installed_app_by_id(&id)?;
                if !crate::app_manager::check_exe_health(&resolved.exe_path) {
                    return None;
                }
                if !resolved.exe_name.is_empty()
                    && crate::process::is_exe_running_at(&resolved.exe_name, Some(&resolved.exe_path))
                {
                    return None;
                }
                let spawned = mgr_launch.launch(&id, req_admin).ok()?;
                Some((id, resolved.exe_name, resolved.exe_path, spawned))
            })
            .await
            .ok()
            .flatten();

            if let Some((id, exe_name, exe_path, spawned)) = res {
                any_launched = true;
                crate::commands::spawn_process_exit_watcher(
                    app.clone(),
                    id.clone(),
                    exe_name,
                    exe_path,
                    spawned,
                );
                let mut guard = state.tray_apps.lock().await;
                if let Some(item) = guard.iter_mut().find(|a| a.id == id) {
                    item.is_running = true;
                }
            }
        }

        if any_launched {
            let snapshot = state.tray_apps.lock().await.clone();
            let _ = update_tray_menu(&app, &snapshot, &lang);
        }
    });
}

#[tokio::main]
async fn main() {
    configure_webview2_environment();

    let initial_deep_link = std::env::args().find(|arg| is_foidyhub_deep_link(arg));
    let is_deep_link_launch = initial_deep_link.is_some();
    let is_updated_arg = std::env::args().any(|arg| arg == "--updated");
    let is_minimized_arg = !is_deep_link_launch
        && !is_updated_arg
        && std::env::args().any(|arg| arg == "--minimized" || arg == "--silent" || arg == "--tray");

    let initial_config = load_config();
    let initial_is_dark =
        resolve_initial_is_dark(&initial_config.theme_mode, is_windows_system_dark_mode());

    #[cfg(windows)]
    let _ = config::set_autostart(initial_config.autostart);

    let app_manager = Arc::new(AppManager::new());

    let fav_set: std::collections::HashSet<String> =
        initial_config.favorites.iter().cloned().collect();
    let auto_set: std::collections::HashSet<String> =
        initial_config.autostart_apps.iter().cloned().collect();
    let initial_tray_entries: Vec<TrayAppEntry> = app_manager
        .load_cached_apps(&fav_set, &auto_set)
        .into_iter()
        .map(|a| TrayAppEntry {
            id: a.id,
            name: a.name,
            is_installed: a.is_installed,
            is_favorite: a.is_favorite,
            is_running: a.is_running,
            is_corrupted: a.is_corrupted,
            requires_admin: a.requires_admin,
            has_update: a.has_update,
            hub_compatible: a.hub_compatible,
        })
        .collect();

    let state = State {
        app_manager,
        config: Mutex::new(initial_config.clone()),
        start_minimized: AtomicBool::new(is_minimized_arg),
        pending_deep_link: std::sync::Mutex::new(initial_deep_link),
        pending_tray_update_all: AtomicBool::new(false),
        autostart_apps_launched: AtomicBool::new(false),
        hub_updating: AtomicBool::new(false),
        just_updated: AtomicBool::new(is_updated_arg),
        frontend_ready: AtomicBool::new(false),
        tray_apps: Mutex::new(initial_tray_entries.clone()),
        hotkey_manager: OnceLock::new(),
        suspend_controller: WebViewSuspendController::new(),
        saved_window_bounds: std::sync::Mutex::new(None),
        ui_theme_dark: AtomicBool::new(initial_is_dark),
        ui_theme_hc: AtomicBool::new(initial_config.high_contrast),
        ui_theme_preset: std::sync::Mutex::new(config::normalize_theme(&initial_config.theme)),
    };

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(link) = argv.into_iter().find(|arg| is_foidyhub_deep_link(arg)) {
                let state = app.state::<State>();
                if state.frontend_ready.load(Ordering::Acquire)
                    && app.get_webview_window("main").is_some()
                {
                    let _ = app.emit("deep-link", link);
                } else if let Ok(mut pending) = state.pending_deep_link.lock() {
                    *pending = Some(link);
                }
            }
            show_main_window(app);
        }))
        .manage(state)
        .setup(move |app| {
            #[cfg(target_os = "windows")]
            {
                hold_installer_mutex();
                let _ = config::register_deep_link_scheme();
            }

            let hk_mgr =
                GlobalHotkeyManager::start(app.handle().clone(), &initial_config.global_hotkey);
            let _ = app.state::<State>().hotkey_manager.set(hk_mgr);

            if !is_minimized_arg {
                create_main_window(app.handle());
            } else {
                spawn_headless_autostart_apps(
                    app.handle().clone(),
                    initial_config.autostart_apps.clone(),
                );
            }

            spawn_hidden_tray_sync_loop(app.handle().clone());

            let gc_active_ids: std::collections::HashSet<String> = app
                .state::<State>()
                .app_manager
                .with_catalog_cache(|cache| {
                    cache
                        .manifests
                        .iter()
                        .map(|(folder, entry)| entry.manifest.effective_id(folder).to_string())
                        .collect()
                });
            tokio::task::spawn_blocking(move || {
                let _ = cleanup::run_startup_gc(&gc_active_ids);
            });

            let menu = build_tray_menu(
                app.handle(),
                &initial_tray_entries,
                &initial_config.language,
            )?;

            let mut tray_builder = TrayIconBuilder::with_id(TRAY_ID)
                .menu(&menu)
                .show_menu_on_left_click(false);

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }

            let _tray = tray_builder
                .on_menu_event(|app, event| {
                    handle_tray_menu_event(app, event.id.as_ref());
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(window) = app.get_webview_window("main") {
                            let is_visible = window.is_visible().unwrap_or(false);
                            if is_visible {
                                hide_main_window(app);
                            } else {
                                show_main_window(app);
                            }
                        } else {
                            show_main_window(app);
                        }
                    }
                })
                .build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let app_handle = window.app_handle();
                let state = app_handle.state::<State>();
                let minimize = if let Ok(cfg) = state.config.try_lock() {
                    cfg.minimize_to_tray
                } else {
                    true
                };

                if minimize {
                    api.prevent_close();
                    hide_main_window(app_handle);
                } else {
                    ALLOW_APP_EXIT.store(true, Ordering::SeqCst);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_cached_apps,
            get_apps,
            sync_tray_menu,
            set_global_hotkey,
            set_global_hotkey_suspended,
            install_app,
            cancel_install,
            uninstall_app,
            launch_app,
            kill_app,
            toggle_favorite,
            toggle_app_autostart,
            open_app_folder,
            open_apps_directory,
            open_external_url,
            get_config,
            save_config,
            check_hub_update,
            download_hub_update,
            check_apps_live_status,
            get_system_language,
            check_is_windows_11,
            check_is_start_minimized,
            consume_just_updated,
            get_hub_version,
            window_show,
            window_show_if_hidden,
            window_minimize,
            window_maximize,
            window_close,
            is_window_maximized,
            update_window_theme,
            get_pending_deep_link,
            consume_pending_tray_update_all,
            claim_autostart_apps_run,
            set_startup_sync_busy,
        ]);

    match builder.build(tauri::generate_context!()) {
        Ok(app) => {
            app.run(|_app_handle, event| match event {
                tauri::RunEvent::ExitRequested { api, code, .. } => {
                    if code.is_none() && !ALLOW_APP_EXIT.load(Ordering::SeqCst) {
                        api.prevent_exit();
                    }
                }
                tauri::RunEvent::Exit => {
                    release_single_instance_mutex();
                }
                _ => {}
            });
        }
        Err(e) => {
            panic!("Ошибка запуска приложения FoidyHub: {}", e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_initial_is_dark() {
        assert!(!resolve_initial_is_dark("light", true));
        assert!(!resolve_initial_is_dark("LIGHT", true));
        assert!(resolve_initial_is_dark("dark", false));
        assert!(!resolve_initial_is_dark("system", false));
        assert!(resolve_initial_is_dark("system", true));
        assert!(resolve_initial_is_dark("", false));
    }

    #[test]
    fn test_initial_webview_bg_rgb() {
        assert_eq!(initial_webview_bg_rgb("monochrome", true), (25, 25, 25));
        assert_eq!(initial_webview_bg_rgb("monochrome", false), (255, 255, 255));
        assert_eq!(initial_webview_bg_rgb("oled", true), (0, 0, 0));
        assert_eq!(initial_webview_bg_rgb("midnight", true), (0, 0, 0));
        assert_eq!(initial_webview_bg_rgb("purple", true), (23, 23, 28));
        assert_eq!(initial_webview_bg_rgb("foidy", false), (249, 248, 252));
    }

    #[test]
    fn test_is_foidyhub_deep_link_case_insensitive() {
        assert!(is_foidyhub_deep_link("foidyhub://run/aligna"));
        assert!(is_foidyhub_deep_link("FOIDYHUB://install/aligna"));
        assert!(is_foidyhub_deep_link("FoidyHub://settings"));
        assert!(!is_foidyhub_deep_link("https://foidyhub.com"));
        assert!(!is_foidyhub_deep_link("foidyhub:"));
        assert!(!is_foidyhub_deep_link(""));
    }
}
