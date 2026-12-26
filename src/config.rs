use crate::error::AppError;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_autostart")]
    pub autostart: bool,
    #[serde(default = "default_true")]
    pub minimize_to_tray: bool,
    #[serde(default)]
    pub minimize_on_launch: bool,
    #[serde(default)]
    pub restore_on_close: bool,
    #[serde(default = "default_update_check_interval")]
    pub update_check_interval: u64,
    #[serde(default)]
    pub favorites: Vec<String>,
    #[serde(default)]
    pub autostart_apps: Vec<String>,
    #[serde(default)]
    pub last_update_check: Option<String>,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_theme_mode")]
    pub theme_mode: String,
    #[serde(default)]
    pub high_contrast: bool,
    #[serde(default)]
    pub reduce_motion: bool,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_global_hotkey")]
    pub global_hotkey: String,
}

fn default_autostart() -> bool {
    true
}

fn default_true() -> bool {
    true
}

fn default_update_check_interval() -> u64 {
    24
}

fn default_theme() -> String {
    "monochrome".to_string()
}

pub fn normalize_theme(t: &str) -> String {
    match t.trim().to_lowercase().as_str() {
        "monochrome" => "monochrome".to_string(),
        "foidy" | "purple" => "purple".to_string(),
        "midnight" | "oled" => "oled".to_string(),
        other => other.to_string(),
    }
}

fn default_theme_mode() -> String {
    "dark".to_string()
}

pub fn detect_system_language() -> String {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        let primary_lang = lang_id & 0x03FF;
        if primary_lang == 0x19 {
            return "ru".to_string();
        }
        "en".to_string()
    }
    #[cfg(not(windows))]
    {
        for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(val) = std::env::var(var) {
                let lower = val.to_ascii_lowercase();
                if lower.starts_with("ru") {
                    return "ru".to_string();
                }
                if !lower.is_empty() && lower != "c" && lower != "posix" {
                    return "en".to_string();
                }
            }
        }
        "en".to_string()
    }
}

fn default_language() -> String {
    detect_system_language()
}

pub fn default_global_hotkey() -> String {
    "Ctrl+Alt+H".to_string()
}

pub fn normalize_global_hotkey(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return String::new();
    }
    match crate::hotkey::parse_hotkey_combo(trimmed) {
        Ok(Some(spec)) => spec.normalized,
        Ok(None) => String::new(),
        Err(_) => default_global_hotkey(),
    }
}

pub fn normalize_language(lang: &str) -> String {
    let lower = lang.trim().to_lowercase();
    if lower == "en" || lower == "english" || lower.starts_with("en-") || lower.starts_with("en_") {
        return "en".to_string();
    }
    if lower == "ru" || lower == "russian" || lower.starts_with("ru-") || lower.starts_with("ru_") {
        return "ru".to_string();
    }
    detect_system_language()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            autostart: default_autostart(),
            minimize_to_tray: true,
            minimize_on_launch: false,
            restore_on_close: false,
            update_check_interval: default_update_check_interval(),
            favorites: Vec::new(),
            autostart_apps: Vec::new(),
            last_update_check: None,
            theme: default_theme(),
            theme_mode: default_theme_mode(),
            high_contrast: false,
            reduce_motion: false,
            language: default_language(),
            global_hotkey: default_global_hotkey(),
        }
    }
}

pub fn get_foidy_technologies_dir() -> PathBuf {
    dirs::data_dir()
        .map(|p| p.join("FoidyTechnologies"))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn get_appdata_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = get_foidy_technologies_dir().join("FoidyHub");
        let _ = fs::create_dir_all(&dir);
        dir
    })
    .clone()
}

pub fn get_shared_theme_path() -> PathBuf {
    get_foidy_technologies_dir().join("shared_theme.json")
}

pub fn get_apps_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = get_appdata_dir().join("apps");
        let _ = fs::create_dir_all(&dir);
        dir
    })
    .clone()
}

pub fn get_temp_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = get_appdata_dir().join("temp");
        let _ = fs::create_dir_all(&dir);
        dir
    })
    .clone()
}

pub fn get_cache_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = get_appdata_dir().join("cache");
        let _ = fs::create_dir_all(&dir);
        dir
    })
    .clone()
}

pub fn get_icons_cache_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = get_cache_dir().join("icons");
        let _ = fs::create_dir_all(&dir);
        dir
    })
    .clone()
}

pub fn get_config_file_path() -> PathBuf {
    get_appdata_dir().join("config.json")
}

pub fn get_catalog_cache_path() -> PathBuf {
    get_appdata_dir().join("catalog_cache.json")
}

static ATOMIC_TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn build_unique_temp_path(target: &Path) -> PathBuf {
    let seq = ATOMIC_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    target.with_file_name(format!("{file_name}.{pid}.{seq}.tmp"))
}

pub fn write_file_atomic(target: &Path, content: &[u8]) -> Result<(), AppError> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::ConfigSaveFailed {
            details: e.to_string(),
        })?;
    }

    let tmp_path = build_unique_temp_path(target);
    let write_res = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        file.write_all(content)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(AppError::ConfigSaveFailed {
            details: e.to_string(),
        });
    }

    let mut last_err = None;
    for attempt in 0..4 {
        match fs::rename(&tmp_path, target) {
            Ok(()) => return Ok(()),
            Err(e) => {
                let retryable = e.kind() == std::io::ErrorKind::PermissionDenied
                    || matches!(e.raw_os_error(), Some(5) | Some(32));
                last_err = Some(e);
                if retryable && attempt < 3 {
                    std::thread::sleep(std::time::Duration::from_millis(15));
                    continue;
                }
                break;
            }
        }
    }

    let _ = fs::remove_file(&tmp_path);
    Err(AppError::ConfigSaveFailed {
        details: last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "atomic rename failed".to_string()),
    })
}

fn config_backup_path(config_path: &Path) -> PathBuf {
    let file_name = config_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.json");
    config_path.with_file_name(format!("{file_name}.bak"))
}

fn config_corrupted_path(config_path: &Path) -> PathBuf {
    let file_name = config_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.json");
    config_path.with_file_name(format!("{file_name}.corrupted"))
}

fn normalize_loaded_config(mut config: AppConfig) -> AppConfig {
    config.theme = normalize_theme(&config.theme);
    config.language = normalize_language(&config.language);
    config.global_hotkey = normalize_global_hotkey(&config.global_hotkey);
    config
}

fn try_read_config_file(path: &Path) -> Option<AppConfig> {
    let content = fs::read_to_string(path).ok()?;
    let config = serde_json::from_str::<AppConfig>(&content).ok()?;
    Some(normalize_loaded_config(config))
}

pub fn load_config_from_path(path: &Path) -> AppConfig {
    if let Some(config) = try_read_config_file(path) {
        return config;
    }

    let existed = path.exists();
    if existed {
        let corrupted_path = config_corrupted_path(path);
        let _ = fs::copy(path, &corrupted_path);
    }

    let backup_path = config_backup_path(path);
    if let Some(recovered) = try_read_config_file(&backup_path) {
        if let Ok(json) = serde_json::to_string_pretty(&recovered) {
            let _ = write_file_atomic(path, json.as_bytes());
        }
        return recovered;
    }

    let default_config = AppConfig::default();
    let _ = save_config_to_path(&default_config, path);
    default_config
}

fn save_config_to_path_with_prev(
    config: &AppConfig,
    path: &Path,
) -> Result<(AppConfig, Option<AppConfig>), AppError> {
    let clean_cfg = normalize_loaded_config(config.clone());
    let json = serde_json::to_string_pretty(&clean_cfg).map_err(|e| AppError::ConfigSaveFailed {
        details: e.to_string(),
    })?;

    let mut prev_cfg = None;
    if path.exists() {
        if let Ok(existing_bytes) = fs::read(path) {
            if let Ok(parsed_prev) = serde_json::from_slice::<AppConfig>(&existing_bytes) {
                prev_cfg = Some(normalize_loaded_config(parsed_prev));
                let backup_path = config_backup_path(path);
                let _ = write_file_atomic(&backup_path, &existing_bytes);
            }
        }
    }

    write_file_atomic(path, json.as_bytes())?;
    Ok((clean_cfg, prev_cfg))
}

pub fn save_config_to_path(config: &AppConfig, path: &Path) -> Result<AppConfig, AppError> {
    save_config_to_path_with_prev(config, path).map(|(clean, _)| clean)
}

fn write_shared_theme_to_path(cfg: &AppConfig, shared_path: &Path) {
    let shared_val = serde_json::json!({
        "theme": cfg.theme,
        "theme_mode": cfg.theme_mode,
        "high_contrast": cfg.high_contrast,
        "reduce_motion": cfg.reduce_motion,
        "language": cfg.language
    });
    if let Ok(shared_payload) = serde_json::to_string_pretty(&shared_val) {
        let _ = write_file_atomic(shared_path, shared_payload.as_bytes());
    }
}

pub fn load_config() -> AppConfig {
    let cfg = load_config_from_path(&get_config_file_path());
    let shared_path = get_shared_theme_path();
    if !shared_path.exists() {
        write_shared_theme_to_path(&cfg, &shared_path);
    }
    cfg
}

pub fn save_config(config: &AppConfig) -> Result<AppConfig, AppError> {
    let cfg_path = get_config_file_path();
    let clean_preview = normalize_loaded_config(config.clone());
    let existing_prev = try_read_config_file(&cfg_path);

    let autostart_changed = existing_prev
        .as_ref()
        .is_none_or(|prev| prev.autostart != clean_preview.autostart);
    if autostart_changed {
        set_autostart(clean_preview.autostart)?;
    }

    let (clean_cfg, prev_cfg) = save_config_to_path_with_prev(&clean_preview, &cfg_path)?;

    let shared_path = get_shared_theme_path();
    let shared_changed = !shared_path.exists()
        || prev_cfg.as_ref().is_none_or(|prev| {
            prev.theme != clean_cfg.theme
                || prev.theme_mode != clean_cfg.theme_mode
                || prev.high_contrast != clean_cfg.high_contrast
                || prev.reduce_motion != clean_cfg.reduce_motion
                || prev.language != clean_cfg.language
        });

    if shared_changed {
        write_shared_theme_to_path(&clean_cfg, &shared_path);
    }

    Ok(clean_cfg)
}

#[cfg(windows)]
struct RegKeyGuard(windows::Win32::System::Registry::HKEY);

#[cfg(windows)]
impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::System::Registry::RegCloseKey(self.0);
        }
    }
}

#[cfg(windows)]
pub fn set_autostart(enable: bool) -> Result<(), AppError> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
        REG_OPTION_NON_VOLATILE, REG_SZ,
    };

    let subkey: Vec<u16> = OsStr::new(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let val_name: Vec<u16> = OsStr::new("FoidyHub")
        .encode_wide()
        .chain(Some(0))
        .collect();

    unsafe {
        let mut hkey = HKEY::default();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        );
        if status.is_err() {
            return Err(AppError::AutostartRegistryAccessDenied);
        }
        let key_guard = RegKeyGuard(hkey);

        let res = if enable {
            let exe_path = std::env::current_exe().map_err(|e| AppError::InternalError {
                details: e.to_string(),
            })?;
            let val_string = format!("\"{}\" --minimized", exe_path.display());
            let val_wide: Vec<u16> = OsStr::new(&val_string)
                .encode_wide()
                .chain(Some(0))
                .collect();
            let byte_len = (val_wide.len() * std::mem::size_of::<u16>()) as u32;

            RegSetValueExW(
                key_guard.0,
                PCWSTR(val_name.as_ptr()),
                0,
                REG_SZ,
                Some(std::slice::from_raw_parts(
                    val_wide.as_ptr() as *const u8,
                    byte_len as usize,
                )),
            )
        } else {
            RegDeleteValueW(key_guard.0, PCWSTR(val_name.as_ptr()))
        };

        drop(key_guard);
        if !enable && res.is_err() {
            return Ok(());
        }
        if res.is_err() {
            let err_msg = windows::core::Error::from(res).message();
            let details = if err_msg.trim().is_empty() {
                format!("error code {}", res.0)
            } else {
                format!("{} (code {})", err_msg.trim(), res.0)
            };
            return Err(AppError::RegistryError { details });
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn set_autostart(_enable: bool) -> Result<(), AppError> {
    Ok(())
}

#[cfg(windows)]
pub fn register_deep_link_scheme() -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
        REG_OPTION_NON_VOLATILE, REG_SZ,
    };

    let exe_path = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_str = exe_path.to_string_lossy();

    let set_str_val = |hkey: HKEY, name: Option<&str>, val: &str| -> Result<(), String> {
        let val_wide: Vec<u16> = OsStr::new(val)
            .encode_wide()
            .chain(Some(0))
            .collect();
        let name_wide: Option<Vec<u16>> = name.map(|n| OsStr::new(n).encode_wide().chain(Some(0)).collect());
        let name_pcwstr = match &name_wide {
            Some(w) => PCWSTR(w.as_ptr()),
            None => PCWSTR::null(),
        };
        let byte_len = (val_wide.len() * std::mem::size_of::<u16>()) as u32;
        unsafe {
            let res = RegSetValueExW(
                hkey,
                name_pcwstr,
                0,
                REG_SZ,
                Some(std::slice::from_raw_parts(
                    val_wide.as_ptr() as *const u8,
                    byte_len as usize,
                )),
            );
            if res.is_err() {
                return Err(format!("RegSetValueExW failed: {:?}", res));
            }
        }
        Ok(())
    };

    let create_or_open_key = |parent: HKEY, subkey_str: &str| -> Result<RegKeyGuard, String> {
        let subkey: Vec<u16> = OsStr::new(subkey_str)
            .encode_wide()
            .chain(Some(0))
            .collect();
        let mut out_hkey = HKEY::default();
        unsafe {
            let status = RegCreateKeyExW(
                parent,
                PCWSTR(subkey.as_ptr()),
                0,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut out_hkey,
                None,
            );
            if status.is_err() {
                return Err(format!("RegCreateKeyExW failed for {subkey_str}: {:?}", status));
            }
        }
        Ok(RegKeyGuard(out_hkey))
    };

    {
        let root_key = create_or_open_key(HKEY_CURRENT_USER, r"Software\Classes\foidyhub")?;
        set_str_val(root_key.0, None, "URL:FoidyHub Protocol")?;
        set_str_val(root_key.0, Some("URL Protocol"), "")?;
    }

    {
        let icon_key = create_or_open_key(HKEY_CURRENT_USER, r"Software\Classes\foidyhub\DefaultIcon")?;
        set_str_val(icon_key.0, None, &format!("{},0", exe_str))?;
    }

    {
        let cmd_key = create_or_open_key(HKEY_CURRENT_USER, r"Software\Classes\foidyhub\shell\open\command")?;
        set_str_val(cmd_key.0, None, &format!("\"{}\" \"%1\"", exe_str))?;
    }

    Ok(())
}

#[cfg(not(windows))]
pub fn register_deep_link_scheme() -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_theme_aliases() {
        assert_eq!(normalize_theme("monochrome"), "monochrome");
        assert_eq!(normalize_theme("foidy"), "purple");
        assert_eq!(normalize_theme("PURPLE"), "purple");
        assert_eq!(normalize_theme("midnight"), "oled");
        assert_eq!(normalize_theme("  oled "), "oled");
    }

    #[test]
    fn test_normalize_language() {
        assert_eq!(normalize_language("en"), "en");
        assert_eq!(normalize_language("English"), "en");
        assert_eq!(normalize_language("ru"), "ru");
        assert_eq!(normalize_language("de"), detect_system_language());
    }

    #[test]
    fn test_normalize_global_hotkey() {
        assert_eq!(normalize_global_hotkey("ctrl+alt+h"), "Ctrl+Alt+H");
        assert_eq!(normalize_global_hotkey(""), "");
        assert_eq!(normalize_global_hotkey("none"), "");
        assert_eq!(normalize_global_hotkey("invalid_key_combo"), "Ctrl+Alt+H");
    }

    #[test]
    fn test_config_legacy_deserialization_defaults() {
        let legacy_json = r#"{
            "minimize_to_tray": false,
            "minimize_on_launch": true,
            "restore_on_close": true,
            "update_check_interval": 12,
            "favorites": ["app-one"]
        }"#;
        let cfg: AppConfig = serde_json::from_str(legacy_json).expect("legacy config should parse");
        assert!(cfg.autostart);
        assert!(!cfg.minimize_to_tray);
        assert!(cfg.minimize_on_launch);
        assert!(cfg.restore_on_close);
        assert_eq!(cfg.theme, "monochrome");
        assert_eq!(cfg.theme_mode, "dark");
        assert!(!cfg.high_contrast);
        assert!(!cfg.reduce_motion);
        assert_eq!(cfg.language, detect_system_language());
        assert_eq!(cfg.global_hotkey, "Ctrl+Alt+H");
        assert_eq!(cfg.favorites, vec!["app-one"]);
        assert!(cfg.autostart_apps.is_empty());
    }

    #[test]
    fn test_atomic_config_save_creates_backup_and_recovers_from_corruption() {
        let dir = std::env::temp_dir().join(format!(
            "foidyhub_cfg_atomic_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        let cfg_path = dir.join("config.json");

        let mut first_cfg = AppConfig {
            theme: "purple".to_string(),
            language: "en".to_string(),
            favorites: vec!["app-one".to_string(), "app-two".to_string()],
            global_hotkey: "Ctrl+Shift+F".to_string(),
            ..AppConfig::default()
        };
        save_config_to_path(&first_cfg, &cfg_path).expect("save first config");
        assert!(cfg_path.exists());

        first_cfg.theme_mode = "light".to_string();
        save_config_to_path(&first_cfg, &cfg_path).expect("save second config");
        let bak_path = config_backup_path(&cfg_path);
        assert!(bak_path.exists(), "backup should be created on overwrite");

        fs::write(&cfg_path, b"{ \"theme\": \"pu").expect("corrupt config");

        let recovered = load_config_from_path(&cfg_path);
        assert_eq!(recovered.theme, "purple");
        assert_eq!(recovered.language, "en");
        assert_eq!(recovered.favorites, vec!["app-one", "app-two"]);
        assert_eq!(recovered.global_hotkey, "Ctrl+Shift+F");
        assert!(config_corrupted_path(&cfg_path).exists());

        let reloaded = load_config_from_path(&cfg_path);
        assert_eq!(reloaded.favorites, vec!["app-one", "app-two"]);

        let shared_path = dir.join("shared_theme.json");
        write_shared_theme_to_path(&reloaded, &shared_path);
        let shared_json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&shared_path).expect("read shared theme"))
                .expect("parse shared theme");
        assert_eq!(shared_json["theme"], "purple");
        assert_eq!(shared_json["high_contrast"], false);
        assert_eq!(shared_json["reduce_motion"], false);
        assert_eq!(shared_json["language"], "en");

        let _ = fs::remove_dir_all(&dir);
    }
}
