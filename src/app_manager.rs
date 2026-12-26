use crate::config::{get_apps_dir, get_catalog_cache_path, get_icons_cache_dir, get_temp_dir};
use crate::error::AppError;
use crate::github::{
    encode_uri_segment, is_safe_https_url, is_valid_github_release_asset_url,
    normalize_github_repo, select_release_asset, FetchOutcome, GitHubClient, APPS_REPO_BLOB,
    APPS_REPO_RAW,
};
use crate::process::{
    get_running_apps_by_paths, is_exe_running_at, kill_exe, launch_exe,
    run_interactive_installer_and_wait, run_silent_installer_and_wait, SpawnedProcess,
};
use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime};

const CATALOG_FETCH_CONCURRENCY: usize = 6;
const CACHED_ICON_EXTENSIONS: [&str; 6] = ["png", "ico", "webp", "svg", "jpg", "jpeg"];
const SILENT_INSTALLER_UPDATE_ARGS: &[&str] = &[
    "/VERYSILENT",
    "/SUPPRESSMSGBOXES",
    "/NORESTART",
    "/CLOSEAPPLICATIONS",
];
const INTERACTIVE_INSTALLER_ARGS: &[&str] = &["/NORESTART", "/CLOSEAPPLICATIONS"];

fn installer_args_for_mode(is_update: bool) -> &'static [&'static str] {
    if is_update {
        SILENT_INSTALLER_UPDATE_ARGS
    } else {
        INTERACTIVE_INSTALLER_ARGS
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum LocalizedText {
    Plain(String),
    Map(HashMap<String, String>),
}

fn default_manifest_version() -> String {
    "1.0.0".to_string()
}

fn default_manifest_icon() -> String {
    "icon.png".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteManifest {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_manifest_version")]
    pub version: String,
    #[serde(default)]
    pub description: Option<LocalizedText>,
    #[serde(default)]
    pub descriptions: Option<HashMap<String, String>>,
    #[serde(default)]
    pub description_ru: Option<String>,
    #[serde(default)]
    pub description_en: Option<String>,
    #[serde(default)]
    pub category: Option<LocalizedText>,
    #[serde(default)]
    pub categories: Option<HashMap<String, String>>,
    #[serde(default)]
    pub category_ru: Option<String>,
    #[serde(default)]
    pub category_en: Option<String>,
    #[serde(default)]
    pub exe: String,
    #[serde(default = "default_manifest_icon")]
    pub icon: String,
    #[serde(default)]
    pub requires_admin: bool,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default, alias = "minHubVersion")]
    pub min_hub_version: Option<String>,
    #[serde(default, alias = "githubRepo", alias = "repo")]
    pub github_repo: Option<String>,
    #[serde(default, alias = "installType")]
    pub install_type: Option<String>,
    #[serde(default, alias = "installerAsset")]
    pub installer_asset: Option<String>,
    #[serde(default, alias = "registryKey")]
    pub registry_key: Option<String>,
    #[serde(default, alias = "isStandalone")]
    pub standalone: Option<bool>,
    #[serde(default, alias = "licenseFile")]
    pub license_file: Option<String>,
    #[serde(default, alias = "noticeFile")]
    pub notice_file: Option<String>,
    #[serde(default, alias = "licenseUrl")]
    pub license_url: Option<String>,
    #[serde(default, alias = "noticeUrl")]
    pub notice_url: Option<String>,
    #[serde(default, alias = "changelogFile")]
    pub changelog_file: Option<String>,
    #[serde(default, alias = "changelogUrl")]
    pub changelog_url: Option<String>,
    #[serde(default, rename = "_resolved_download_url")]
    pub resolved_download_url: Option<String>,
    #[serde(default, rename = "_resolved_is_installer")]
    pub resolved_is_installer: bool,
    #[serde(default, rename = "_release_etag")]
    pub release_etag: Option<String>,
    #[serde(default, rename = "_resolved_license_url")]
    pub resolved_license_url: Option<String>,
    #[serde(default, rename = "_resolved_notice_url")]
    pub resolved_notice_url: Option<String>,
    #[serde(default, rename = "_resolved_legal_checked")]
    pub resolved_legal_checked: bool,
    #[serde(default, rename = "_resolved_changelog_url")]
    pub resolved_changelog_url: Option<String>,
    #[serde(default, rename = "_resolved_changelog_checked")]
    pub resolved_changelog_checked: bool,
    #[serde(default, rename = "_folder_name")]
    pub folder_name: String,
}

impl Default for RemoteManifest {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            version: default_manifest_version(),
            description: None,
            descriptions: None,
            description_ru: None,
            description_en: None,
            category: None,
            categories: None,
            category_ru: None,
            category_en: None,
            exe: String::new(),
            icon: default_manifest_icon(),
            requires_admin: false,
            author: None,
            url: None,
            min_hub_version: None,
            github_repo: None,
            install_type: None,
            installer_asset: None,
            registry_key: None,
            standalone: None,
            license_file: None,
            notice_file: None,
            license_url: None,
            notice_url: None,
            changelog_file: None,
            changelog_url: None,
            resolved_download_url: None,
            resolved_is_installer: false,
            release_etag: None,
            resolved_license_url: None,
            resolved_notice_url: None,
            resolved_legal_checked: false,
            resolved_changelog_url: None,
            resolved_changelog_checked: false,
            folder_name: String::new(),
        }
    }
}

impl RemoteManifest {
    pub fn effective_id<'a>(&'a self, fallback_folder: &'a str) -> &'a str {
        if self.id.trim().is_empty() {
            fallback_folder
        } else {
            self.id.as_str()
        }
    }

    pub fn effective_license_file(&self) -> &str {
        self.license_file
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("LICENSE")
    }

    pub fn effective_notice_file(&self) -> &str {
        self.notice_file
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("NOTICE")
    }

    pub fn effective_changelog_file(&self) -> &str {
        self.changelog_file
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("CHANGELOG.md")
    }

    pub fn resolve_changelog_url(&self, folder: &str) -> Option<String> {
        if let Some(explicit) = self
            .changelog_url
            .as_deref()
            .map(str::trim)
            .filter(|u| is_safe_https_url(u))
        {
            return Some(explicit.to_string());
        }
        if self.resolved_changelog_checked {
            return self
                .resolved_changelog_url
                .as_deref()
                .map(str::trim)
                .filter(|u| is_safe_https_url(u))
                .map(str::to_string);
        }
        if let Some(cached) = self
            .resolved_changelog_url
            .as_deref()
            .map(str::trim)
            .filter(|u| is_safe_https_url(u))
        {
            return Some(cached.to_string());
        }
        if let Some(explicit_file) = self
            .changelog_file
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && is_safe_path_segment(s))
        {
            if let Some(clean_repo) = self
                .github_repo
                .as_deref()
                .and_then(normalize_github_repo)
            {
                return Some(format!(
                    "https://github.com/{}/blob/HEAD/{}",
                    clean_repo,
                    encode_uri_segment(explicit_file)
                ));
            }
            return Some(format!(
                "{}/{}/{}",
                APPS_REPO_BLOB,
                encode_uri_segment(folder),
                encode_uri_segment(explicit_file)
            ));
        }
        None
    }

    pub fn resolve_legal_urls(&self, folder: &str) -> (Option<String>, Option<String>) {
        let explicit_license = self
            .license_url
            .as_deref()
            .map(str::trim)
            .filter(|u| is_safe_https_url(u))
            .map(str::to_string);
        let explicit_notice = self
            .notice_url
            .as_deref()
            .map(str::trim)
            .filter(|u| is_safe_https_url(u))
            .map(str::to_string);

        let license_url = if explicit_license.is_some() {
            explicit_license
        } else if self.resolved_legal_checked {
            self.resolved_license_url
                .as_deref()
                .map(str::trim)
                .filter(|u| is_safe_https_url(u))
                .map(str::to_string)
        } else if let Some(cached) = self
            .resolved_license_url
            .as_deref()
            .map(str::trim)
            .filter(|u| is_safe_https_url(u))
        {
            Some(cached.to_string())
        } else if let Some(clean_repo) = self
            .github_repo
            .as_deref()
            .and_then(normalize_github_repo)
        {
            Some(format!(
                "https://github.com/{}/blob/HEAD/{}",
                clean_repo,
                encode_uri_segment(self.effective_license_file())
            ))
        } else if let Some(explicit_file) = self
            .license_file
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && is_safe_path_segment(s))
        {
            Some(format!(
                "{}/{}/{}",
                APPS_REPO_BLOB,
                encode_uri_segment(folder),
                encode_uri_segment(explicit_file)
            ))
        } else {
            Some(format!("{}/LICENSE", APPS_REPO_BLOB))
        };

        let notice_url = if explicit_notice.is_some() {
            explicit_notice
        } else if self.resolved_legal_checked {
            self.resolved_notice_url
                .as_deref()
                .map(str::trim)
                .filter(|u| is_safe_https_url(u))
                .map(str::to_string)
        } else if let Some(cached) = self
            .resolved_notice_url
            .as_deref()
            .map(str::trim)
            .filter(|u| is_safe_https_url(u))
        {
            Some(cached.to_string())
        } else if let Some(explicit_file) = self
            .notice_file
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && is_safe_path_segment(s))
        {
            if let Some(clean_repo) = self
                .github_repo
                .as_deref()
                .and_then(normalize_github_repo)
            {
                Some(format!(
                    "https://github.com/{}/blob/HEAD/{}",
                    clean_repo,
                    encode_uri_segment(explicit_file)
                ))
            } else {
                Some(format!(
                    "{}/{}/{}",
                    APPS_REPO_BLOB,
                    encode_uri_segment(folder),
                    encode_uri_segment(explicit_file)
                ))
            }
        } else if self.github_repo.is_none() {
            Some(format!("{}/NOTICE", APPS_REPO_BLOB))
        } else {
            None
        };

        (license_url, notice_url)
    }

    pub fn is_safe_for_folder(&self, folder: &str) -> bool {
        let id = self.effective_id(folder);
        let repo_ok = match self.github_repo.as_deref() {
            Some(r) if !r.trim().is_empty() => normalize_github_repo(r).is_some(),
            _ => true,
        };
        let asset_ok = match self.installer_asset.as_deref() {
            Some(a) if !a.trim().is_empty() => is_safe_path_segment(a),
            _ => true,
        };
        let reg_ok = match self.registry_key.as_deref() {
            Some(k) if !k.trim().is_empty() => is_safe_registry_subkey(k),
            _ => true,
        };
        let lic_file_ok = match self.license_file.as_deref() {
            Some(f) if !f.trim().is_empty() => is_safe_path_segment(f.trim()),
            _ => true,
        };
        let not_file_ok = match self.notice_file.as_deref() {
            Some(f) if !f.trim().is_empty() => is_safe_path_segment(f.trim()),
            _ => true,
        };
        let lic_url_ok = match self.license_url.as_deref() {
            Some(u) if !u.trim().is_empty() => is_safe_https_url(u),
            _ => true,
        };
        let not_url_ok = match self.notice_url.as_deref() {
            Some(u) if !u.trim().is_empty() => is_safe_https_url(u),
            _ => true,
        };
        let chg_file_ok = match self.changelog_file.as_deref() {
            Some(f) if !f.trim().is_empty() => is_safe_path_segment(f.trim()),
            _ => true,
        };
        let chg_url_ok = match self.changelog_url.as_deref() {
            Some(u) if !u.trim().is_empty() => is_safe_https_url(u),
            _ => true,
        };
        is_safe_path_segment(folder)
            && is_safe_path_segment(id)
            && (self.exe.is_empty() || is_safe_path_segment(&self.exe))
            && (self.icon.is_empty() || is_safe_path_segment(&self.icon))
            && repo_ok
            && asset_ok
            && reg_ok
            && lic_file_ok
            && not_file_ok
            && lic_url_ok
            && not_url_ok
            && chg_file_ok
            && chg_url_ok
    }

    pub fn resolve_description(&self) -> (Option<String>, Option<String>) {
        resolve_localized_field(
            self.description.as_ref(),
            self.descriptions.as_ref(),
            self.description_ru.as_deref(),
            self.description_en.as_deref(),
            false,
        )
    }

    pub fn resolve_category(&self) -> (Option<String>, Option<String>) {
        resolve_localized_field(
            self.category.as_ref(),
            self.categories.as_ref(),
            self.category_ru.as_deref(),
            self.category_en.as_deref(),
            true,
        )
    }

    pub fn is_standalone_app(&self, resolved: Option<&ResolvedInstall>) -> bool {
        if let Some(explicit) = self.standalone {
            return explicit;
        }
        self.resolved_is_installer
            || self
                .install_type
                .as_deref()
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("installer"))
            || self
                .installer_asset
                .as_deref()
                .is_some_and(|a| !a.trim().is_empty())
            || self
                .registry_key
                .as_deref()
                .is_some_and(|k| !k.trim().is_empty())
            || resolved.is_some_and(|r| r.is_external)
    }
}

pub fn resolve_localized_field(
    primary: Option<&LocalizedText>,
    dict: Option<&HashMap<String, String>>,
    explicit_ru: Option<&str>,
    explicit_en: Option<&str>,
    is_category: bool,
) -> (Option<String>, Option<String>) {
    let mut ru = None;
    let mut en = None;

    if let Some(LocalizedText::Map(map)) = primary {
        if let Some(r) = map.get("ru") {
            ru = Some(r.clone());
        }
        if let Some(e) = map.get("en") {
            en = Some(e.clone());
        }
    }

    if let Some(map) = dict {
        if ru.is_none() {
            if let Some(r) = map.get("ru") {
                ru = Some(r.clone());
            }
        }
        if en.is_none() {
            if let Some(e) = map.get("en") {
                en = Some(e.clone());
            }
        }
    }

    if ru.is_none() {
        if let Some(r) = explicit_ru {
            ru = Some(r.to_string());
        }
    }
    if en.is_none() {
        if let Some(e) = explicit_en {
            en = Some(e.to_string());
        }
    }

    if ru.is_none() {
        if let Some(LocalizedText::Plain(base)) = primary {
            ru = Some(base.clone());
        }
    }

    if en.is_none() && is_category {
        if let Some(ref r) = ru {
            en = match r.as_str() {
                "Инструменты" => Some("Tools".to_string()),
                "Система" => Some("System".to_string()),
                "Автоматизация" => Some("Automation".to_string()),
                "Аудио" => Some("Audio".to_string()),
                "Тестирование" => Some("Testing".to_string()),
                "Установленные" => Some("Installed".to_string()),
                "Разное" => Some("Other".to_string()),
                _ => None,
            };
        }
    }

    (ru, en)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CachedManifestEntry {
    pub folder: String,
    pub etag: Option<String>,
    #[serde(default)]
    pub icon_etag: Option<String>,
    pub manifest: RemoteManifest,
}

fn cached_icon_extension(icon_name: &str) -> &'static str {
    let ext = Path::new(icon_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("png") => "png",
        Some("ico") => "ico",
        Some("webp") => "webp",
        Some("svg") => "svg",
        Some("jpg") => "jpg",
        Some("jpeg") => "jpeg",
        _ => "png",
    }
}

fn cached_icon_path_for(icons_dir: &Path, app_id: &str, icon_name: &str) -> Option<PathBuf> {
    if !is_safe_path_segment(app_id) {
        return None;
    }
    let ext = cached_icon_extension(icon_name);
    Some(icons_dir.join(format!("{}.{}", app_id, ext)))
}

fn find_cached_icon(icons_dir: &Path, app_id: &str, icon_name: &str) -> Option<PathBuf> {
    if !is_safe_path_segment(app_id) {
        return None;
    }
    if let Some(primary) = cached_icon_path_for(icons_dir, app_id, icon_name) {
        if primary.exists() {
            return Some(primary);
        }
    }
    for ext in CACHED_ICON_EXTENSIONS {
        let candidate = icons_dir.join(format!("{}.{}", app_id, ext));
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct CatalogCache {
    pub index_etag: Option<String>,
    pub folders: Vec<String>,
    pub manifests: HashMap<String, CachedManifestEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppItem {
    pub id: String,
    pub name: String,
    pub version: String,
    pub installed_version: Option<String>,
    pub description: String,
    pub category: String,
    pub description_en: Option<String>,
    pub category_en: Option<String>,
    pub description_ru: Option<String>,
    pub category_ru: Option<String>,
    pub exe: String,
    pub icon: String,
    pub icon_url: String,
    pub local_icon_path: Option<String>,
    pub requires_admin: bool,
    pub is_installed: bool,
    pub is_corrupted: bool,
    pub is_running: bool,
    pub has_update: bool,
    pub is_favorite: bool,
    pub is_autostart: bool,
    pub is_standalone: bool,
    pub folder_name: String,
    pub author: Option<String>,
    pub url: Option<String>,
    pub license_url: Option<String>,
    pub notice_url: Option<String>,
    pub changelog_url: Option<String>,
    pub hub_compatible: bool,
    pub required_hub_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalManifest {
    pub id: String,
    pub installed_version: String,
    pub exe: String,
}

#[derive(Debug, Clone)]
pub struct ResolvedInstall {
    pub app_dir: PathBuf,
    pub exe_name: String,
    pub exe_path: PathBuf,
    pub installed_version: String,
    pub uninstaller: Option<PathBuf>,
    pub is_external: bool,
}

pub fn is_safe_registry_subkey(subkey: &str) -> bool {
    let trimmed = subkey.trim();
    if trimmed.is_empty() || trimmed.len() > 200 {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("software\\")
        && !trimmed.contains("..")
        && !trimmed.contains('\0')
        && !trimmed.contains('/')
}

#[cfg(windows)]
fn expand_env_wide(input: &[u16]) -> Vec<u16> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;

    let mut nul_terminated = input.to_vec();
    if nul_terminated.last() != Some(&0) {
        nul_terminated.push(0);
    }

    unsafe {
        let needed = ExpandEnvironmentStringsW(PCWSTR(nul_terminated.as_ptr()), None);
        if needed == 0 {
            return nul_terminated;
        }
        let mut expanded = vec![0u16; needed as usize];
        let written = ExpandEnvironmentStringsW(PCWSTR(nul_terminated.as_ptr()), Some(&mut expanded));
        if written > 0 && written <= needed {
            expanded
        } else {
            nul_terminated
        }
    }
}

#[cfg(windows)]
fn read_reg_string(hkey: windows::Win32::System::Registry::HKEY, name: &str) -> Option<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegQueryValueExW, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE};

    let name_wide: Vec<u16> = OsStr::new(name).encode_wide().chain(Some(0)).collect();
    let mut val_type = REG_VALUE_TYPE(0);
    let mut byte_len: u32 = 0;

    unsafe {
        let status = RegQueryValueExW(
            hkey,
            PCWSTR(name_wide.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut byte_len),
        );
        if status.is_err() || byte_len < 2 || (val_type != REG_SZ && val_type != REG_EXPAND_SZ) {
            return None;
        }
        let u16_len = (byte_len as usize).div_ceil(2);
        let mut buf: Vec<u16> = vec![0; u16_len];
        let mut actual_len = (u16_len * 2) as u32;
        let status2 = RegQueryValueExW(
            hkey,
            PCWSTR(name_wide.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut actual_len),
        );
        if status2.is_err() {
            return None;
        }
        if val_type == REG_EXPAND_SZ {
            buf = expand_env_wide(&buf);
        }
        while buf.last() == Some(&0) {
            buf.pop();
        }
        let s = String::from_utf16_lossy(&buf).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

#[cfg(windows)]
pub fn read_registered_external_app(
    app_id: &str,
    custom_subkey: Option<&str>,
) -> Option<ResolvedInstall> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    };

    if !is_safe_path_segment(app_id) {
        return None;
    }

    let subkey_str = match custom_subkey.map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) if is_safe_registry_subkey(custom) => custom.to_string(),
        Some(_) => return None,
        None => format!(r"Software\FoidyTechnologies\Apps\{}", app_id.trim()),
    };
    let subkey_wide: Vec<u16> = OsStr::new(&subkey_str)
        .encode_wide()
        .chain(Some(0))
        .collect();

    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut hkey = HKEY::default();
        let opened = unsafe {
            RegOpenKeyExW(
                root,
                PCWSTR(subkey_wide.as_ptr()),
                0,
                KEY_READ,
                &mut hkey,
            )
        };
        if opened.is_err() {
            continue;
        }

        let install_dir_str = read_reg_string(hkey, "InstallDir");
        let exe_name_opt = read_reg_string(hkey, "Exe");
        let version_opt = read_reg_string(hkey, "Version");
        let uninstaller_opt = read_reg_string(hkey, "Uninstaller");
        let _ = unsafe { RegCloseKey(hkey) };

        let Some(dir_str) = install_dir_str else {
            continue;
        };
        let Some(exe_name) = exe_name_opt else {
            continue;
        };
        if !is_safe_path_segment(&exe_name) {
            continue;
        }
        let app_dir = PathBuf::from(dir_str);
        let exe_path = app_dir.join(&exe_name);
        if !app_dir.exists() && !exe_path.exists() {
            continue;
        }
        let uninstaller = uninstaller_opt
            .map(|s| s.trim_matches('"').to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);

        return Some(ResolvedInstall {
            app_dir,
            exe_name,
            exe_path,
            installed_version: version_opt.unwrap_or_else(|| "1.0.0".to_string()),
            uninstaller,
            is_external: true,
        });
    }

    None
}

#[cfg(not(windows))]
pub fn read_registered_external_app(
    _app_id: &str,
    _custom_subkey: Option<&str>,
) -> Option<ResolvedInstall> {
    None
}

pub fn is_safe_path_segment(segment: &str) -> bool {
    let s = segment.trim();
    if s.is_empty() || s == "." || s == ".." {
        return false;
    }
    if s.chars().any(|c| {
        matches!(
            c,
            '/' | '\\' | ':' | '\0' | '<' | '>' | '"' | '|' | '?' | '*'
        ) || c.is_control()
    }) {
        return false;
    }
    if s.ends_with('.') || segment.ends_with(' ') {
        return false;
    }
    let mut comps = Path::new(s).components();
    matches!(comps.next(), Some(Component::Normal(_))) && comps.next().is_none()
}

const EXE_OPEN_CHECK_INTERVAL: Duration = Duration::from_secs(30);

struct ExeHealthCacheEntry {
    checked_at: Instant,
    file_len: u64,
    modified: Option<SystemTime>,
    healthy: bool,
}

fn exe_health_cache() -> &'static std::sync::Mutex<HashMap<PathBuf, ExeHealthCacheEntry>> {
    static CACHE: OnceLock<std::sync::Mutex<HashMap<PathBuf, ExeHealthCacheEntry>>> =
        OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

pub fn check_exe_health(exe_path: &Path) -> bool {
    let Ok(meta) = fs::metadata(exe_path) else {
        return false;
    };
    if !meta.is_file() || meta.len() == 0 {
        return false;
    }
    if let Err(e) = fs::File::open(exe_path) {
        if e.raw_os_error() == Some(32) {
            return true;
        }
        return false;
    }
    true
}

pub fn check_exe_health_throttled(exe_path: &Path) -> bool {
    let Ok(meta) = fs::metadata(exe_path) else {
        if let Ok(mut cache) = exe_health_cache().lock() {
            cache.remove(exe_path);
        }
        return false;
    };
    if !meta.is_file() || meta.len() == 0 {
        if let Ok(mut cache) = exe_health_cache().lock() {
            cache.remove(exe_path);
        }
        return false;
    }

    let file_len = meta.len();
    let modified = meta.modified().ok();
    let now = Instant::now();

    if let Ok(cache) = exe_health_cache().lock() {
        if let Some(entry) = cache.get(exe_path) {
            if entry.file_len == file_len
                && entry.modified == modified
                && now.duration_since(entry.checked_at) < EXE_OPEN_CHECK_INTERVAL
            {
                return entry.healthy;
            }
        }
    }

    let healthy = match fs::File::open(exe_path) {
        Ok(_) => true,
        Err(e) => e.raw_os_error() == Some(32),
    };

    if let Ok(mut cache) = exe_health_cache().lock() {
        cache.insert(
            exe_path.to_path_buf(),
            ExeHealthCacheEntry {
                checked_at: now,
                file_len,
                modified,
                healthy,
            },
        );
    }

    healthy
}

fn read_catalog_cache_from_disk() -> CatalogCache {
    let path = get_catalog_cache_path();
    if let Ok(content) = fs::read_to_string(&path) {
        if let Ok(cache) = serde_json::from_str::<CatalogCache>(&content) {
            return cache;
        }
    }
    CatalogCache::default()
}

struct CancelTokenGuard {
    tokens: Arc<StdMutex<HashMap<String, Arc<AtomicBool>>>>,
    app_id: String,
    token: Arc<AtomicBool>,
}

impl Drop for CancelTokenGuard {
    fn drop(&mut self) {
        let mut map = match self.tokens.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(existing) = map.get(&self.app_id) {
            if Arc::ptr_eq(existing, &self.token) {
                map.remove(&self.app_id);
            }
        }
    }
}

pub struct AppManager {
    github: GitHubClient,
    cancel_tokens: Arc<StdMutex<HashMap<String, Arc<AtomicBool>>>>,
    catalog_cache: RwLock<CatalogCache>,
}

impl AppManager {
    pub fn new() -> Self {
        let initial_cache = read_catalog_cache_from_disk();
        Self {
            github: GitHubClient::new(),
            cancel_tokens: Arc::new(StdMutex::new(HashMap::new())),
            catalog_cache: RwLock::new(initial_cache),
        }
    }

    pub async fn has_active_downloads(&self) -> bool {
        let guard = match self.cancel_tokens.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        !guard.is_empty()
    }

    pub fn with_catalog_cache<R>(&self, f: impl FnOnce(&CatalogCache) -> R) -> R {
        let guard = match self.catalog_cache.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        f(&guard)
    }

    pub fn get_registry_keys_snapshot(&self) -> HashMap<String, String> {
        self.with_catalog_cache(|cache| {
            let mut reg_keys = HashMap::new();
            for entry in cache.manifests.values() {
                if let Some(ref rk) = entry.manifest.registry_key {
                    let eff_id = entry.manifest.effective_id(&entry.folder).to_string();
                    reg_keys.insert(eff_id, rk.clone());
                }
            }
            reg_keys
        })
    }

    pub async fn cancel_download(&self, app_id: &str) {
        let tokens = match self.cancel_tokens.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(token) = tokens.get(app_id) {
            token.store(true, Ordering::Relaxed);
        }
    }

    pub fn get_app_dir(&self, app_id: &str) -> PathBuf {
        let safe_id = if is_safe_path_segment(app_id) {
            app_id.trim()
        } else {
            "_invalid_app_id_"
        };
        get_apps_dir().join(safe_id)
    }

    pub fn get_cached_manifest_by_id(&self, app_id: &str) -> Option<RemoteManifest> {
        self.with_catalog_cache(|cache| {
            cache
                .manifests
                .values()
                .find(|entry| entry.manifest.effective_id(&entry.folder) == app_id)
                .map(|entry| entry.manifest.clone())
        })
    }

    pub fn resolve_installed_app(
        &self,
        app_id: &str,
        fallback_exe: Option<&str>,
        custom_reg_key: Option<&str>,
    ) -> Option<ResolvedInstall> {
        if !is_safe_path_segment(app_id) {
            return None;
        }

        if let Some(ext) = read_registered_external_app(app_id, custom_reg_key) {
            return Some(ext);
        }

        let app_dir = self.get_app_dir(app_id);
        if let Some(m) = self.read_local_manifest(app_id) {
            let exe_name = if !m.exe.is_empty() {
                m.exe
            } else {
                fallback_exe.unwrap_or("").to_string()
            };
            let exe_path = app_dir.join(&exe_name);
            return Some(ResolvedInstall {
                app_dir,
                exe_name,
                exe_path,
                installed_version: m.installed_version,
                uninstaller: None,
                is_external: false,
            });
        }

        if let Some(exe) = fallback_exe.filter(|e| !e.is_empty() && is_safe_path_segment(e)) {
            let exe_path = app_dir.join(exe);
            if app_dir.exists() && check_exe_health(&exe_path) {
                return Some(ResolvedInstall {
                    app_dir,
                    exe_name: exe.to_string(),
                    exe_path,
                    installed_version: "1.0.0".to_string(),
                    uninstaller: None,
                    is_external: false,
                });
            }
        }

        None
    }

    pub fn resolve_installed_app_by_id(&self, app_id: &str) -> Option<ResolvedInstall> {
        let cached = self.get_cached_manifest_by_id(app_id);
        let fallback_exe = cached
            .as_ref()
            .map(|m| m.exe.as_str())
            .filter(|s| !s.is_empty());
        let custom_reg = cached.as_ref().and_then(|m| m.registry_key.as_deref());
        self.resolve_installed_app(app_id, fallback_exe, custom_reg)
    }

    pub fn get_effective_app_dir(&self, app_id: &str) -> PathBuf {
        if let Some(resolved) = self.resolve_installed_app_by_id(app_id) {
            return resolved.app_dir;
        }
        self.get_app_dir(app_id)
    }

    pub fn read_local_manifest(&self, app_id: &str) -> Option<LocalManifest> {
        if !is_safe_path_segment(app_id) {
            return None;
        }
        let manifest_path = self.get_app_dir(app_id).join("manifest.json");
        if manifest_path.exists() {
            if let Ok(content) = fs::read_to_string(&manifest_path) {
                if let Ok(m) = serde_json::from_str::<LocalManifest>(&content) {
                    if m.exe.is_empty() || is_safe_path_segment(&m.exe) {
                        return Some(m);
                    }
                }
            }
        }
        None
    }

    pub fn load_catalog_cache(&self) -> CatalogCache {
        self.with_catalog_cache(Clone::clone)
    }

    pub fn save_catalog_cache(&self, cache: &CatalogCache) {
        {
            let mut guard = match self.catalog_cache.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            *guard = cache.clone();
        }
        let path = get_catalog_cache_path();
        if let Ok(payload) = serde_json::to_string_pretty(cache) {
            let _ = crate::config::write_file_atomic(&path, payload.as_bytes());
        }
    }

    pub fn load_cached_apps(
        &self,
        favorites: &HashSet<String>,
        autostart_apps: &HashSet<String>,
    ) -> Vec<AppItem> {
        let manifests: Vec<(String, RemoteManifest)> = self.with_catalog_cache(|cache| {
            let mut list = Vec::with_capacity(cache.folders.len());
            for folder in &cache.folders {
                if let Some(entry) = cache.manifests.get(folder) {
                    if entry.manifest.is_safe_for_folder(folder) {
                        list.push((folder.clone(), entry.manifest.clone()));
                    }
                }
            }
            list
        });
        if !manifests.is_empty() {
            return self.build_app_items(manifests, favorites, autostart_apps);
        }
        self.load_local_apps_only(favorites, autostart_apps)
    }

    pub async fn load_all_apps(
        &self,
        favorites: &HashSet<String>,
        autostart_apps: &HashSet<String>,
    ) -> Vec<AppItem> {
        let prev_cache = self.load_catalog_cache();
        let mut cache = prev_cache.clone();

        let folders = match self
            .github
            .get_apps_folders_conditional(cache.index_etag.as_deref())
            .await
        {
            Ok(FetchOutcome::Modified { data, etag }) => {
                cache.folders = data.clone();
                cache.index_etag = etag;
                data
            }
            Ok(FetchOutcome::NotModified) => cache.folders.clone(),
            Err(e) => {
                eprintln!("Не удалось загрузить index.json: {}", e);
                return self.load_cached_apps(favorites, autostart_apps);
            }
        };

        let safe_folders: Vec<String> = folders
            .into_iter()
            .filter(|folder| is_safe_path_segment(folder))
            .collect();

        let root_license_raw = format!("{}/LICENSE", APPS_REPO_RAW);
        let root_notice_raw = format!("{}/NOTICE", APPS_REPO_RAW);
        let (root_has_license, root_has_notice) = tokio::join!(
            self.github.url_exists(&root_license_raw),
            self.github.url_exists(&root_notice_raw)
        );

        let icons_cache_dir = get_icons_cache_dir();
        let apps_dir = get_apps_dir();
        let fetch_inputs: Vec<(String, Option<CachedManifestEntry>)> = safe_folders
            .iter()
            .map(|folder| (folder.clone(), cache.manifests.get(folder).cloned()))
            .collect();

        let fetched: Vec<(String, RemoteManifest, Option<String>, Option<String>)> =
            stream::iter(fetch_inputs)
                .map(|(folder_name, cached_entry)| {
                    let github = &self.github;
                    let icons_dir = icons_cache_dir.clone();
                    let local_apps_dir = apps_dir.clone();
                    async move {
                        let prev_etag = cached_entry.as_ref().and_then(|c| c.etag.as_deref());
                        let base =
                            match github.get_manifest_conditional(&folder_name, prev_etag).await {
                                Ok(FetchOutcome::Modified { data, etag }) => {
                                    Some((folder_name, data, etag))
                                }
                                Ok(FetchOutcome::NotModified) => cached_entry.as_ref().map(|entry| {
                                    (folder_name, entry.manifest.clone(), entry.etag.clone())
                                }),
                                Err(_) => cached_entry.as_ref().map(|entry| {
                                    (folder_name, entry.manifest.clone(), entry.etag.clone())
                                }),
                            };

                        let (folder_name, mut manifest, etag) = base?;

                        if let Some(raw_repo) = manifest.github_repo.clone() {
                            if let Some(clean_repo) = normalize_github_repo(&raw_repo) {
                                let same_cached_repo = cached_entry
                                    .as_ref()
                                    .and_then(|e| e.manifest.github_repo.as_deref())
                                    .and_then(normalize_github_repo)
                                    .is_some_and(|r| r.eq_ignore_ascii_case(&clean_repo));

                                let prev_release_etag = if same_cached_repo {
                                    cached_entry
                                        .as_ref()
                                        .and_then(|e| e.manifest.release_etag.as_deref())
                                } else {
                                    None
                                };

                                match github
                                    .get_repo_latest_release_conditional(
                                        &clean_repo,
                                        prev_release_etag,
                                    )
                                    .await
                                {
                                    Ok(FetchOutcome::Modified {
                                        data: release,
                                        etag: rel_etag,
                                    }) => {
                                        if !release.version.trim().is_empty() {
                                            manifest.version = release.version.clone();
                                        }
                                        if let Some((dl_url, is_inst)) = select_release_asset(
                                            &release,
                                            &clean_repo,
                                            manifest.install_type.as_deref(),
                                            manifest.installer_asset.as_deref(),
                                            &manifest.exe,
                                        ) {
                                            manifest.resolved_download_url = Some(dl_url);
                                            manifest.resolved_is_installer = is_inst;
                                            manifest.release_etag = rel_etag;
                                        } else {
                                            manifest.release_etag = None;
                                        }
                                    }
                                    Ok(FetchOutcome::NotModified) | Err(_) => {
                                        if same_cached_repo {
                                            if let Some(ref prev) = cached_entry {
                                                if prev.manifest.resolved_download_url.is_some() {
                                                    manifest.version = prev.manifest.version.clone();
                                                    manifest.resolved_download_url = prev
                                                        .manifest
                                                        .resolved_download_url
                                                        .clone();
                                                    manifest.resolved_is_installer =
                                                        prev.manifest.resolved_is_installer;
                                                    manifest.release_etag =
                                                        prev.manifest.release_etag.clone();
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        if manifest.is_safe_for_folder(&folder_name) {
                            let prev_manifest = cached_entry.as_ref().map(|c| &c.manifest);
                            resolve_remote_legal_urls(
                                github,
                                &folder_name,
                                &mut manifest,
                                prev_manifest,
                                root_has_license,
                                root_has_notice,
                            )
                            .await;
                        }

                        let mut icon_etag = cached_entry.as_ref().and_then(|c| c.icon_etag.clone());
                        if manifest.is_safe_for_folder(&folder_name) {
                            let app_id = manifest.effective_id(&folder_name);
                            let icon_name = if manifest.icon.trim().is_empty() {
                                "icon.png"
                            } else {
                                manifest.icon.as_str()
                            };
                            let app_dir = local_apps_dir.join(app_id);
                            let has_installed_icon = app_dir.join(icon_name).exists()
                                || app_dir.join("icon.png").exists()
                                || app_dir.join("icon.ico").exists();

                            if !has_installed_icon {
                                if let Some(cache_path) =
                                    cached_icon_path_for(&icons_dir, app_id, icon_name)
                                {
                                    let icon_url = format!(
                                        "{}/{}/{}",
                                        APPS_REPO_RAW,
                                        encode_uri_segment(&folder_name),
                                        encode_uri_segment(icon_name)
                                    );
                                    if let Ok(FetchOutcome::Modified { etag: new_tag, .. }) = github
                                        .download_icon_conditional(
                                            &icon_url,
                                            &cache_path,
                                            icon_etag.as_deref(),
                                        )
                                        .await
                                    {
                                        icon_etag = new_tag;
                                    }
                                }
                            }
                        }

                        Some((folder_name, manifest, etag, icon_etag))
                    }
                })
                .buffer_unordered(CATALOG_FETCH_CONCURRENCY)
                .collect::<Vec<_>>()
                .await
                .into_iter()
                .flatten()
                .filter(|(folder, manifest, _, _)| manifest.is_safe_for_folder(folder))
                .collect();

        let mut next_manifests = HashMap::with_capacity(fetched.len());
        for (folder, manifest, etag, icon_etag) in fetched {
            next_manifests.insert(
                folder.clone(),
                CachedManifestEntry {
                    folder,
                    etag,
                    icon_etag,
                    manifest,
                },
            );
        }

        let mut manifest_list = Vec::with_capacity(next_manifests.len());
        for folder in &safe_folders {
            if let Some(entry) = next_manifests.get(folder) {
                manifest_list.push((folder.clone(), entry.manifest.clone()));
            }
        }

        if !manifest_list.is_empty() {
            cache.folders = safe_folders;
            cache.manifests = next_manifests;
            if cache != prev_cache {
                self.save_catalog_cache(&cache);
            }
            return self.build_app_items(manifest_list, favorites, autostart_apps);
        }

        self.load_cached_apps(favorites, autostart_apps)
    }

    fn build_app_items(
        &self,
        manifest_list: Vec<(String, RemoteManifest)>,
        favorites: &HashSet<String>,
        autostart_apps: &HashSet<String>,
    ) -> Vec<AppItem> {
        let mut resolved_map: HashMap<String, ResolvedInstall> = HashMap::new();
        let mut running_targets: Vec<(String, String, Option<PathBuf>)> = Vec::new();
        for (folder, manifest) in &manifest_list {
            let id = manifest.effective_id(folder);
            if id.is_empty() {
                continue;
            }
            let fallback_exe = (!manifest.exe.is_empty()).then_some(manifest.exe.as_str());
            if let Some(resolved) =
                self.resolve_installed_app(id, fallback_exe, manifest.registry_key.as_deref())
            {
                if check_exe_health(&resolved.exe_path) && !resolved.exe_name.is_empty() {
                    running_targets.push((
                        id.to_string(),
                        resolved.exe_name.clone(),
                        Some(resolved.exe_path.clone()),
                    ));
                }
                resolved_map.insert(id.to_string(), resolved);
            }
        }
        let running_ids = get_running_apps_by_paths(&running_targets);
        let icons_cache_dir = get_icons_cache_dir();

        let mut items: Vec<AppItem> = Vec::with_capacity(manifest_list.len());

        for (folder, manifest) in manifest_list {
            let id = manifest.effective_id(&folder).to_string();
            let name = if manifest.name.trim().is_empty() {
                id.clone()
            } else {
                manifest.name.clone()
            };
            let version = if manifest.version.trim().is_empty() {
                "1.0.0".to_string()
            } else {
                manifest.version.clone()
            };
            let (desc_ru, desc_en) = manifest.resolve_description();
            let (cat_ru, cat_en) = manifest.resolve_category();
            let description = desc_ru
                .clone()
                .or_else(|| desc_en.clone())
                .unwrap_or_default();
            let category = cat_ru
                .clone()
                .or_else(|| cat_en.clone())
                .unwrap_or_else(|| "Разное".to_string());
            let resolved_entry = resolved_map.get(&id);
            let is_standalone = manifest.is_standalone_app(resolved_entry);
            let (license_url, notice_url) = manifest.resolve_legal_urls(&folder);
            let changelog_url = manifest.resolve_changelog_url(&folder);
            let exe = manifest.exe;
            let icon = if manifest.icon.trim().is_empty() {
                "icon.png".to_string()
            } else {
                manifest.icon
            };
            let requires_admin = manifest.requires_admin;
            let author = manifest.author;
            let url = manifest.url;
            let required_hub_version = manifest.min_hub_version;

            let hub_compatible = if let Some(ref req_v) = required_hub_version {
                !is_newer_version(req_v, crate::updater::CURRENT_HUB_VERSION)
            } else {
                true
            };

            let app_dir = self.get_app_dir(&id);
            let mut is_installed = false;
            let mut is_corrupted = false;
            let mut installed_version = None;
            let mut effective_dir = app_dir.clone();

            if let Some(resolved) = resolved_entry {
                is_installed = true;
                installed_version = Some(resolved.installed_version.clone());
                effective_dir = resolved.app_dir.clone();
                if !check_exe_health(&resolved.exe_path) {
                    is_corrupted = true;
                } else if !resolved.is_external && self.read_local_manifest(&id).is_none() {
                    let recovered_manifest = LocalManifest {
                        id: id.clone(),
                        installed_version: version.clone(),
                        exe: resolved.exe_name.clone(),
                    };
                    if let Ok(json) = serde_json::to_string_pretty(&recovered_manifest) {
                        let _ = crate::config::write_file_atomic(
                            &app_dir.join("manifest.json"),
                            json.as_bytes(),
                        );
                    }
                    installed_version = Some(version.clone());
                }
            } else if app_dir.exists() && !exe.is_empty() {
                if let Ok(mut entries) = fs::read_dir(&app_dir) {
                    if entries.next().is_some() {
                        is_installed = true;
                        is_corrupted = true;
                    }
                }
            }

            let has_update = if !is_corrupted {
                if let Some(ref inst_v) = installed_version {
                    is_version_mismatched(&version, inst_v)
                } else {
                    false
                }
            } else {
                false
            };

            let is_running = is_installed && !is_corrupted && running_ids.contains(&id);

            let icon_url = format!(
                "{}/{}/{}",
                APPS_REPO_RAW,
                encode_uri_segment(&folder),
                encode_uri_segment(&icon)
            );
            let local_icon_candidate = if !icon.is_empty() && effective_dir.join(&icon).exists() {
                Some(effective_dir.join(&icon))
            } else if effective_dir.join("icon.png").exists() {
                Some(effective_dir.join("icon.png"))
            } else if effective_dir.join("icon.ico").exists() {
                Some(effective_dir.join("icon.ico"))
            } else if !icon.is_empty() && app_dir.join(&icon).exists() {
                Some(app_dir.join(&icon))
            } else if app_dir.join("icon.png").exists() {
                Some(app_dir.join("icon.png"))
            } else if app_dir.join("icon.ico").exists() {
                Some(app_dir.join("icon.ico"))
            } else {
                find_cached_icon(&icons_cache_dir, &id, &icon)
            };
            let local_icon_path = local_icon_candidate
                .as_ref()
                .map(|path| path.to_string_lossy().to_string());

            let is_favorite = favorites.contains(&id);
            let is_autostart = autostart_apps.contains(&id);

            items.push(AppItem {
                id,
                name,
                version,
                installed_version,
                description,
                category,
                description_en: desc_en,
                category_en: cat_en,
                description_ru: desc_ru,
                category_ru: cat_ru,
                exe,
                icon,
                icon_url,
                local_icon_path,
                requires_admin,
                is_installed,
                is_corrupted,
                is_running,
                has_update,
                is_favorite,
                is_autostart,
                is_standalone,
                folder_name: folder,
                author,
                url,
                license_url,
                notice_url,
                changelog_url,
                hub_compatible,
                required_hub_version,
            });
        }

        items
    }

    pub fn load_local_apps_only(
        &self,
        favorites: &HashSet<String>,
        autostart_apps: &HashSet<String>,
    ) -> Vec<AppItem> {
        let mut items = Vec::new();
        let apps_dir = get_apps_dir();
        let mut local_exes = Vec::new();
        let mut candidate_entries = Vec::new();

        if let Ok(entries) = fs::read_dir(apps_dir) {
            for entry in entries.flatten() {
                if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    let id = entry.file_name().to_string_lossy().to_string();
                    let app_dir = entry.path();
                    let local_manifest = self.read_local_manifest(&id);

                    if let Some(manifest) = local_manifest {
                        let exe_path = app_dir.join(&manifest.exe);
                        let is_healthy = check_exe_health(&exe_path);
                        let is_corrupted = !is_healthy;
                        if is_healthy && !manifest.exe.is_empty() {
                            local_exes.push(manifest.exe.clone());
                        }
                        candidate_entries.push((id, manifest, app_dir, true, is_corrupted));
                    } else {
                        let mut found_exe = None;
                        if let Ok(files) = fs::read_dir(&app_dir) {
                            for f in files.flatten() {
                                if let Ok(ft) = f.file_type() {
                                    if ft.is_file() {
                                        let p = f.path();
                                        if p.extension()
                                            .and_then(|e| e.to_str())
                                            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                                            && check_exe_health(&p)
                                        {
                                            found_exe =
                                                Some(f.file_name().to_string_lossy().to_string());
                                            break;
                                        }
                                    }
                                }
                            }
                        }

                        if let Some(exe_name) = found_exe {
                            let recovered = LocalManifest {
                                id: id.clone(),
                                installed_version: "1.0.0".to_string(),
                                exe: exe_name.clone(),
                            };
                            if let Ok(json) = serde_json::to_string_pretty(&recovered) {
                                let _ = crate::config::write_file_atomic(
                                    &app_dir.join("manifest.json"),
                                    json.as_bytes(),
                                );
                            }
                            local_exes.push(exe_name.clone());
                            candidate_entries.push((id, recovered, app_dir, true, false));
                        } else if let Ok(mut files) = fs::read_dir(&app_dir) {
                            if files.next().is_some() {
                                let dummy = LocalManifest {
                                    id: id.clone(),
                                    installed_version: "unknown".to_string(),
                                    exe: String::new(),
                                };
                                candidate_entries.push((id, dummy, app_dir, true, true));
                            }
                        }
                    }
                }
            }
        }

        let exe_refs: Vec<&str> = local_exes.iter().map(String::as_str).collect();
        let running_set = crate::process::get_running_exes(&exe_refs);

        for (id, manifest, app_dir, is_installed, is_corrupted) in candidate_entries {
            let is_running = is_installed
                && !is_corrupted
                && !manifest.exe.is_empty()
                && running_set.contains(&manifest.exe.to_lowercase());
            let is_favorite = favorites.contains(&id);
            let is_autostart = autostart_apps.contains(&id);
            let local_icon_candidate = if app_dir.join("icon.png").exists() {
                Some(app_dir.join("icon.png"))
            } else if app_dir.join("icon.ico").exists() {
                Some(app_dir.join("icon.ico"))
            } else if !manifest.exe.is_empty()
                && app_dir
                    .join(&manifest.exe)
                    .with_file_name("icon.png")
                    .exists()
            {
                Some(app_dir.join(&manifest.exe).with_file_name("icon.png"))
            } else {
                None
            };
            let local_icon_path = local_icon_candidate
                .as_ref()
                .map(|path| path.to_string_lossy().to_string());

            let desc_ru = if is_corrupted {
                "Исполняемый файл поврежден или заблокирован антивирусом".to_string()
            } else {
                "Локально установленное приложение".to_string()
            };
            let desc_en = if is_corrupted {
                "Executable file is corrupted or blocked by antivirus".to_string()
            } else {
                "Locally installed application".to_string()
            };
            let cat_ru = "Установленные".to_string();
            let cat_en = "Installed".to_string();

            items.push(AppItem {
                id: id.clone(),
                name: id.clone(),
                version: manifest.installed_version.clone(),
                installed_version: Some(manifest.installed_version),
                description: desc_ru.clone(),
                category: cat_ru.clone(),
                description_en: Some(desc_en),
                category_en: Some(cat_en),
                description_ru: Some(desc_ru),
                category_ru: Some(cat_ru),
                exe: manifest.exe,
                icon: "icon.png".to_string(),
                icon_url: String::new(),
                local_icon_path,
                requires_admin: false,
                is_installed,
                is_corrupted,
                is_running,
                has_update: false,
                is_favorite,
                is_autostart,
                is_standalone: false,
                folder_name: id,
                author: None,
                url: None,
                license_url: None,
                notice_url: None,
                changelog_url: None,
                hub_compatible: true,
                required_hub_version: None,
            });
        }
        items
    }

    pub async fn install_or_update<F>(
        &self,
        folder_name: &str,
        app_id: &str,
        exe_name: &str,
        icon_name: &str,
        version: &str,
        progress: F,
    ) -> Result<(), AppError>
    where
        F: Fn(u32, Option<u64>) + Send + Sync + 'static,
    {
        if !is_safe_path_segment(app_id)
            || !is_safe_path_segment(folder_name)
            || !is_safe_path_segment(exe_name)
            || (!icon_name.is_empty() && !is_safe_path_segment(icon_name))
        {
            return Err(AppError::InvalidAppMetadata);
        }

        if !exe_name.to_ascii_lowercase().ends_with(".exe") {
            return Err(AppError::InvalidExeExtension);
        }

        let cached_manifest = self.get_cached_manifest_by_id(app_id);
        let custom_reg_key = cached_manifest
            .as_ref()
            .and_then(|m| m.registry_key.as_deref());
        let resolved_existing =
            self.resolve_installed_app(app_id, Some(exe_name), custom_reg_key);

        let (running_check_exe, running_check_path) = if let Some(ref res) = resolved_existing {
            (
                if !res.exe_name.is_empty() {
                    res.exe_name.clone()
                } else {
                    exe_name.to_string()
                },
                Some(res.exe_path.clone()),
            )
        } else {
            (exe_name.to_string(), None)
        };
        if is_exe_running_at(&running_check_exe, running_check_path.as_deref()) {
            return Err(AppError::CannotInstallWhileRunning);
        }

        let cancel_flag = Arc::new(AtomicBool::new(false));
        {
            let mut tokens = match self.cancel_tokens.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if tokens.contains_key(app_id) {
                return Err(AppError::DownloadAlreadyInProgress);
            }
            tokens.insert(app_id.to_string(), cancel_flag.clone());
        }
        let _cancel_guard = CancelTokenGuard {
            tokens: self.cancel_tokens.clone(),
            app_id: app_id.to_string(),
            token: cancel_flag.clone(),
        };

        let progress_clone = Arc::new(progress);
        progress_clone(5, None);

        let is_fresh_install = resolved_existing.is_none();

        if let Some(ref manifest) = cached_manifest {
            if let Some(ref raw_repo) = manifest.github_repo {
                let clean_repo = normalize_github_repo(raw_repo).ok_or_else(|| {
                    AppError::InvalidGithubRepo {
                        repo: raw_repo.clone(),
                    }
                })?;

                let (dl_url, is_installer, effective_version) =
                    if let Some(ref cached_url) = manifest.resolved_download_url {
                        (
                            cached_url.clone(),
                            manifest.resolved_is_installer,
                            if !manifest.version.trim().is_empty() {
                                manifest.version.clone()
                            } else {
                                version.to_string()
                            },
                        )
                    } else {
                        let rel = match self
                            .github
                            .get_repo_latest_release_conditional(&clean_repo, None)
                            .await?
                        {
                            FetchOutcome::Modified { data, .. } => data,
                            FetchOutcome::NotModified => {
                                return Err(AppError::ReleaseListUnavailable);
                            }
                        };
                        match select_release_asset(
                            &rel,
                            &clean_repo,
                            manifest.install_type.as_deref(),
                            manifest.installer_asset.as_deref(),
                            exe_name,
                        ) {
                            Some((u, is_inst)) => (
                                u,
                                is_inst,
                                if !rel.version.trim().is_empty() {
                                    rel.version
                                } else {
                                    version.to_string()
                                },
                            ),
                            None => {
                                return Err(AppError::ReleaseAssetNotFound { repo: clean_repo });
                            }
                        }
                    };

                if !is_valid_github_release_asset_url(&clean_repo, &dl_url) {
                    return Err(AppError::InvalidDownloadUrl);
                }

                if is_installer {
                    let temp_setup = get_temp_dir().join(format!("{}_setup.exe", app_id));
                    let p1 = progress_clone.clone();
                    let dl_res = self
                        .github
                        .download_file(
                            &dl_url,
                            &temp_setup,
                            move |pct, spd| {
                                let scaled = 5 + ((pct as f64 * 0.80) as u32);
                                p1(scaled, spd);
                            },
                            Some(cancel_flag.clone()),
                        )
                        .await;

                    if let Err(e) = dl_res {
                        let _ = fs::remove_file(&temp_setup);
                        return Err(e);
                    }

                    if cancel_flag.load(Ordering::Relaxed) {
                        let _ = fs::remove_file(&temp_setup);
                        return Err(AppError::DownloadCancelled);
                    }

                    progress_clone(90, None);
                    let is_update = resolved_existing.is_some();
                    let setup_for_run = temp_setup.clone();
                    let install_res = tokio::task::spawn_blocking(move || {
                        let args = installer_args_for_mode(is_update);
                        if is_update {
                            run_silent_installer_and_wait(&setup_for_run, args)
                        } else {
                            run_interactive_installer_and_wait(&setup_for_run, args)
                        }
                    })
                    .await
                    .map_err(|e| AppError::InternalError {
                        details: e.to_string(),
                    })
                    .and_then(|r| r);

                    let _ = fs::remove_file(&temp_setup);
                    install_res?;
                    if resolved_existing.is_none()
                        && self
                            .resolve_installed_app(app_id, Some(exe_name), custom_reg_key)
                            .is_none()
                    {
                        return Err(AppError::InstallCancelled);
                    }
                    progress_clone(100, None);
                    return Ok(());
                } else {
                    let app_dir = self.get_app_dir(app_id);
                    let had_app_dir = app_dir.exists();
                    fs::create_dir_all(&app_dir).map_err(|e| AppError::FileCreateFailed {
                        details: e.to_string(),
                    })?;
                    let exe_dest = app_dir.join(exe_name);
                    let icon_dest = app_dir.join(icon_name);
                    let icon_url = format!(
                        "{}/{}/{}",
                        APPS_REPO_RAW,
                        encode_uri_segment(folder_name),
                        encode_uri_segment(icon_name)
                    );

                    let p1 = progress_clone.clone();
                    let download_res = self
                        .github
                        .download_file(
                            &dl_url,
                            &exe_dest,
                            move |pct, spd| {
                                let scaled = 5 + ((pct as f64 * 0.85) as u32);
                                p1(scaled, spd);
                            },
                            Some(cancel_flag.clone()),
                        )
                        .await;

                    if let Err(e) = download_res {
                        if is_fresh_install && !had_app_dir {
                            let _ = fs::remove_dir(&app_dir);
                        }
                        return Err(e);
                    }

                    if cancel_flag.load(Ordering::Relaxed) {
                        cleanup_cancelled_fresh_install(&app_dir, &exe_dest, is_fresh_install, had_app_dir);
                        return Err(AppError::DownloadCancelled);
                    }

                    if !icon_name.is_empty() {
                        let p2 = progress_clone.clone();
                        let _ = self
                            .github
                            .download_file(
                                &icon_url,
                                &icon_dest,
                                move |pct, _spd| {
                                    let scaled = 90 + ((pct as f64 * 0.08) as u32);
                                    p2(scaled, None);
                                },
                                Some(cancel_flag.clone()),
                            )
                            .await;
                    }
                    if cancel_flag.load(Ordering::Relaxed) {
                        cleanup_cancelled_fresh_install(&app_dir, &exe_dest, is_fresh_install, had_app_dir);
                        return Err(AppError::DownloadCancelled);
                    }
                    if let Err(e) = self
                        .download_app_legal_files(
                            &app_dir,
                            folder_name,
                            Some(manifest),
                            Some(&clean_repo),
                            &cancel_flag,
                        )
                        .await
                    {
                        cleanup_cancelled_fresh_install(&app_dir, &exe_dest, is_fresh_install, had_app_dir);
                        return Err(e);
                    }
                    let local_manifest = LocalManifest {
                        id: app_id.to_string(),
                        installed_version: effective_version,
                        exe: exe_name.to_string(),
                    };
                    let json = serde_json::to_string_pretty(&local_manifest).map_err(|e| {
                        AppError::InternalError {
                            details: e.to_string(),
                        }
                    })?;
                    crate::config::write_file_atomic(
                        &app_dir.join("manifest.json"),
                        json.as_bytes(),
                    )
                    .map_err(|e| AppError::FileWriteFailed {
                        details: e.to_string(),
                    })?;
                    progress_clone(100, None);
                    return Ok(());
                }
            }
        }

        let app_dir = self.get_app_dir(app_id);
        let had_app_dir = app_dir.exists();
        fs::create_dir_all(&app_dir).map_err(|e| AppError::FileCreateFailed {
            details: e.to_string(),
        })?;

        let exe_url = format!(
            "{}/{}/{}",
            APPS_REPO_RAW,
            encode_uri_segment(folder_name),
            encode_uri_segment(exe_name)
        );
        let icon_url = format!(
            "{}/{}/{}",
            APPS_REPO_RAW,
            encode_uri_segment(folder_name),
            encode_uri_segment(icon_name)
        );

        let exe_dest = app_dir.join(exe_name);
        let icon_dest = app_dir.join(icon_name);

        let p1 = progress_clone.clone();

        let download_res = self
            .github
            .download_file(
                &exe_url,
                &exe_dest,
                move |pct, spd| {
                    let scaled = 5 + ((pct as f64 * 0.85) as u32);
                    p1(scaled, spd);
                },
                Some(cancel_flag.clone()),
            )
            .await;

        if let Err(e) = download_res {
            if is_fresh_install && !had_app_dir {
                let _ = fs::remove_dir(&app_dir);
            }
            return Err(e);
        }

        if cancel_flag.load(Ordering::Relaxed) {
            cleanup_cancelled_fresh_install(&app_dir, &exe_dest, is_fresh_install, had_app_dir);
            return Err(AppError::DownloadCancelled);
        }

        if !icon_name.is_empty() {
            let p2 = progress_clone.clone();
            let _ = self
                .github
                .download_file(
                    &icon_url,
                    &icon_dest,
                    move |pct, _spd| {
                        let scaled = 90 + ((pct as f64 * 0.08) as u32);
                        p2(scaled, None);
                    },
                    Some(cancel_flag.clone()),
                )
                .await;
        }

        if cancel_flag.load(Ordering::Relaxed) {
            cleanup_cancelled_fresh_install(&app_dir, &exe_dest, is_fresh_install, had_app_dir);
            return Err(AppError::DownloadCancelled);
        }

        if let Err(e) = self
            .download_app_legal_files(
                &app_dir,
                folder_name,
                cached_manifest.as_ref(),
                None,
                &cancel_flag,
            )
            .await
        {
            cleanup_cancelled_fresh_install(&app_dir, &exe_dest, is_fresh_install, had_app_dir);
            return Err(e);
        }

        let local_manifest = LocalManifest {
            id: app_id.to_string(),
            installed_version: version.to_string(),
            exe: exe_name.to_string(),
        };
        let json = serde_json::to_string_pretty(&local_manifest).map_err(|e| {
            AppError::InternalError {
                details: e.to_string(),
            }
        })?;
        crate::config::write_file_atomic(&app_dir.join("manifest.json"), json.as_bytes())
            .map_err(|e| AppError::FileWriteFailed {
                details: e.to_string(),
            })?;

        progress_clone(100, None);
        Ok(())
    }

    pub fn uninstall_app(&self, app_id: &str) -> Result<(), AppError> {
        if !is_safe_path_segment(app_id) {
            return Err(AppError::InvalidAppId);
        }
        if let Some(resolved) = self.resolve_installed_app_by_id(app_id) {
            if resolved.is_external {
                let Some(ref uninstaller) = resolved.uninstaller else {
                    return Err(AppError::UninstallerNotFound);
                };
                if !uninstaller.exists() {
                    return Err(AppError::UninstallerNotFound);
                }
                run_silent_installer_and_wait(
                    uninstaller,
                    &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"],
                )?;

                for _ in 0..60 {
                    if self.resolve_installed_app_by_id(app_id).is_none() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
                if let Ok(mut cache) = exe_health_cache().lock() {
                    cache.remove(&resolved.exe_path);
                }
            }
        }
        let app_dir = self.get_app_dir(app_id);
        if app_dir.exists() {
            fs::remove_dir_all(&app_dir).map_err(|e| AppError::UninstallDirFailed {
                details: e.to_string(),
            })?;
        }
        Ok(())
    }

    pub fn launch(&self, app_id: &str, requires_admin: bool) -> Result<SpawnedProcess, AppError> {
        if !is_safe_path_segment(app_id) {
            return Err(AppError::InvalidAppId);
        }
        let resolved = self
            .resolve_installed_app_by_id(app_id)
            .ok_or(AppError::AppNotInstalled)?;
        if !is_safe_path_segment(&resolved.exe_name) {
            return Err(AppError::InvalidExeName);
        }
        launch_exe(&resolved.exe_path, requires_admin)
    }

    pub fn kill(&self, app_id: &str) -> Result<usize, AppError> {
        if !is_safe_path_segment(app_id) {
            return Err(AppError::InvalidAppId);
        }
        let resolved = self
            .resolve_installed_app_by_id(app_id)
            .ok_or(AppError::AppNotInstalled)?;
        kill_exe(&resolved.exe_name, Some(&resolved.exe_path))
    }

    async fn download_app_legal_files(
        &self,
        app_dir: &Path,
        folder_name: &str,
        manifest: Option<&RemoteManifest>,
        github_repo: Option<&str>,
        cancel_flag: &Arc<AtomicBool>,
    ) -> Result<(), AppError> {
        let license_file = manifest
            .map(RemoteManifest::effective_license_file)
            .unwrap_or("LICENSE");
        let notice_file = manifest
            .map(RemoteManifest::effective_notice_file)
            .unwrap_or("NOTICE");

        let license_candidates = build_legal_candidates(
            folder_name,
            github_repo,
            license_file,
            "LICENSE",
            true,
        );
        let notice_candidates = build_legal_candidates(
            folder_name,
            github_repo,
            notice_file,
            "NOTICE",
            false,
        );

        let license_dest = app_dir.join(license_file);
        for (raw_url, _) in &license_candidates {
            if self
                .github
                .download_optional_text_file(raw_url, &license_dest, Some(cancel_flag.clone()))
                .await?
            {
                break;
            }
        }

        let notice_dest = app_dir.join(notice_file);
        for (raw_url, _) in &notice_candidates {
            if self
                .github
                .download_optional_text_file(raw_url, &notice_dest, Some(cancel_flag.clone()))
                .await?
            {
                break;
            }
        }

        Ok(())
    }
}

fn build_legal_candidates(
    folder: &str,
    github_repo: Option<&str>,
    file_name: &str,
    root_fallback_file: &str,
    is_license: bool,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let encoded_file = encode_uri_segment(file_name);
    let encoded_folder = encode_uri_segment(folder);

    if let Some(clean_repo) = github_repo.and_then(normalize_github_repo) {
        out.push((
            format!("https://raw.githubusercontent.com/{}/HEAD/{}", clean_repo, encoded_file),
            format!("https://github.com/{}/blob/HEAD/{}", clean_repo, encoded_file),
        ));
        if is_license && file_name.eq_ignore_ascii_case("LICENSE") {
            for alt in ["LICENSE.md", "LICENSE.txt"] {
                out.push((
                    format!("https://raw.githubusercontent.com/{}/HEAD/{}", clean_repo, alt),
                    format!("https://github.com/{}/blob/HEAD/{}", clean_repo, alt),
                ));
            }
        }
        out.push((
            format!("{}/{}/{}", APPS_REPO_RAW, encoded_folder, encoded_file),
            format!("{}/{}/{}", APPS_REPO_BLOB, encoded_folder, encoded_file),
        ));
    } else {
        out.push((
            format!("{}/{}/{}", APPS_REPO_RAW, encoded_folder, encoded_file),
            format!("{}/{}/{}", APPS_REPO_BLOB, encoded_folder, encoded_file),
        ));
        out.push((
            format!("{}/{}", APPS_REPO_RAW, root_fallback_file),
            format!("{}/{}", APPS_REPO_BLOB, root_fallback_file),
        ));
    }

    out
}

fn build_changelog_candidates(
    folder: &str,
    github_repo: Option<&str>,
    file_name: &str,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let encoded_file = encode_uri_segment(file_name);
    let encoded_folder = encode_uri_segment(folder);
    let is_default_name = file_name.eq_ignore_ascii_case("CHANGELOG.md");

    let push_pair = |out: &mut Vec<(String, String)>, raw: String, blob: String| {
        if !out.iter().any(|(existing, _)| existing == &raw) {
            out.push((raw, blob));
        }
    };

    if let Some(clean_repo) = github_repo.and_then(normalize_github_repo) {
        push_pair(
            &mut out,
            format!("https://raw.githubusercontent.com/{}/HEAD/{}", clean_repo, encoded_file),
            format!("https://github.com/{}/blob/HEAD/{}", clean_repo, encoded_file),
        );
        if is_default_name {
            for alt in ["CHANGELOG.MD", "CHANGELOG"] {
                push_pair(
                    &mut out,
                    format!("https://raw.githubusercontent.com/{}/HEAD/{}", clean_repo, alt),
                    format!("https://github.com/{}/blob/HEAD/{}", clean_repo, alt),
                );
            }
        }
        push_pair(
            &mut out,
            format!("{}/{}/{}", APPS_REPO_RAW, encoded_folder, encoded_file),
            format!("{}/{}/{}", APPS_REPO_BLOB, encoded_folder, encoded_file),
        );
        if is_default_name {
            push_pair(
                &mut out,
                format!("{}/{}/CHANGELOG.MD", APPS_REPO_RAW, encoded_folder),
                format!("{}/{}/CHANGELOG.MD", APPS_REPO_BLOB, encoded_folder),
            );
        }
    } else {
        push_pair(
            &mut out,
            format!("{}/{}/{}", APPS_REPO_RAW, encoded_folder, encoded_file),
            format!("{}/{}/{}", APPS_REPO_BLOB, encoded_folder, encoded_file),
        );
        if is_default_name {
            for alt in ["CHANGELOG.MD", "CHANGELOG"] {
                push_pair(
                    &mut out,
                    format!("{}/{}/{}", APPS_REPO_RAW, encoded_folder, alt),
                    format!("{}/{}/{}", APPS_REPO_BLOB, encoded_folder, alt),
                );
            }
        }
    }

    out
}

async fn probe_legal_doc(
    github: &GitHubClient,
    candidates: &[(String, String)],
    root_fallback_raw: &str,
    root_exists: Option<bool>,
    prev_url: Option<&str>,
    prev_checked: bool,
) -> (Option<String>, bool) {
    for (raw_url, blob_url) in candidates {
        let exists = if raw_url == root_fallback_raw {
            root_exists
        } else {
            github.url_exists(raw_url).await
        };
        match exists {
            Some(true) => return (Some(blob_url.clone()), true),
            Some(false) => continue,
            None => return (prev_url.map(str::to_string), prev_checked),
        }
    }
    (None, true)
}

async fn resolve_remote_legal_urls(
    github: &GitHubClient,
    folder: &str,
    manifest: &mut RemoteManifest,
    prev_manifest: Option<&RemoteManifest>,
    root_has_license: Option<bool>,
    root_has_notice: Option<bool>,
) {
    let explicit_license = manifest
        .license_url
        .as_deref()
        .map(str::trim)
        .filter(|u| is_safe_https_url(u))
        .map(str::to_string);
    let explicit_notice = manifest
        .notice_url
        .as_deref()
        .map(str::trim)
        .filter(|u| is_safe_https_url(u))
        .map(str::to_string);
    let explicit_changelog = manifest
        .changelog_url
        .as_deref()
        .map(str::trim)
        .filter(|u| is_safe_https_url(u))
        .map(str::to_string);

    let clean_repo = manifest
        .github_repo
        .as_deref()
        .and_then(normalize_github_repo);
    let lic_candidates = build_legal_candidates(
        folder,
        clean_repo.as_deref(),
        manifest.effective_license_file(),
        "LICENSE",
        true,
    );
    let not_candidates = build_legal_candidates(
        folder,
        clean_repo.as_deref(),
        manifest.effective_notice_file(),
        "NOTICE",
        false,
    );
    let chg_candidates = build_changelog_candidates(
        folder,
        clean_repo.as_deref(),
        manifest.effective_changelog_file(),
    );

    let root_license_raw = format!("{}/LICENSE", APPS_REPO_RAW);
    let root_notice_raw = format!("{}/NOTICE", APPS_REPO_RAW);

    let prev_lic = prev_manifest.and_then(|m| m.resolved_license_url.as_deref());
    let prev_not = prev_manifest.and_then(|m| m.resolved_notice_url.as_deref());
    let prev_checked = prev_manifest.is_some_and(|m| m.resolved_legal_checked);
    let prev_chg = prev_manifest.and_then(|m| m.resolved_changelog_url.as_deref());
    let prev_chg_checked = prev_manifest.is_some_and(|m| m.resolved_changelog_checked);

    let (lic_res, not_res, chg_res) = tokio::join!(
        async {
            if let Some(url) = explicit_license {
                (Some(url), true)
            } else {
                probe_legal_doc(
                    github,
                    &lic_candidates,
                    &root_license_raw,
                    root_has_license,
                    prev_lic,
                    prev_checked,
                )
                .await
            }
        },
        async {
            if let Some(url) = explicit_notice {
                (Some(url), true)
            } else {
                probe_legal_doc(
                    github,
                    &not_candidates,
                    &root_notice_raw,
                    root_has_notice,
                    prev_not,
                    prev_checked,
                )
                .await
            }
        },
        async {
            if let Some(url) = explicit_changelog {
                (Some(url), true)
            } else {
                probe_legal_doc(
                    github,
                    &chg_candidates,
                    "",
                    None,
                    prev_chg,
                    prev_chg_checked,
                )
                .await
            }
        }
    );

    manifest.resolved_license_url = lic_res.0;
    manifest.resolved_notice_url = not_res.0;
    manifest.resolved_legal_checked = lic_res.1 && not_res.1;
    manifest.resolved_changelog_url = chg_res.0;
    manifest.resolved_changelog_checked = chg_res.1;
}

fn cleanup_cancelled_fresh_install(
    app_dir: &Path,
    exe_dest: &Path,
    is_fresh_install: bool,
    had_app_dir: bool,
) {
    if !is_fresh_install {
        return;
    }
    if !had_app_dir {
        let _ = fs::remove_dir_all(app_dir);
    } else {
        let _ = fs::remove_file(exe_dest);
    }
}

pub fn parse_lenient_semver(v: &str) -> Option<semver::Version> {
    let clean = v.trim().trim_start_matches(['v', 'V']);
    if let Ok(ver) = semver::Version::parse(clean) {
        return Some(ver);
    }
    let parts: Vec<&str> = clean.split('.').collect();
    if parts.len() == 2 {
        if let Ok(ver) = semver::Version::parse(&format!("{}.0", clean)) {
            return Some(ver);
        }
    } else if parts.len() == 1 && !clean.is_empty() {
        if let Ok(ver) = semver::Version::parse(&format!("{}.0.0", clean)) {
            return Some(ver);
        }
    }
    None
}

pub fn is_version_mismatched(manifest_ver: &str, installed_ver: &str) -> bool {
    let clean_manifest = manifest_ver.trim().trim_start_matches(['v', 'V']);
    let clean_installed = installed_ver.trim().trim_start_matches(['v', 'V']);

    if let (Some(m), Some(i)) = (
        parse_lenient_semver(clean_manifest),
        parse_lenient_semver(clean_installed),
    ) {
        return m != i;
    }

    clean_manifest != clean_installed
}

pub fn is_newer_version(target: &str, current: &str) -> bool {
    let clean_target = target.trim().trim_start_matches(['v', 'V']);
    let clean_current = current.trim().trim_start_matches(['v', 'V']);

    if let (Some(t), Some(c)) = (
        parse_lenient_semver(clean_target),
        parse_lenient_semver(clean_current),
    ) {
        return t > c;
    }

    clean_target != clean_current
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_remote_manifest_flat_i18n() {
        let json_str = r#"{
            "id": "sample-app",
            "name": "Sample App",
            "version": "1.2.0",
            "category": "Инструменты",
            "category_en": "Tools",
            "category_ru": "Инструменты",
            "description": "Описание",
            "description_en": "Description",
            "description_ru": "Описание",
            "exe": "SampleApp.exe",
            "minHubVersion": "1.0.0"
        }"#;
        let manifest: RemoteManifest = serde_json::from_str(json_str).unwrap();
        assert_eq!(manifest.id, "sample-app");
        assert_eq!(manifest.min_hub_version.as_deref(), Some("1.0.0"));
        assert!(manifest.is_safe_for_folder("Sample App"));

        let (cat_ru, cat_en) = manifest.resolve_category();
        assert_eq!(cat_ru.as_deref(), Some("Инструменты"));
        assert_eq!(cat_en.as_deref(), Some("Tools"));

        let (desc_ru, desc_en) = manifest.resolve_description();
        assert_eq!(desc_ru.as_deref(), Some("Описание"));
        assert_eq!(desc_en.as_deref(), Some("Description"));
    }

    #[test]
    fn test_remote_manifest_nested_dict_i18n() {
        let json_str = r#"{
            "categories": { "ru": "Система", "en": "System" },
            "descriptions": { "ru": "Восстановление системы", "en": "System recovery" }
        }"#;
        let manifest: RemoteManifest = serde_json::from_str(json_str).unwrap();
        let (cat_ru, cat_en) = manifest.resolve_category();
        assert_eq!(cat_ru.as_deref(), Some("Система"));
        assert_eq!(cat_en.as_deref(), Some("System"));

        let (desc_ru, desc_en) = manifest.resolve_description();
        assert_eq!(desc_ru.as_deref(), Some("Восстановление системы"));
        assert_eq!(desc_en.as_deref(), Some("System recovery"));
    }

    #[test]
    fn test_remote_manifest_nested_object_i18n() {
        let json_str = r#"{
            "category": { "ru": "Автоматизация", "en": "Automation" },
            "description": { "ru": "Сортировка файлов", "en": "File sorting" }
        }"#;
        let manifest: RemoteManifest = serde_json::from_str(json_str).unwrap();
        let (cat_ru, cat_en) = manifest.resolve_category();
        assert_eq!(cat_ru.as_deref(), Some("Автоматизация"));
        assert_eq!(cat_en.as_deref(), Some("Automation"));

        let (desc_ru, desc_en) = manifest.resolve_description();
        assert_eq!(desc_ru.as_deref(), Some("Сортировка файлов"));
        assert_eq!(desc_en.as_deref(), Some("File sorting"));
    }

    #[test]
    fn test_remote_manifest_legacy_fallback_and_safety() {
        let json_str = r#"{
            "category": "Инструменты",
            "description": "Только русское описание",
            "exe": "../evil.exe"
        }"#;
        let manifest: RemoteManifest = serde_json::from_str(json_str).unwrap();
        let (cat_ru, cat_en) = manifest.resolve_category();
        assert_eq!(cat_ru.as_deref(), Some("Инструменты"));
        assert_eq!(cat_en.as_deref(), Some("Tools"));

        let (desc_ru, desc_en) = manifest.resolve_description();
        assert_eq!(desc_ru.as_deref(), Some("Только русское описание"));
        assert_eq!(desc_en, None);

        assert!(!manifest.is_safe_for_folder("safe_folder"));
    }

    #[test]
    fn test_catalog_cache_roundtrip() {
        let mut cache = CatalogCache {
            index_etag: Some("\"abc123\"".to_string()),
            folders: vec!["SampleApp".to_string()],
            manifests: HashMap::new(),
        };
        cache.manifests.insert(
            "SampleApp".to_string(),
            CachedManifestEntry {
                folder: "SampleApp".to_string(),
                etag: Some("\"m1\"".to_string()),
                icon_etag: Some("\"i1\"".to_string()),
                manifest: RemoteManifest {
                    id: "sample-app".to_string(),
                    name: "Sample App".to_string(),
                    version: "1.1.0".to_string(),
                    exe: "SampleApp.exe".to_string(),
                    ..RemoteManifest::default()
                },
            },
        );
        let serialized = serde_json::to_string(&cache).unwrap();
        let restored: CatalogCache = serde_json::from_str(&serialized).unwrap();
        assert_eq!(restored.index_etag.as_deref(), Some("\"abc123\""));
        assert_eq!(restored.folders, vec!["SampleApp"]);
        assert_eq!(
            restored
                .manifests
                .get("SampleApp")
                .map(|e| e.manifest.version.as_str()),
            Some("1.1.0")
        );
    }

    #[test]
    fn test_semver_helpers() {
        assert_eq!(
            parse_lenient_semver("v1.2").unwrap(),
            semver::Version::new(1, 2, 0)
        );
        assert_eq!(
            parse_lenient_semver("V1.2.3").unwrap(),
            semver::Version::new(1, 2, 3)
        );
        assert_eq!(
            parse_lenient_semver("2").unwrap(),
            semver::Version::new(2, 0, 0)
        );
        assert!(is_newer_version("1.2.0", "1.1.9"));
        assert!(is_newer_version("V1.2.0", "v1.1.9"));
        assert!(!is_newer_version("1.0.0", "1.0.0"));
        assert!(!is_newer_version("V1.0.0", "v1.0.0"));
        assert!(is_version_mismatched("1.2.0", "1.1.0"));
        assert!(!is_version_mismatched("v1.2", "1.2.0"));
        assert!(!is_version_mismatched("V1.2", "1.2.0"));
    }

    #[test]
    fn test_cancel_token_guard_only_removes_matching_arc() {
        let tokens = Arc::new(StdMutex::new(HashMap::new()));
        let first = Arc::new(AtomicBool::new(false));
        let second = Arc::new(AtomicBool::new(false));

        {
            let mut map = tokens.lock().unwrap();
            map.insert("demo".to_string(), first.clone());
        }

        let guard = CancelTokenGuard {
            tokens: tokens.clone(),
            app_id: "demo".to_string(),
            token: first.clone(),
        };

        {
            let mut map = tokens.lock().unwrap();
            map.insert("demo".to_string(), second.clone());
        }

        drop(guard);
        let map = tokens.lock().unwrap();
        assert!(map.get("demo").is_some_and(|t| Arc::ptr_eq(t, &second)));
    }

    #[cfg(windows)]
    #[test]
    fn test_expand_env_wide_expands_system_root() {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        let input: Vec<u16> = OsStr::new(r"%SystemRoot%\System32")
            .encode_wide()
            .chain(Some(0))
            .collect();
        let mut expanded = expand_env_wide(&input);
        while expanded.last() == Some(&0) {
            expanded.pop();
        }
        let s = String::from_utf16_lossy(&expanded);
        assert!(!s.contains("%SystemRoot%"));
        assert!(s.to_ascii_lowercase().ends_with(r"\system32"));
    }

    #[test]
    fn test_is_safe_path_segment() {
        assert!(is_safe_path_segment("sample-tool"));
        assert!(is_safe_path_segment("SampleTool.exe"));
        assert!(is_safe_path_segment("icon.png"));
        assert!(is_safe_path_segment("My App 1.0"));

        assert!(!is_safe_path_segment(""));
        assert!(!is_safe_path_segment("."));
        assert!(!is_safe_path_segment(".."));
        assert!(!is_safe_path_segment("../secret"));
        assert!(!is_safe_path_segment("..\\..\\Startup\\app.exe"));
        assert!(!is_safe_path_segment("C:\\Windows\\System32\\cmd.exe"));
        assert!(!is_safe_path_segment("folder/file.exe"));
        assert!(!is_safe_path_segment("bad:stream.exe"));
        assert!(!is_safe_path_segment("trailingdot."));
    }

    #[test]
    fn test_valid_hub_update_url() {
        assert!(crate::updater::is_valid_hub_update_url(
            "https://github.com/foidy/FoidyHub/releases/download/v1.0.1/FoidyHubSetup.exe"
        ));
        assert!(!crate::updater::is_valid_hub_update_url(
            "https://github.com/other/repo/releases/download/v1.0.1/FoidyHubSetup.exe"
        ));
        assert!(!crate::updater::is_valid_hub_update_url(
            "http://github.com/foidy/FoidyHub/releases/download/v1.0.1/FoidyHubSetup.exe"
        ));
    }

    #[test]
    fn test_external_github_repo_manifest_and_registry_safety() {
        let json_str = r#"{
            "id": "demo-app",
            "name": "Demo App",
            "version": "1.0.0",
            "exe": "DemoApp.exe",
            "icon": "icon.ico",
            "github_repo": "foidy/demo-app",
            "install_type": "installer",
            "installer_asset": "DemoAppSetup.exe"
        }"#;
        let m: RemoteManifest = serde_json::from_str(json_str).unwrap();
        assert!(m.is_safe_for_folder("Demo App"));
        assert_eq!(m.github_repo.as_deref(), Some("foidy/demo-app"));
        assert_eq!(m.install_type.as_deref(), Some("installer"));

        assert!(is_safe_registry_subkey(r"Software\FoidyTechnologies\Apps\demo-app"));
        assert!(!is_safe_registry_subkey(r"SYSTEM\CurrentControlSet"));
        assert!(!is_safe_registry_subkey(r"Software\..\Invalid"));
    }

    #[test]
    fn test_in_memory_catalog_cache_and_registry_keys_snapshot() {
        let mgr = AppManager::new();
        let mut cache = CatalogCache {
            index_etag: Some("\"etag-mem\"".to_string()),
            folders: vec!["DemoApp".to_string()],
            manifests: HashMap::new(),
        };
        cache.manifests.insert(
            "DemoApp".to_string(),
            CachedManifestEntry {
                folder: "DemoApp".to_string(),
                etag: Some("\"m-etag\"".to_string()),
                icon_etag: Some("\"icon-etag\"".to_string()),
                manifest: RemoteManifest {
                    id: "demo-app".to_string(),
                    name: "Demo App".to_string(),
                    version: "1.0.0".to_string(),
                    exe: "DemoApp.exe".to_string(),
                    registry_key: Some(r"Software\FoidyTechnologies\Apps\demo-app".to_string()),
                    ..RemoteManifest::default()
                },
            },
        );
        {
            let mut guard = mgr.catalog_cache.write().unwrap();
            *guard = cache;
        }

        let reg_keys = mgr.get_registry_keys_snapshot();
        assert_eq!(
            reg_keys.get("demo-app").map(String::as_str),
            Some(r"Software\FoidyTechnologies\Apps\demo-app")
        );
        assert_eq!(
            mgr.get_cached_manifest_by_id("demo-app")
                .map(|m| m.exe),
            Some("DemoApp.exe".to_string())
        );
    }

    #[test]
    fn test_cached_icon_path_and_lookup() {
        assert_eq!(cached_icon_extension("icon.PNG"), "png");
        assert_eq!(cached_icon_extension("app.ico"), "ico");
        assert_eq!(cached_icon_extension("logo.webp"), "webp");
        assert_eq!(cached_icon_extension("invalid.exe"), "png");
        assert_eq!(cached_icon_extension("noext"), "png");

        let dir = std::env::temp_dir().join(format!("foidyhub_icon_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let icon_file = dir.join("sample-app.ico");
        fs::write(&icon_file, b"ico").expect("write cached icon");

        assert!(cached_icon_path_for(&dir, "../escape", "icon.png").is_none());
        assert_eq!(
            cached_icon_path_for(&dir, "sample-app", "icon.ico"),
            Some(icon_file.clone())
        );
        assert_eq!(find_cached_icon(&dir, "sample-app", "icon.png"), Some(icon_file));
        assert!(find_cached_icon(&dir, "missing", "icon.png").is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_installer_args_silent_on_update_and_interactive_on_fresh_install() {
        let update_args = installer_args_for_mode(true);
        assert!(update_args.contains(&"/VERYSILENT"));
        assert!(update_args.contains(&"/SUPPRESSMSGBOXES"));
        assert!(update_args.contains(&"/NORESTART"));
        assert!(update_args.contains(&"/CLOSEAPPLICATIONS"));

        let fresh_args = installer_args_for_mode(false);
        assert!(!fresh_args.contains(&"/VERYSILENT"));
        assert!(fresh_args.contains(&"/NORESTART"));
        assert!(fresh_args.contains(&"/CLOSEAPPLICATIONS"));
    }

    #[test]
    fn test_is_standalone_app_auto_detection_and_override() {
        let portable = RemoteManifest {
            id: "aligna".to_string(),
            name: "Foidy Aligna".to_string(),
            exe: "FoidyAligna.exe".to_string(),
            ..RemoteManifest::default()
        };
        assert!(!portable.is_standalone_app(None));

        let by_install_type = RemoteManifest {
            install_type: Some("installer".to_string()),
            ..portable.clone()
        };
        assert!(by_install_type.is_standalone_app(None));

        let by_installer_asset = RemoteManifest {
            installer_asset: Some("FoidyOpenWay_Setup.exe".to_string()),
            ..portable.clone()
        };
        assert!(by_installer_asset.is_standalone_app(None));

        let by_resolved_installer = RemoteManifest {
            resolved_is_installer: true,
            ..portable.clone()
        };
        assert!(by_resolved_installer.is_standalone_app(None));

        let by_registry_key = RemoteManifest {
            registry_key: Some(r"Software\FoidyTechnologies\Apps\openway".to_string()),
            ..portable.clone()
        };
        assert!(by_registry_key.is_standalone_app(None));

        let external_install = ResolvedInstall {
            app_dir: PathBuf::from("C:\\Program Files\\OpenWay"),
            exe_name: "FoidyOpenWay.exe".to_string(),
            exe_path: PathBuf::from("C:\\Program Files\\OpenWay\\FoidyOpenWay.exe"),
            installed_version: "1.0.1".to_string(),
            uninstaller: None,
            is_external: true,
        };
        assert!(portable.is_standalone_app(Some(&external_install)));

        let forced_false = RemoteManifest {
            install_type: Some("installer".to_string()),
            standalone: Some(false),
            ..portable.clone()
        };
        assert!(!forced_false.is_standalone_app(Some(&external_install)));

        let forced_true = RemoteManifest {
            standalone: Some(true),
            ..portable
        };
        assert!(forced_true.is_standalone_app(None));
    }

    #[test]
    fn test_legal_candidates_and_manifest_resolution() {
        let portable_lic =
            build_legal_candidates("Foidy Aligna", None, "LICENSE", "LICENSE", true);
        assert_eq!(portable_lic.len(), 2);
        assert_eq!(
            portable_lic[0].1,
            format!("{}/Foidy%20Aligna/LICENSE", APPS_REPO_BLOB)
        );
        assert_eq!(portable_lic[1].1, format!("{}/LICENSE", APPS_REPO_BLOB));

        let standalone_lic =
            build_legal_candidates("Foidy OpenWay", Some("foidy/OpenWay"), "LICENSE", "LICENSE", true);
        assert_eq!(
            standalone_lic[0].1,
            "https://github.com/foidy/OpenWay/blob/HEAD/LICENSE"
        );
        assert_eq!(
            standalone_lic[1].1,
            "https://github.com/foidy/OpenWay/blob/HEAD/LICENSE.md"
        );

        let mut m = RemoteManifest {
            id: "aligna".to_string(),
            name: "Foidy Aligna".to_string(),
            exe: "FoidyAligna.exe".to_string(),
            ..RemoteManifest::default()
        };
        assert!(m.is_safe_for_folder("Foidy Aligna"));
        let (lic, not) = m.resolve_legal_urls("Foidy Aligna");
        assert_eq!(lic.as_deref(), Some("https://github.com/foidy/FoidyHubApps/blob/main/LICENSE"));
        assert_eq!(not.as_deref(), Some("https://github.com/foidy/FoidyHubApps/blob/main/NOTICE"));

        m.resolved_legal_checked = true;
        m.resolved_license_url =
            Some("https://github.com/foidy/FoidyHubApps/blob/main/LICENSE".to_string());
        m.resolved_notice_url = None;
        let (lic2, not2) = m.resolve_legal_urls("Foidy Aligna");
        assert!(lic2.is_some());
        assert!(not2.is_none());

        let bad_url_manifest = RemoteManifest {
            id: "bad".to_string(),
            exe: "Bad.exe".to_string(),
            license_url: Some("javascript:alert(1)".to_string()),
            ..RemoteManifest::default()
        };
        assert!(!bad_url_manifest.is_safe_for_folder("Bad"));

        let bad_file_manifest = RemoteManifest {
            id: "bad".to_string(),
            exe: "Bad.exe".to_string(),
            notice_file: Some("../NOTICE".to_string()),
            ..RemoteManifest::default()
        };
        assert!(!bad_file_manifest.is_safe_for_folder("Bad"));
    }

    #[test]
    fn test_changelog_candidates_and_resolution() {
        let portable = build_changelog_candidates("Foidy Aligna", None, "CHANGELOG.md");
        assert_eq!(
            portable[0].1,
            format!("{}/Foidy%20Aligna/CHANGELOG.md", APPS_REPO_BLOB)
        );
        assert!(portable
            .iter()
            .all(|(_, blob)| blob.contains("/Foidy%20Aligna/")));

        let standalone =
            build_changelog_candidates("Foidy OpenWay", Some("foidy/OpenWay"), "CHANGELOG.md");
        assert_eq!(
            standalone[0].1,
            "https://github.com/foidy/OpenWay/blob/HEAD/CHANGELOG.md"
        );

        let mut m = RemoteManifest {
            id: "aligna".to_string(),
            name: "Foidy Aligna".to_string(),
            exe: "FoidyAligna.exe".to_string(),
            ..RemoteManifest::default()
        };
        assert!(m.resolve_changelog_url("Foidy Aligna").is_none());

        m.resolved_changelog_checked = true;
        m.resolved_changelog_url = Some(format!("{}/Foidy%20Aligna/CHANGELOG.md", APPS_REPO_BLOB));
        assert_eq!(
            m.resolve_changelog_url("Foidy Aligna").as_deref(),
            Some("https://github.com/foidy/FoidyHubApps/blob/main/Foidy%20Aligna/CHANGELOG.md")
        );

        let bad_chg_url = RemoteManifest {
            id: "bad".to_string(),
            exe: "Bad.exe".to_string(),
            changelog_url: Some("javascript:alert(1)".to_string()),
            ..RemoteManifest::default()
        };
        assert!(!bad_chg_url.is_safe_for_folder("Bad"));

        let bad_chg_file = RemoteManifest {
            id: "bad".to_string(),
            exe: "Bad.exe".to_string(),
            changelog_file: Some("../CHANGELOG.md".to_string()),
            ..RemoteManifest::default()
        };
        assert!(!bad_chg_file.is_safe_for_folder("Bad"));
    }
}
