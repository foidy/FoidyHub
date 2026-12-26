use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager};

pub const TRAY_WEBVIEW_UNLOAD_DELAY: Duration = Duration::from_secs(20);
pub const TRAY_WEBVIEW_UNLOAD_RETRY: Duration = Duration::from_secs(15);

pub struct WebViewSuspendController {
    generation: Arc<AtomicU64>,
    is_suspended: Arc<AtomicBool>,
    startup_busy: Arc<AtomicBool>,
}

impl WebViewSuspendController {
    pub fn new() -> Self {
        Self {
            generation: Arc::new(AtomicU64::new(0)),
            is_suspended: Arc::new(AtomicBool::new(false)),
            startup_busy: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cancel_pending(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn set_startup_busy(&self, busy: bool) {
        self.startup_busy.store(busy, Ordering::Release);
    }

    #[cfg(test)]
    pub fn is_startup_busy(&self) -> bool {
        self.startup_busy.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub fn is_suspended(&self) -> bool {
        self.is_suspended.load(Ordering::Acquire)
    }

    pub fn suspend_and_schedule_unload(&self, app: AppHandle, window: &tauri::WebviewWindow) {
        let target_gen = self.cancel_pending();
        let generation = self.generation.clone();
        let is_suspended = self.is_suspended.clone();
        let startup_busy = self.startup_busy.clone();

        try_suspend_webview(window, generation.clone(), target_gen, is_suspended.clone());

        tauri::async_runtime::spawn(async move {
            let mut wait_dur = TRAY_WEBVIEW_UNLOAD_DELAY;
            loop {
                tokio::time::sleep(wait_dur).await;

                if generation.load(Ordering::Acquire) != target_gen
                    || crate::ALLOW_APP_EXIT.load(Ordering::SeqCst)
                {
                    return;
                }

                let Some(w) = app.get_webview_window("main") else {
                    is_suspended.store(false, Ordering::Release);
                    return;
                };
                if w.is_visible().unwrap_or(true) {
                    return;
                }

                let busy = if let Some(state) = app.try_state::<crate::commands::State>() {
                    state.app_manager.has_active_downloads().await
                        || state.hub_updating.load(Ordering::Acquire)
                        || startup_busy.load(Ordering::Acquire)
                } else {
                    startup_busy.load(Ordering::Acquire)
                };
                if busy {
                    wait_dur = TRAY_WEBVIEW_UNLOAD_RETRY;
                    continue;
                }

                crate::capture_main_window_bounds(&app, &w);
                if let Some(state) = app.try_state::<crate::commands::State>() {
                    state.frontend_ready.store(false, Ordering::Release);
                }
                is_suspended.store(false, Ordering::Release);
                let _ = w.destroy();
                return;
            }
        });
    }

    pub fn resume_immediately(&self, app: &AppHandle) {
        self.cancel_pending();
        self.is_suspended.store(false, Ordering::Release);

        if let Some(window) = app.get_webview_window("main") {
            resume_webview(&window);
        }
    }
}

#[cfg(target_os = "windows")]
fn try_suspend_webview(
    window: &tauri::WebviewWindow,
    generation: Arc<AtomicU64>,
    target_gen: u64,
    is_suspended: Arc<AtomicBool>,
) {
    let _ = window.with_webview(move |wv| {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
        use webview2_com::TrySuspendCompletedHandler;
        use windows_core::Interface;

        if generation.load(Ordering::Acquire) != target_gen {
            return;
        }

        unsafe {
            let controller = wv.controller();
            let _ = controller.SetIsVisible(false);

            if let Ok(core) = controller.CoreWebView2() {
                if let Ok(webview3) = core.cast::<ICoreWebView2_3>() {
                    let suspended_flag = is_suspended.clone();
                    let gen_check = generation.clone();
                    let webview3_cb = webview3.clone();
                    let controller_cb = controller.clone();
                    let handler = TrySuspendCompletedHandler::create(Box::new(move |hr, ok| {
                        if hr.is_ok() && ok {
                            if gen_check.load(Ordering::Acquire) == target_gen {
                                suspended_flag.store(true, Ordering::Release);
                            } else {
                                let _ = webview3_cb.Resume();
                                let _ = controller_cb.SetIsVisible(true);
                                suspended_flag.store(false, Ordering::Release);
                            }
                        }
                        Ok(())
                    }));
                    let _ = webview3.TrySuspend(&handler);
                }
            }
        }
    });
}

#[cfg(not(target_os = "windows"))]
fn try_suspend_webview(
    _window: &tauri::WebviewWindow,
    _generation: Arc<AtomicU64>,
    _target_gen: u64,
    _is_suspended: Arc<AtomicBool>,
) {
}

#[cfg(target_os = "windows")]
fn resume_webview(window: &tauri::WebviewWindow) {
    let _ = window.with_webview(|wv| {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
        use windows_core::Interface;

        unsafe {
            let controller = wv.controller();
            if let Ok(core) = controller.CoreWebView2() {
                if let Ok(webview3) = core.cast::<ICoreWebView2_3>() {
                    let _ = webview3.Resume();
                }
            }
            let _ = controller.SetIsVisible(true);
        }
    });
}

#[cfg(not(target_os = "windows"))]
fn resume_webview(_window: &tauri::WebviewWindow) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suspend_controller_increments_generation_on_cancel() {
        let ctrl = WebViewSuspendController::new();
        assert!(!ctrl.is_suspended());
        assert!(!ctrl.is_startup_busy());
        ctrl.set_startup_busy(true);
        assert!(ctrl.is_startup_busy());
        ctrl.set_startup_busy(false);
        assert!(!ctrl.is_startup_busy());
        let g1 = ctrl.cancel_pending();
        let g2 = ctrl.cancel_pending();
        assert_eq!(g1, 1);
        assert_eq!(g2, 2);
    }
}
