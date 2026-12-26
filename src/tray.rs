use crate::error::AppError;
use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::{AppHandle, Emitter, Manager};

pub const TRAY_ID: &str = "main-tray";
const MAX_TRAY_APPS: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrayAppEntry {
    pub id: String,
    pub name: String,
    pub is_installed: bool,
    pub is_favorite: bool,
    pub is_running: bool,
    pub is_corrupted: bool,
    pub requires_admin: bool,
    pub has_update: bool,
    pub hub_compatible: bool,
}

fn tray_labels(lang: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    if lang.eq_ignore_ascii_case("en") {
        ("Open FoidyHub", "Update all", "Stop", "Exit")
    } else {
        ("Открыть FoidyHub", "Обновить всё", "Остановить", "Выход")
    }
}

fn select_tray_favorites(apps: &[TrayAppEntry]) -> Vec<&TrayAppEntry> {
    let mut favorites: Vec<&TrayAppEntry> = apps
        .iter()
        .filter(|a| a.is_installed && a.is_favorite)
        .collect();
    favorites.sort_by(|a, b| {
        b.is_running
            .cmp(&a.is_running)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    favorites.truncate(MAX_TRAY_APPS);
    favorites
}

fn format_tray_app_label(entry: &TrayAppEntry, stop_lbl: &str) -> String {
    if entry.is_running {
        format!("● {} ({})", entry.name, stop_lbl)
    } else {
        entry.name.clone()
    }
}

pub fn build_tray_menu(
    app: &AppHandle,
    apps: &[TrayAppEntry],
    lang: &str,
) -> tauri::Result<Menu<tauri::Wry>> {
    let (show_lbl, update_all_lbl, stop_lbl, quit_lbl) = tray_labels(lang);

    let menu = Menu::new(app)?;
    let show_item = MenuItem::with_id(app, "show", show_lbl, true, None::<&str>)?;
    menu.append(&show_item)?;

    let updatable_count = apps
        .iter()
        .filter(|a| {
            a.is_installed && a.has_update && !a.is_corrupted && a.hub_compatible && !a.is_running
        })
        .count();

    if updatable_count > 0 {
        let upd_text = format!("{} ({})", update_all_lbl, updatable_count);
        let upd_item = MenuItem::with_id(app, "update_all", &upd_text, true, None::<&str>)?;
        menu.append(&upd_item)?;
    }

    let favorites = select_tray_favorites(apps);
    if !favorites.is_empty() {
        let sep_fav = PredefinedMenuItem::separator(app)?;
        menu.append(&sep_fav)?;

        for entry in favorites {
            let label = format_tray_app_label(entry, stop_lbl);
            let enabled = !entry.is_corrupted && entry.hub_compatible;
            let item_id = format!("app_toggle:{}", entry.id);
            let item = MenuItem::with_id(app, &item_id, &label, enabled, None::<&str>)?;
            menu.append(&item)?;
        }
    }

    let sep_quit = PredefinedMenuItem::separator(app)?;
    menu.append(&sep_quit)?;

    let quit_item = MenuItem::with_id(app, "quit", quit_lbl, true, None::<&str>)?;
    menu.append(&quit_item)?;

    Ok(menu)
}

pub fn update_tray_menu(app: &AppHandle, apps: &[TrayAppEntry], lang: &str) -> Result<(), AppError> {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let menu = build_tray_menu(app, apps, lang).map_err(|e| AppError::InternalError {
            details: e.to_string(),
        })?;
        tray.set_menu(Some(menu)).map_err(|e| AppError::InternalError {
            details: e.to_string(),
        })?;
    }
    Ok(())
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(state) = app.try_state::<crate::commands::State>() {
        state
            .start_minimized
            .store(false, std::sync::atomic::Ordering::Release);
        state.suspend_controller.resume_immediately(app);
    }

    if let Some(window) = app.get_webview_window("main") {
        let was_visible = window.is_visible().unwrap_or(false);
        let was_minimized = window.is_minimized().unwrap_or(false);
        if !was_visible {
            let should_max = app
                .try_state::<crate::commands::State>()
                .and_then(|st| {
                    st.saved_window_bounds
                        .lock()
                        .ok()
                        .and_then(|g| g.map(|b| b.maximized))
                })
                .unwrap_or(false);
            if should_max {
                let _ = window.maximize();
            }
        }
        let _ = window.show();
        if was_minimized {
            let _ = window.unminimize();
        }
        let _ = window.set_focus();
        #[cfg(windows)]
        if let Ok(hwnd_raw) = window.hwnd() {
            use windows::Win32::Foundation::HWND;
            use windows::Win32::UI::WindowsAndMessaging::{
                BringWindowToTop, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
            };
            let hwnd = HWND(hwnd_raw.0 as _);
            unsafe {
                let _ = ShowWindow(hwnd, if was_minimized { SW_RESTORE } else { SW_SHOW });
                let _ = BringWindowToTop(hwnd);
                let _ = SetForegroundWindow(hwnd);
            }
        }

        let _ = app.emit("window-visibility-changed", true);
    } else {
        let app_handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            crate::create_main_window(&app_handle);
        });
    }
}

pub fn hide_main_window(app: &AppHandle) {
    let _ = app.emit("window-visibility-changed", false);

    if let Some(window) = app.get_webview_window("main") {
        crate::capture_main_window_bounds(app, &window);
        let _ = window.hide();

        if let Some(state) = app.try_state::<crate::commands::State>() {
            state
                .suspend_controller
                .suspend_and_schedule_unload(app.clone(), &window);
        }
    }
}

pub fn spawn_hidden_tray_sync_loop(app: AppHandle) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(30));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        interval.tick().await;

        loop {
            interval.tick().await;

            let is_visible = app
                .get_webview_window("main")
                .is_some_and(|w| w.is_visible().unwrap_or(false));
            if is_visible {
                continue;
            }

            let Some(state) = app.try_state::<crate::commands::State>() else {
                continue;
            };

            let (favorites_snapshot, lang) = {
                let guard = state.tray_apps.lock().await;
                let favs: Vec<TrayAppEntry> = guard
                    .iter()
                    .filter(|a| a.is_installed && a.is_favorite)
                    .cloned()
                    .collect();
                drop(guard);
                if favs.is_empty() {
                    continue;
                }
                let lang = state.config.lock().await.language.clone();
                (favs, lang)
            };

            let mgr = state.app_manager.clone();
            let running_ids = tokio::task::spawn_blocking(move || {
                let mut targets = Vec::with_capacity(favorites_snapshot.len());
                for entry in &favorites_snapshot {
                    if let Some(resolved) = mgr.resolve_installed_app_by_id(&entry.id) {
                        if !resolved.exe_name.is_empty() {
                            targets.push((
                                entry.id.clone(),
                                resolved.exe_name,
                                Some(resolved.exe_path),
                            ));
                        }
                    }
                }
                crate::process::get_running_apps_by_paths(&targets)
            })
            .await
            .unwrap_or_default();

            let updated_list = {
                let mut guard = state.tray_apps.lock().await;
                let mut changed = false;
                for item in guard.iter_mut() {
                    if item.is_installed && item.is_favorite {
                        let now_running = running_ids.contains(&item.id);
                        if item.is_running != now_running {
                            item.is_running = now_running;
                            changed = true;
                        }
                    }
                }
                changed.then(|| guard.clone())
            };

            if let Some(list) = updated_list {
                let _ = update_tray_menu(&app, &list, &lang);
            }
        }
    });
}

pub fn handle_tray_menu_event(app: &AppHandle, menu_id: &str) {
    match menu_id {
        "quit" => {
            crate::ALLOW_APP_EXIT.store(true, std::sync::atomic::Ordering::SeqCst);
            app.exit(0);
        }
        "show" => {
            show_main_window(app);
        }
        "update_all" => {
            let can_emit_now = app.get_webview_window("main").is_some()
                && app.try_state::<crate::commands::State>().is_some_and(|s| {
                    s.frontend_ready.load(std::sync::atomic::Ordering::Acquire)
                });
            if can_emit_now {
                show_main_window(app);
                let _ = app.emit("tray_update_all", ());
            } else {
                if let Some(state) = app.try_state::<crate::commands::State>() {
                    state
                        .pending_tray_update_all
                        .store(true, std::sync::atomic::Ordering::Release);
                }
                show_main_window(app);
            }
        }
        other => {
            if let Some(app_id) = other.strip_prefix("app_toggle:") {
                let app_handle = app.clone();
                let target_id = app_id.to_string();
                tauri::async_runtime::spawn(async move {
                    let Some(state) = app_handle.try_state::<crate::commands::State>() else {
                        return;
                    };

                    let entry_opt = {
                        let guard = state.tray_apps.lock().await;
                        guard.iter().find(|a| a.id == target_id).cloned()
                    };

                    let Some(entry) = entry_opt else {
                        return;
                    };

                    let mgr = state.app_manager.clone();
                    let id_clone = target_id.clone();
                    let req_admin = entry.requires_admin;

                    let op_res = tokio::task::spawn_blocking(move || {
                        let resolved = mgr
                            .resolve_installed_app_by_id(&id_clone)
                            .ok_or(AppError::AppNotInstalled)?;
                        let actually_running = !resolved.exe_name.is_empty()
                            && crate::process::is_exe_running_at(
                                &resolved.exe_name,
                                Some(&resolved.exe_path),
                            );
                        if actually_running {
                            mgr.kill(&id_clone)?;
                            Ok((false, None))
                        } else {
                            if !crate::app_manager::check_exe_health(&resolved.exe_path) {
                                return Err(AppError::ExeCorruptedOrBlocked);
                            }
                            let spawned = mgr.launch(&id_clone, req_admin)?;
                            Ok((true, Some((resolved.exe_name, resolved.exe_path, spawned))))
                        }
                    })
                    .await;

                    if let Ok(Ok((now_running, launched_meta))) = op_res {
                        if let Some((exe_name, exe_path, spawned)) = launched_meta {
                            crate::commands::spawn_process_exit_watcher(
                                app_handle.clone(),
                                target_id.clone(),
                                exe_name,
                                exe_path,
                                spawned,
                            );
                        }
                        let lang = {
                            let cfg = state.config.lock().await;
                            cfg.language.clone()
                        };
                        let updated_list = {
                            let mut guard = state.tray_apps.lock().await;
                            if let Some(item) = guard.iter_mut().find(|a| a.id == target_id) {
                                item.is_running = now_running;
                            }
                            guard.clone()
                        };
                        let _ = update_tray_menu(&app_handle, &updated_list, &lang);
                        let _ = app_handle.emit("tray_apps_changed", target_id);
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_entry(id: &str, name: &str, installed: bool, favorite: bool, running: bool) -> TrayAppEntry {
        TrayAppEntry {
            id: id.to_string(),
            name: name.to_string(),
            is_installed: installed,
            is_favorite: favorite,
            is_running: running,
            is_corrupted: false,
            requires_admin: false,
            has_update: false,
            hub_compatible: true,
        }
    }

    #[test]
    fn test_select_tray_favorites_filters_and_caps_at_ten() {
        let mut list = vec![
            make_entry("not_fav", "Not Favorite", true, false, false),
            make_entry("not_inst", "Not Installed", false, true, false),
        ];
        for i in 1..=12 {
            list.push(make_entry(
                &format!("app_{i:02}"),
                &format!("App {i:02}"),
                true,
                true,
                i == 12,
            ));
        }

        let selected = select_tray_favorites(&list);
        assert_eq!(selected.len(), 10);
        assert_eq!(selected[0].id, "app_12");
        assert!(selected.iter().all(|a| a.is_installed && a.is_favorite));
    }

    #[test]
    fn test_format_tray_app_label_has_no_star() {
        let stopped = make_entry("sample-app", "Sample App", true, true, false);
        assert_eq!(format_tray_app_label(&stopped, "Остановить"), "Sample App");
        assert!(!format_tray_app_label(&stopped, "Остановить").contains('★'));

        let running = make_entry("sample-app", "Sample App", true, true, true);
        assert_eq!(
            format_tray_app_label(&running, "Остановить"),
            "● Sample App (Остановить)"
        );
    }
}
