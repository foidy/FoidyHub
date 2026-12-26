use crate::config::get_temp_dir;
use crate::error::AppError;
use crate::github::GitHubClient;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

pub const CURRENT_HUB_VERSION: &str = env!("CARGO_PKG_VERSION");

fn get_shared_github_client() -> &'static GitHubClient {
    static CLIENT: OnceLock<GitHubClient> = OnceLock::new();
    CLIENT.get_or_init(GitHubClient::new)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HubUpdateInfo {
    pub has_update: bool,
    pub is_downgrade: bool,
    pub current_version: String,
    pub latest_version: String,
    pub release_notes: String,
    pub download_url: Option<String>,
    pub is_installer: bool,
    pub release_page_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HubUpdateProgressEvent {
    pub stage: String,
    pub percent: u32,
    pub speed_bps: Option<u64>,
}

fn is_setup_asset_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".exe")
        && (lower.contains("setup")
            || lower.contains("installer")
            || lower.contains("install"))
}

fn select_hub_asset(assets: &[serde_json::Value]) -> Option<(String, bool)> {
    for asset in assets {
        if let Some(name) = asset.get("name").and_then(|v| v.as_str()) {
            if is_setup_asset_name(name) {
                if let Some(url) = asset
                    .get("browser_download_url")
                    .and_then(|v| v.as_str())
                {
                    if is_valid_hub_update_url(url) {
                        return Some((url.to_string(), true));
                    }
                }
            }
        }
    }

    for asset in assets {
        if let Some(name) = asset.get("name").and_then(|v| v.as_str()) {
            if name.to_ascii_lowercase().ends_with(".exe") {
                if let Some(url) = asset
                    .get("browser_download_url")
                    .and_then(|v| v.as_str())
                {
                    if is_valid_hub_update_url(url) {
                        return Some((url.to_string(), false));
                    }
                }
            }
        }
    }

    None
}

pub fn is_valid_hub_release_page_url(url: &str) -> bool {
    let trimmed = url.trim();
    let Ok(parsed) = reqwest::Url::parse(trimmed) else {
        return false;
    };
    if parsed.scheme() != "https"
        || parsed.host_str().map(str::to_ascii_lowercase).as_deref() != Some("github.com")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
    {
        return false;
    }
    let Some(segments) = parsed.path_segments() else {
        return false;
    };
    let segs: Vec<&str> = segments.collect();
    segs.len() >= 3
        && segs[0].eq_ignore_ascii_case("foidy")
        && segs[1].eq_ignore_ascii_case("FoidyHub")
        && segs[2].eq_ignore_ascii_case("releases")
}

fn build_hub_update_info(
    raw_tag: &str,
    current_version: &str,
    release_notes: String,
    download_asset: Option<(String, bool)>,
    release_page_url: Option<&str>,
) -> HubUpdateInfo {
    let tag_name = raw_tag
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();

    let (download_url, is_installer) = match download_asset {
        Some((url, is_inst)) => (Some(url), is_inst),
        None => (None, true),
    };

    let has_update = !tag_name.is_empty()
        && crate::app_manager::is_newer_version(&tag_name, current_version)
        && download_url.is_some();
    let is_downgrade = is_older(&tag_name, current_version);

    let safe_page_url = release_page_url
        .filter(|u| is_valid_hub_release_page_url(u))
        .map(str::to_string)
        .unwrap_or_else(|| "https://github.com/foidy/FoidyHub/releases/latest".to_string());

    HubUpdateInfo {
        has_update,
        is_downgrade,
        current_version: current_version.to_string(),
        latest_version: tag_name,
        release_notes: release_notes.trim().to_string(),
        download_url,
        is_installer,
        release_page_url: safe_page_url,
    }
}

pub async fn check_hub_update() -> Result<HubUpdateInfo, AppError> {
    let client = get_shared_github_client();
    let release = client.get_hub_latest_release().await?;

    let raw_tag = release
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let release_notes = release
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let release_page_url = release.get("html_url").and_then(|v| v.as_str());

    let download_asset = release
        .get("assets")
        .and_then(|v| v.as_array())
        .and_then(|assets| select_hub_asset(assets));

    Ok(build_hub_update_info(
        raw_tag,
        CURRENT_HUB_VERSION,
        release_notes,
        download_asset,
        release_page_url,
    ))
}

fn is_older(remote: &str, current: &str) -> bool {
    let r = remote.trim().trim_start_matches(['v', 'V']);
    let c = current.trim().trim_start_matches(['v', 'V']);
    if r.is_empty() {
        return false;
    }
    if let (Some(rv), Some(cv)) = (
        crate::app_manager::parse_lenient_semver(r),
        crate::app_manager::parse_lenient_semver(c),
    ) {
        return rv < cv;
    }
    false
}

pub fn is_valid_hub_update_url(url: &str) -> bool {
    crate::github::is_valid_github_release_asset_url("foidy/FoidyHub", url)
}

pub fn url_looks_like_installer(url: &str) -> bool {
    url.trim()
        .rsplit('/')
        .next()
        .is_some_and(is_setup_asset_name)
}

fn is_valid_pe_header(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if meta.len() < 16_384 {
        return false;
    }
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 2];
    f.read_exact(&mut magic).is_ok() && &magic == b"MZ"
}

pub async fn download_hub_installer<F>(
    url: &str,
    is_installer: bool,
    progress: F,
) -> Result<String, AppError>
where
    F: Fn(HubUpdateProgressEvent) + Send + Sync + 'static,
{
    if !is_valid_hub_update_url(url) {
        return Err(AppError::InvalidHubUpdateUrl);
    }
    let client = get_shared_github_client();
    let filename = if is_installer {
        "FoidyHubSetup_Update.exe"
    } else {
        "FoidyHub_Portable_Update.exe"
    };
    let temp_file = get_temp_dir().join(filename);
    let progress = std::sync::Arc::new(progress);
    let progress_dl = progress.clone();

    progress(HubUpdateProgressEvent {
        stage: "downloading".to_string(),
        percent: 1,
        speed_bps: None,
    });

    client
        .download_file(
            url.trim(),
            &temp_file,
            move |pct, spd| {
                let scaled = ((pct as f64) * 0.94).round() as u32;
                progress_dl(HubUpdateProgressEvent {
                    stage: "downloading".to_string(),
                    percent: scaled.clamp(1, 94),
                    speed_bps: spd,
                });
            },
            None,
        )
        .await?;

    if !is_valid_pe_header(&temp_file) {
        let _ = fs::remove_file(&temp_file);
        return Err(AppError::DownloadStreamFailed {
            details: "Corrupted or incomplete executable".to_string(),
        });
    }

    progress(HubUpdateProgressEvent {
        stage: "installing".to_string(),
        percent: 98,
        speed_bps: None,
    });

    Ok(temp_file.to_string_lossy().to_string())
}

#[cfg(windows)]
pub fn run_hub_installer(installer_path: &str, is_installer: bool) -> Result<(), AppError> {
    if !is_installer {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let current_exe = std::env::current_exe().map_err(|e| AppError::InstallerLaunchFailed {
            details: e.to_string(),
        })?;
        let pid = std::process::id();
        let helper_path = std::env::temp_dir().join(format!("foidy_hub_selfupdate_{pid}.cmd"));
        let script = format!(
            "@echo off\r\nchcp 65001 >nul\r\nset \"SRC={}\"\r\nset \"DST={}\"\r\nfor /L %%i in (1,1,40) do (\r\n  tasklist /FI \"PID eq {pid}\" 2>nul | find \"{pid}\" >nul\r\n  if errorlevel 1 goto :replace\r\n  ping -n 2 127.0.0.1 >nul\r\n)\r\n:replace\r\nfor /L %%j in (1,1,15) do (\r\n  copy /y \"%SRC%\" \"%DST%\" >nul 2>nul\r\n  if not errorlevel 1 goto :launch\r\n  ping -n 2 127.0.0.1 >nul\r\n)\r\n:launch\r\ndel /f /q \"%SRC%\" >nul 2>nul\r\nstart \"\" \"%DST%\" --updated\r\ndel /f /q \"%~f0\" >nul 2>nul\r\n",
            installer_path,
            current_exe.display()
        );
        fs::write(&helper_path, script.as_bytes()).map_err(|e| AppError::FileWriteFailed {
            details: e.to_string(),
        })?;

        std::process::Command::new("cmd.exe")
            .args(["/C", &helper_path.to_string_lossy()])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| AppError::InstallerLaunchFailed {
                details: e.to_string(),
            })?;
        return Ok(());
    }

    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_CANCELLED};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    let path_wide: Vec<u16> = OsStr::new(installer_path)
        .encode_wide()
        .chain(Some(0))
        .collect();
    let params_wide: Vec<u16> = OsStr::new(
        "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS /FORCECLOSEAPPLICATIONS /RELAUNCH=1",
    )
    .encode_wide()
    .chain(Some(0))
    .collect();
    let verb_open: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();

    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI,
        lpVerb: PCWSTR(verb_open.as_ptr()),
        lpFile: PCWSTR(path_wide.as_ptr()),
        lpParameters: PCWSTR(params_wide.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };

    unsafe {
        if ShellExecuteExW(&mut sei).is_err() {
            let verb_runas: Vec<u16> = OsStr::new("runas").encode_wide().chain(Some(0)).collect();
            let mut sei_elevated = SHELLEXECUTEINFOW {
                cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_FLAG_NO_UI,
                lpVerb: PCWSTR(verb_runas.as_ptr()),
                lpFile: PCWSTR(path_wide.as_ptr()),
                lpParameters: PCWSTR(params_wide.as_ptr()),
                nShow: SW_HIDE.0,
                ..Default::default()
            };
            if let Err(err) = ShellExecuteExW(&mut sei_elevated) {
                let code = err.code();
                if code == ERROR_CANCELLED.into() || code == ERROR_ACCESS_DENIED.into() {
                    return Err(AppError::HubInstallerCancelled);
                }
                return Err(AppError::HubInstallerLaunchFailed {
                    code: code.0 as isize,
                });
            }
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn run_hub_installer(_installer_path: &str, _is_installer: bool) -> Result<(), AppError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_hub_version_matches_cargo_package_version() {
        assert_eq!(CURRENT_HUB_VERSION, env!("CARGO_PKG_VERSION"));
        assert!(!CURRENT_HUB_VERSION.is_empty());
    }

    #[test]
    fn build_hub_update_info_rejects_downgrades_and_handles_uppercase_v() {
        let dl = Some((
            "https://github.com/foidy/FoidyHub/releases/download/v1.0.0/FoidyHubSetup.exe"
                .to_string(),
            true,
        ));

        let newer = build_hub_update_info(
            "V1.2.0",
            "1.0.0",
            "### Добавлено\n- Тест".to_string(),
            dl.clone(),
            Some("https://github.com/foidy/FoidyHub/releases/tag/v1.2.0"),
        );
        assert!(newer.has_update);
        assert!(!newer.is_downgrade);
        assert!(newer.is_installer);
        assert_eq!(newer.latest_version, "1.2.0");
        assert_eq!(
            newer.release_page_url,
            "https://github.com/foidy/FoidyHub/releases/tag/v1.2.0"
        );

        let same = build_hub_update_info("v1.0.0", "1.0.0", String::new(), dl.clone(), None);
        assert!(!same.has_update);
        assert!(!same.is_downgrade);

        let older = build_hub_update_info("v0.9.5", "1.0.0", String::new(), dl.clone(), None);
        assert!(!older.has_update);
        assert!(older.is_downgrade);

        let no_asset = build_hub_update_info("v2.0.0", "1.0.0", String::new(), None, None);
        assert!(!no_asset.has_update);
        assert!(!no_asset.is_downgrade);
    }

    #[test]
    fn select_hub_asset_prefers_setup_and_handles_portable_fallback() {
        let both = vec![
            serde_json::json!({
                "name": "FoidyHub.exe",
                "browser_download_url": "https://github.com/foidy/FoidyHub/releases/download/v1.1.0/FoidyHub.exe"
            }),
            serde_json::json!({
                "name": "FoidyHubSetup.exe",
                "browser_download_url": "https://github.com/foidy/FoidyHub/releases/download/v1.1.0/FoidyHubSetup.exe"
            }),
        ];
        assert_eq!(
            select_hub_asset(&both),
            Some((
                "https://github.com/foidy/FoidyHub/releases/download/v1.1.0/FoidyHubSetup.exe"
                    .to_string(),
                true
            ))
        );

        let portable_only = vec![serde_json::json!({
            "name": "FoidyHub.EXE",
            "browser_download_url": "https://github.com/foidy/FoidyHub/releases/download/v1.1.0/FoidyHub.EXE"
        })];
        assert_eq!(
            select_hub_asset(&portable_only),
            Some((
                "https://github.com/foidy/FoidyHub/releases/download/v1.1.0/FoidyHub.EXE"
                    .to_string(),
                false
            ))
        );
    }

    #[test]
    fn is_valid_hub_update_url_and_release_page_validation() {
        assert!(is_valid_hub_update_url(
            "https://github.com/foidy/FoidyHub/releases/download/v1.0.1/FoidyHubSetup.exe"
        ));
        assert!(is_valid_hub_update_url(
            "https://github.com/foidy/FoidyHub/releases/download/V1.0.1/FoidyHubSetup.EXE"
        ));
        assert!(!is_valid_hub_update_url(
            "https://github.com/foidy/FoidyHub/releases/download/../../../attacker/repo/releases/download/v1/evil.exe"
        ));
        assert!(!is_valid_hub_update_url(
            "https://github.com/foidy/FoidyHub/releases/download/v1.0.1/%2e%2e/evil.exe"
        ));
        assert!(!is_valid_hub_update_url(
            "https://github.com/foidy/FoidyHub/releases/download/v1.0.1/FoidyHubSetup.exe?token=1"
        ));
        assert!(!is_valid_hub_update_url(
            "https://github.com/foidy/FoidyHub/releases/download/v1.0.1/FoidyHubSetup.exe#frag"
        ));
        assert!(!is_valid_hub_update_url(
            "https://github.com/foidy/FoidyHub/releases/download/v1.0.1/nested/FoidyHubSetup.exe"
        ));
        assert!(is_valid_hub_release_page_url(
            "https://github.com/foidy/FoidyHub/releases/tag/v1.0.1"
        ));
        assert!(!is_valid_hub_release_page_url(
            "https://evil.example.com/releases"
        ));
    }
}
