use crate::app_manager::{AppItem, AppManager};
use crate::config::{get_apps_dir, save_config as persist_config, AppConfig};
use crate::error::AppError;
use crate::hotkey::GlobalHotkeyManager;
use crate::process::{get_running_apps_by_paths, is_exe_running_at, SpawnedProcess};
use crate::suspend::WebViewSuspendController;
use crate::tray::{update_tray_menu, TrayAppEntry};
use crate::updater::{check_hub_update as check_update, download_hub_installer, HubUpdateInfo};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, Window};
use tokio::sync::Mutex;

#[derive(Serialize, Deserialize, Clone)]
pub struct InstallProgressPayload {
    pub app_id: String,
    pub progress: u32,
    pub speed_bps: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct LiveAppStatus {
    pub is_running: bool,
    pub is_installed: bool,
    pub is_corrupted: bool,
    pub installed_version: Option<String>,
    pub has_update: bool,
    pub is_external: bool,
}

pub struct State {
    pub app_manager: Arc<AppManager>,
    pub config: Mutex<AppConfig>,
    pub start_minimized: std::sync::atomic::AtomicBool,
    pub pending_deep_link: std::sync::Mutex<Option<String>>,
    pub pending_tray_update_all: std::sync::atomic::AtomicBool,
    pub autostart_apps_launched: std::sync::atomic::AtomicBool,
    pub hub_updating: std::sync::atomic::AtomicBool,
    pub just_updated: std::sync::atomic::AtomicBool,
    pub frontend_ready: std::sync::atomic::AtomicBool,
    pub tray_apps: Mutex<Vec<TrayAppEntry>>,
    pub hotkey_manager: std::sync::OnceLock<GlobalHotkeyManager>,
    pub suspend_controller: WebViewSuspendController,
    pub saved_window_bounds: std::sync::Mutex<Option<crate::SavedWindowBounds>>,
    pub ui_theme_dark: std::sync::atomic::AtomicBool,
    pub ui_theme_hc: std::sync::atomic::AtomicBool,
    pub ui_theme_preset: std::sync::Mutex<String>,
}

#[tauri::command]
pub fn get_pending_deep_link(state: tauri::State<'_, State>) -> Option<String> {
    state
        .frontend_ready
        .store(true, std::sync::atomic::Ordering::Release);
    state.pending_deep_link.lock().ok().and_then(|mut p| p.take())
}

#[tauri::command]
pub fn consume_pending_tray_update_all(state: tauri::State<'_, State>) -> bool {
    state
        .pending_tray_update_all
        .swap(false, std::sync::atomic::Ordering::AcqRel)
}

#[tauri::command]
pub fn claim_autostart_apps_run(state: tauri::State<'_, State>) -> bool {
    !state
        .autostart_apps_launched
        .swap(true, std::sync::atomic::Ordering::AcqRel)
}

#[tauri::command]
pub fn set_startup_sync_busy(state: tauri::State<'_, State>, busy: bool) {
    state.suspend_controller.set_startup_busy(busy);
}

#[tauri::command]
pub fn check_is_start_minimized(state: tauri::State<'_, State>) -> bool {
    state
        .start_minimized
        .load(std::sync::atomic::Ordering::Acquire)
}

#[tauri::command]
pub fn consume_just_updated(state: tauri::State<'_, State>) -> bool {
    state
        .just_updated
        .swap(false, std::sync::atomic::Ordering::AcqRel)
}

#[tauri::command]
pub fn get_hub_version() -> String {
    crate::updater::CURRENT_HUB_VERSION.to_string()
}

fn allow_app_icon_assets(app: &AppHandle, items: &[AppItem]) {
    let scope = app.asset_protocol_scope();
    for item in items {
        if let Some(ref icon_path) = item.local_icon_path {
            let _ = scope.allow_file(std::path::Path::new(icon_path));
        }
    }
}

#[tauri::command]
pub async fn get_cached_apps(
    app: AppHandle,
    state: tauri::State<'_, State>,
) -> Result<Vec<AppItem>, AppError> {
    let (favorites, autostart_apps) = {
        let config = state.config.lock().await;
        (
            config.favorites.iter().cloned().collect::<HashSet<String>>(),
            config
                .autostart_apps
                .iter()
                .cloned()
                .collect::<HashSet<String>>(),
        )
    };
    let mgr = state.app_manager.clone();
    let items = tokio::task::spawn_blocking(move || mgr.load_cached_apps(&favorites, &autostart_apps))
        .await
        .map_err(|e| AppError::InternalError {
            details: e.to_string(),
        })?;
    allow_app_icon_assets(&app, &items);
    Ok(items)
}

#[tauri::command]
pub async fn get_apps(
    app: AppHandle,
    state: tauri::State<'_, State>,
) -> Result<Vec<AppItem>, AppError> {
    let (favorites, autostart_apps) = {
        let config = state.config.lock().await;
        (
            config.favorites.iter().cloned().collect::<HashSet<String>>(),
            config
                .autostart_apps
                .iter()
                .cloned()
                .collect::<HashSet<String>>(),
        )
    };
    let items = state
        .app_manager
        .load_all_apps(&favorites, &autostart_apps)
        .await;
    allow_app_icon_assets(&app, &items);
    Ok(items)
}

#[tauri::command]
pub async fn sync_tray_menu(
    app: AppHandle,
    state: tauri::State<'_, State>,
    apps: Vec<TrayAppEntry>,
    language: Option<String>,
) -> Result<(), AppError> {
    let lang = match language {
        Some(l) if !l.trim().is_empty() => l,
        _ => state.config.lock().await.language.clone(),
    };
    {
        let mut guard = state.tray_apps.lock().await;
        *guard = apps.clone();
    }
    update_tray_menu(&app, &apps, &lang)
}

#[tauri::command]
pub async fn set_global_hotkey(
    state: tauri::State<'_, State>,
    hotkey: String,
) -> Result<String, AppError> {
    let normalized = if let Some(manager) = state.hotkey_manager.get() {
        manager.update(&hotkey)?
    } else {
        crate::hotkey::parse_hotkey_combo(&hotkey)?
            .map(|s| s.normalized)
            .unwrap_or_default()
    };

    let mut cfg = state.config.lock().await;
    cfg.global_hotkey = normalized.clone();
    *cfg = persist_config(&cfg)?;
    Ok(normalized)
}

#[tauri::command]
pub fn set_global_hotkey_suspended(state: tauri::State<'_, State>, suspended: bool) {
    if let Some(manager) = state.hotkey_manager.get() {
        manager.set_suspended(suspended);
    }
}

#[tauri::command]
pub async fn install_app(
    app: AppHandle,
    state: tauri::State<'_, State>,
    app_id: String,
    folder_name: String,
    exe_name: String,
    icon_name: String,
    version: String,
) -> Result<(), AppError> {
    let app_handle = app.clone();
    let id_for_progress = app_id.clone();

    state
        .app_manager
        .install_or_update(
            &folder_name,
            &app_id,
            &exe_name,
            &icon_name,
            &version,
            move |pct, spd| {
                let _ = app_handle.emit(
                    "install_progress",
                    InstallProgressPayload {
                        app_id: id_for_progress.clone(),
                        progress: pct,
                        speed_bps: spd,
                    },
                );
            },
        )
        .await
}

#[tauri::command]
pub async fn cancel_install(state: tauri::State<'_, State>, app_id: String) -> Result<(), AppError> {
    state.app_manager.cancel_download(&app_id).await;
    Ok(())
}

#[tauri::command]
pub async fn uninstall_app(state: tauri::State<'_, State>, app_id: String) -> Result<(), AppError> {
    if !crate::app_manager::is_safe_path_segment(&app_id) {
        return Err(AppError::InvalidAppId);
    }
    if let Some(resolved) = state.app_manager.resolve_installed_app_by_id(&app_id) {
        if !resolved.exe_name.is_empty()
            && is_exe_running_at(&resolved.exe_name, Some(&resolved.exe_path))
        {
            return Err(AppError::CannotUninstallRunning);
        }
    }
    let mgr = state.app_manager.clone();
    tokio::task::spawn_blocking(move || mgr.uninstall_app(&app_id))
        .await
        .map_err(|e| AppError::InternalError {
            details: e.to_string(),
        })?
}

pub(crate) fn spawn_process_exit_watcher(
    app_handle: AppHandle,
    app_id: String,
    exe_name: String,
    exe_path: std::path::PathBuf,
    spawned: SpawnedProcess,
) {
    tokio::spawn(async move {
        let waited_on_handle = tokio::task::spawn_blocking(move || spawned.wait_for_exit())
            .await
            .unwrap_or(false);

        if !waited_on_handle {
            let mut started = false;
            for _ in 0..30 {
                tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
                let name_check = exe_name.clone();
                let path_check = exe_path.clone();
                let running = tokio::task::spawn_blocking(move || {
                    is_exe_running_at(&name_check, Some(&path_check))
                })
                .await
                .unwrap_or(false);
                if running {
                    started = true;
                    break;
                }
            }
            if !started {
                return;
            }
        }

        loop {
            let name_check = exe_name.clone();
            let path_check = exe_path.clone();
            let still_running = tokio::task::spawn_blocking(move || {
                is_exe_running_at(&name_check, Some(&path_check))
            })
            .await
            .unwrap_or(false);
            if !still_running {
                break;
            }
            tokio::time::sleep(tokio::time::Duration::from_millis(1500)).await;
        }

        if let Some(state) = app_handle.try_state::<State>() {
            let (should_restore, lang) = {
                let cfg = state.config.lock().await;
                (cfg.restore_on_close, cfg.language.clone())
            };

            let updated_tray = {
                let mut guard = state.tray_apps.lock().await;
                let mut changed = false;
                if let Some(item) = guard.iter_mut().find(|a| a.id == app_id) {
                    if item.is_running {
                        item.is_running = false;
                        changed = true;
                    }
                }
                changed.then(|| guard.clone())
            };
            if let Some(list) = updated_tray {
                let _ = update_tray_menu(&app_handle, &list, &lang);
            }

            if should_restore {
                let needs_show = app_handle
                    .get_webview_window("main")
                    .map(|w| !w.is_visible().unwrap_or(true) || w.is_minimized().unwrap_or(false))
                    .unwrap_or(true);
                if needs_show {
                    let _ = window_show(app_handle.clone());
                }
            }
        }

        let _ = app_handle.emit("app_stopped", app_id);
    });
}

#[tauri::command]
pub async fn launch_app(
    app: AppHandle,
    state: tauri::State<'_, State>,
    app_id: String,
    requires_admin: bool,
) -> Result<(), AppError> {
    if !crate::app_manager::is_safe_path_segment(&app_id) {
        return Err(AppError::InvalidAppId);
    }

    let (exe_name, exe_path) = {
        let resolved = state
            .app_manager
            .resolve_installed_app_by_id(&app_id)
            .ok_or(AppError::AppNotInstalled)?;
        if !crate::app_manager::is_safe_path_segment(&resolved.exe_name) {
            return Err(AppError::InvalidExeName);
        }
        (resolved.exe_name, resolved.exe_path)
    };

    if !crate::app_manager::check_exe_health(&exe_path) {
        return Err(AppError::ExeCorruptedOrBlocked);
    }

    if !exe_name.is_empty() && is_exe_running_at(&exe_name, Some(&exe_path)) {
        return Err(AppError::AppAlreadyRunning);
    }

    let spawned = state.app_manager.launch(&app_id, requires_admin)?;
    spawn_process_exit_watcher(app, app_id, exe_name, exe_path, spawned);

    Ok(())
}

#[tauri::command]
pub async fn kill_app(state: tauri::State<'_, State>, app_id: String) -> Result<usize, AppError> {
    let mgr = state.app_manager.clone();
    tokio::task::spawn_blocking(move || mgr.kill(&app_id))
        .await
        .map_err(|e| AppError::InternalError {
            details: e.to_string(),
        })?
}

#[tauri::command]
pub async fn toggle_favorite(
    state: tauri::State<'_, State>,
    app_id: String,
) -> Result<bool, AppError> {
    let mut config = state.config.lock().await;
    let is_fav = if let Some(pos) = config.favorites.iter().position(|x| x == &app_id) {
        config.favorites.remove(pos);
        false
    } else {
        config.favorites.push(app_id);
        true
    };
    *config = persist_config(&config)?;
    Ok(is_fav)
}

#[tauri::command]
pub async fn toggle_app_autostart(
    state: tauri::State<'_, State>,
    app_id: String,
) -> Result<bool, AppError> {
    let mut config = state.config.lock().await;
    let is_autostart = if let Some(pos) = config.autostart_apps.iter().position(|x| x == &app_id) {
        config.autostart_apps.remove(pos);
        false
    } else {
        config.autostart_apps.push(app_id);
        true
    };
    *config = persist_config(&config)?;
    Ok(is_autostart)
}

#[tauri::command]
pub async fn open_app_folder(state: tauri::State<'_, State>, app_id: String) -> Result<(), AppError> {
    if !crate::app_manager::is_safe_path_segment(&app_id) {
        return Err(AppError::InvalidAppId);
    }
    let dir = state.app_manager.get_effective_app_dir(&app_id);
    open::that(dir).map_err(|e| AppError::OpenFailed {
        details: e.to_string(),
    })
}

#[tauri::command]
pub async fn open_apps_directory() -> Result<(), AppError> {
    let dir = get_apps_dir();
    open::that(dir).map_err(|e| AppError::OpenFailed {
        details: e.to_string(),
    })
}

#[tauri::command]
pub async fn open_external_url(url: String) -> Result<(), AppError> {
    let trimmed = url.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        open::that(trimmed).map_err(|e| AppError::OpenFailed {
            details: e.to_string(),
        })
    } else {
        Err(AppError::UnsupportedUrlScheme)
    }
}

#[tauri::command]
pub async fn get_config(state: tauri::State<'_, State>) -> Result<AppConfig, AppError> {
    let config = state.config.lock().await.clone();
    Ok(config)
}

#[tauri::command]
pub async fn save_config(
    app: AppHandle,
    state: tauri::State<'_, State>,
    mut new_config: AppConfig,
) -> Result<(), AppError> {
    let (prev_hotkey, prev_lang) = {
        let cfg = state.config.lock().await;
        (cfg.global_hotkey.clone(), cfg.language.clone())
    };

    if new_config.global_hotkey != prev_hotkey {
        if let Some(manager) = state.hotkey_manager.get() {
            new_config.global_hotkey = manager.update(&new_config.global_hotkey)?;
        }
    }

    let mut cfg = state.config.lock().await;
    new_config.favorites = cfg.favorites.clone();
    new_config.autostart_apps = cfg.autostart_apps.clone();
    let clean_cfg = persist_config(&new_config)?;
    let new_lang = clean_cfg.language.clone();
    let new_theme = clean_cfg.theme.clone();
    *cfg = clean_cfg;
    drop(cfg);

    if let Ok(mut preset) = state.ui_theme_preset.lock() {
        *preset = new_theme;
    }

    if new_lang != prev_lang {
        let tray_snapshot = state.tray_apps.lock().await.clone();
        let _ = update_tray_menu(&app, &tray_snapshot, &new_lang);
    }

    Ok(())
}

#[tauri::command]
pub async fn check_hub_update() -> Result<HubUpdateInfo, AppError> {
    check_update().await
}

#[tauri::command]
pub async fn download_hub_update(
    app: AppHandle,
    state: tauri::State<'_, State>,
    download_url: String,
    is_installer: Option<bool>,
) -> Result<String, AppError> {
    struct HubUpdateGuard<'a>(&'a std::sync::atomic::AtomicBool);
    impl Drop for HubUpdateGuard<'_> {
        fn drop(&mut self) {
            self.0.store(false, std::sync::atomic::Ordering::Release);
        }
    }

    state
        .hub_updating
        .store(true, std::sync::atomic::Ordering::Release);
    let _guard = HubUpdateGuard(&state.hub_updating);

    let effective_is_installer =
        is_installer.unwrap_or_else(|| crate::updater::url_looks_like_installer(&download_url));

    let app_handle = app.clone();
    let file_path = download_hub_installer(&download_url, effective_is_installer, move |ev| {
        let _ = app_handle.emit("hub_update_progress", ev);
    })
    .await?;

    crate::release_single_instance_mutex();
    if let Err(err) = crate::updater::run_hub_installer(&file_path, effective_is_installer) {
        crate::hold_installer_mutex();
        return Err(err);
    }

    crate::ALLOW_APP_EXIT.store(true, std::sync::atomic::Ordering::SeqCst);
    let app_exit = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(tokio::time::Duration::from_millis(200)).await;
        app_exit.exit(0);
    });

    Ok(file_path)
}

#[tauri::command]
pub fn get_system_language() -> String {
    crate::config::detect_system_language()
}

#[tauri::command]
pub async fn check_apps_live_status(
    state: tauri::State<'_, State>,
    apps: Vec<(String, String, String)>,
) -> Result<HashMap<String, LiveAppStatus>, AppError> {
    let mgr = state.app_manager.clone();
    tokio::task::spawn_blocking(move || {
        let reg_keys = mgr.get_registry_keys_snapshot();

        let mut resolved_map = HashMap::new();
        let mut running_targets: Vec<(String, String, Option<std::path::PathBuf>)> = Vec::new();

        for (id, exe, _) in &apps {
            let fallback_exe = (!exe.is_empty()).then_some(exe.as_str());
            let custom_reg = reg_keys.get(id).map(String::as_str);
            if let Some(resolved) = mgr.resolve_installed_app(id, fallback_exe, custom_reg) {
                let healthy = crate::app_manager::check_exe_health_throttled(&resolved.exe_path);
                if healthy && !resolved.exe_name.is_empty() {
                    running_targets.push((
                        id.clone(),
                        resolved.exe_name.clone(),
                        Some(resolved.exe_path.clone()),
                    ));
                }
                resolved_map.insert(id.clone(), (resolved, healthy));
            }
        }

        let running_ids = get_running_apps_by_paths(&running_targets);
        let mut results = HashMap::with_capacity(apps.len());

        for (id, exe, remote_version) in apps {
            let mut is_installed = false;
            let mut is_corrupted = false;
            let mut installed_version = None;
            let mut is_external = false;

            if let Some((resolved, healthy)) = resolved_map.get(&id) {
                is_installed = true;
                installed_version = Some(resolved.installed_version.clone());
                is_external = resolved.is_external;
                if !healthy {
                    is_corrupted = true;
                }
            } else if !exe.is_empty() {
                let app_dir = mgr.get_app_dir(&id);
                if app_dir.exists() {
                    if let Ok(mut entries) = std::fs::read_dir(&app_dir) {
                        if entries.next().is_some() {
                            is_installed = true;
                            is_corrupted = true;
                        }
                    }
                }
            }

            let has_update = if is_installed && !is_corrupted {
                installed_version
                    .as_deref()
                    .is_some_and(|iv| crate::app_manager::is_version_mismatched(&remote_version, iv))
            } else {
                false
            };

            let is_running = is_installed && !is_corrupted && running_ids.contains(&id);

            results.insert(
                id,
                LiveAppStatus {
                    is_running,
                    is_installed,
                    is_corrupted,
                    installed_version,
                    has_update,
                    is_external,
                },
            );
        }

        results
    })
    .await
    .map_err(|e| AppError::InternalError {
        details: e.to_string(),
    })
}

#[tauri::command]
pub fn check_is_windows_11() -> bool {
    crate::is_windows_11()
}

#[tauri::command]
pub fn is_window_maximized(window: Window) -> bool {
    window.is_maximized().unwrap_or(false)
}

#[tauri::command]
pub fn update_window_theme(
    app: AppHandle,
    state: tauri::State<'_, State>,
    is_dark: bool,
    high_contrast: Option<bool>,
    theme: Option<String>,
) -> Result<(), AppError> {
    let hc = high_contrast.unwrap_or(false);
    state
        .ui_theme_dark
        .store(is_dark, std::sync::atomic::Ordering::Release);
    state
        .ui_theme_hc
        .store(hc, std::sync::atomic::Ordering::Release);
    let effective_theme = if let Some(t) = theme {
        let normalized = crate::config::normalize_theme(&t);
        if let Ok(mut guard) = state.ui_theme_preset.lock() {
            *guard = normalized.clone();
        }
        normalized
    } else {
        state
            .ui_theme_preset
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "monochrome".to_string())
    };
    #[cfg(target_os = "windows")]
    if let Some(window) = app.get_webview_window("main") {
        crate::apply_window_effects(&window, is_dark, hc);
        let (r, g, b) = crate::initial_webview_bg_rgb(&effective_theme, is_dark);
        crate::update_webview_bg_color(&window, r, g, b);
    }
    let _ = effective_theme;
    Ok(())
}

#[tauri::command]
pub fn window_minimize(window: Window) -> Result<(), AppError> {
    window.minimize().map_err(|e| AppError::InternalError {
        details: e.to_string(),
    })
}

#[tauri::command]
pub fn window_maximize(window: Window) -> Result<(), AppError> {
    if window.is_maximized().unwrap_or(false) {
        window.unmaximize().map_err(|e| AppError::InternalError {
            details: e.to_string(),
        })
    } else {
        window.maximize().map_err(|e| AppError::InternalError {
            details: e.to_string(),
        })
    }
}

#[tauri::command]
pub fn window_show(app: AppHandle) -> Result<(), AppError> {
    crate::tray::show_main_window(&app);
    Ok(())
}

#[tauri::command]
pub fn window_show_if_hidden(app: AppHandle) -> Result<(), AppError> {
    let needs_show = app
        .get_webview_window("main")
        .is_some_and(|w| !w.is_visible().unwrap_or(true) || w.is_minimized().unwrap_or(false));
    if needs_show {
        crate::tray::show_main_window(&app);
    }
    Ok(())
}

#[tauri::command]
pub fn window_close(window: Window) -> Result<(), AppError> {
    window.close().map_err(|e| AppError::InternalError {
        details: e.to_string(),
    })
}
