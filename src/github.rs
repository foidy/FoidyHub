use crate::app_manager::RemoteManifest;
use crate::error::AppError;
use futures_util::StreamExt;
use reqwest::header::{ETAG, IF_NONE_MATCH};
use reqwest::{Client, StatusCode};
use serde_json::Value;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const APPS_REPO_RAW: &str = "https://raw.githubusercontent.com/foidy/FoidyHubApps/main";
pub const APPS_REPO_BLOB: &str = "https://github.com/foidy/FoidyHubApps/blob/main";
pub const HUB_REPO_API: &str = "https://api.github.com/repos/foidy/FoidyHub";

pub fn is_safe_https_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return false;
    }
    let Ok(parsed) = reqwest::Url::parse(trimmed) else {
        return false;
    };
    parsed.scheme() == "https"
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed.host_str().is_some_and(|h| !h.is_empty())
}

#[derive(Debug, Clone)]
pub struct GitHubReleaseAsset {
    pub name: String,
    pub download_url: String,
}

#[derive(Debug, Clone)]
pub struct GitHubReleaseInfo {
    pub version: String,
    pub assets: Vec<GitHubReleaseAsset>,
}

pub fn normalize_github_repo(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    if s.is_empty() {
        return None;
    }
    for prefix in [
        "https://github.com/",
        "http://github.com/",
        "github.com/",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
            break;
        }
    }
    let s = s.trim_matches('/').trim_end_matches(".git");
    let mut parts = s.split('/');
    let owner = parts.next()?.trim();
    let repo = parts.next()?.trim();
    if parts.next().is_some() {
        return None;
    }
    let valid_seg = |seg: &str| {
        !seg.is_empty()
            && seg != "."
            && seg != ".."
            && seg.len() <= 100
            && seg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    if valid_seg(owner) && valid_seg(repo) {
        Some(format!("{}/{}", owner, repo))
    } else {
        None
    }
}

pub fn is_valid_github_release_asset_url(repo: &str, url: &str) -> bool {
    let Some(clean_repo) = normalize_github_repo(repo) else {
        return false;
    };
    let Some((expected_owner, expected_repo)) = clean_repo.split_once('/') else {
        return false;
    };

    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.contains('\\') || trimmed.contains("..") {
        return false;
    }

    let lower_raw = trimmed.to_ascii_lowercase();
    if lower_raw.contains("%2e") || lower_raw.contains("%2f") || lower_raw.contains("%5c") {
        return false;
    }

    let Ok(parsed) = reqwest::Url::parse(trimmed) else {
        return false;
    };
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.host_str() != Some("github.com")
        || parsed.port().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return false;
    }

    let Some(segments) = parsed.path_segments() else {
        return false;
    };
    let parts: Vec<&str> = segments.collect();
    if parts.len() != 6 {
        return false;
    }
    if parts
        .iter()
        .any(|seg| seg.is_empty() || *seg == "." || *seg == "..")
    {
        return false;
    }

    let (owner, repo_name, releases, download, _tag, asset) =
        (parts[0], parts[1], parts[2], parts[3], parts[4], parts[5]);
    owner.eq_ignore_ascii_case(expected_owner)
        && repo_name.eq_ignore_ascii_case(expected_repo)
        && releases.eq_ignore_ascii_case("releases")
        && download.eq_ignore_ascii_case("download")
        && asset.len() > 4
        && asset.to_ascii_lowercase().ends_with(".exe")
}

#[cfg(windows)]
fn move_file_replace(temp_path: &Path, dest_path: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let src: Vec<u16> = temp_path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let dst: Vec<u16> = dest_path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();

    unsafe {
        MoveFileExW(
            PCWSTR(src.as_ptr()),
            PCWSTR(dst.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
        .map_err(|_| std::io::Error::last_os_error())
    }
}

#[cfg(not(windows))]
fn move_file_replace(temp_path: &Path, dest_path: &Path) -> std::io::Result<()> {
    std::fs::rename(temp_path, dest_path)
}

async fn replace_file_with_retry(temp_path: &Path, dest_path: &Path) -> std::io::Result<()> {
    let mut last_err = None;
    for attempt in 0..5u64 {
        match move_file_replace(temp_path, dest_path) {
            Ok(()) => return Ok(()),
            Err(err) => {
                let retryable = err.kind() == std::io::ErrorKind::PermissionDenied
                    || matches!(err.raw_os_error(), Some(5) | Some(32));
                last_err = Some(err);
                if retryable && attempt < 4 {
                    tokio::time::sleep(Duration::from_millis(50 * (attempt + 1))).await;
                    continue;
                }
                break;
            }
        }
    }
    Err(last_err.unwrap_or_else(|| std::io::Error::other("atomic file replace failed")))
}

pub fn select_release_asset(
    release: &GitHubReleaseInfo,
    repo: &str,
    preferred_install_type: Option<&str>,
    installer_asset_hint: Option<&str>,
    exe_name: &str,
) -> Option<(String, bool)> {
    let valid_assets: Vec<&GitHubReleaseAsset> = release
        .assets
        .iter()
        .filter(|a| is_valid_github_release_asset_url(repo, &a.download_url))
        .collect();

    if valid_assets.is_empty() {
        return None;
    }

    let is_setup_name = |name: &str| {
        let l = name.to_ascii_lowercase();
        l.contains("setup") || l.contains("installer") || l.contains("install")
    };

    let pref = preferred_install_type.map(|s| s.trim().to_ascii_lowercase());

    if let Some(hint) = installer_asset_hint.map(str::trim).filter(|s| !s.is_empty()) {
        let hint_lower = hint.to_ascii_lowercase();
        if let Some(a) = valid_assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(hint))
            .or_else(|| {
                valid_assets
                    .iter()
                    .find(|a| a.name.to_ascii_lowercase().contains(&hint_lower))
            })
        {
            let is_inst = match pref.as_deref() {
                Some("installer") => true,
                Some("portable") => false,
                _ => is_setup_name(&a.name),
            };
            return Some((a.download_url.clone(), is_inst));
        }
    }

    if pref.as_deref() == Some("installer") {
        if let Some(a) = valid_assets.iter().find(|a| is_setup_name(&a.name)) {
            return Some((a.download_url.clone(), true));
        }
        return Some((valid_assets[0].download_url.clone(), true));
    }

    if pref.as_deref() == Some("portable") {
        if !exe_name.trim().is_empty() {
            if let Some(a) = valid_assets
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(exe_name.trim()))
            {
                return Some((a.download_url.clone(), false));
            }
        }
        if let Some(a) = valid_assets.iter().find(|a| !is_setup_name(&a.name)) {
            return Some((a.download_url.clone(), false));
        }
        return Some((valid_assets[0].download_url.clone(), false));
    }

    if let Some(a) = valid_assets.iter().find(|a| is_setup_name(&a.name)) {
        return Some((a.download_url.clone(), true));
    }
    if !exe_name.trim().is_empty() {
        if let Some(a) = valid_assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(exe_name.trim()))
        {
            return Some((a.download_url.clone(), false));
        }
    }
    Some((valid_assets[0].download_url.clone(), false))
}

#[derive(Debug, Clone)]
pub enum FetchOutcome<T> {
    Modified { data: T, etag: Option<String> },
    NotModified,
}

pub fn encode_uri_segment(segment: &str) -> String {
    let mut encoded = String::with_capacity(segment.len());
    for b in segment.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(b as char);
            }
            _ => {
                encoded.push_str(&format!("%{:02X}", b));
            }
        }
    }
    encoded
}

fn compute_speed_bps(bytes: u64, elapsed: Duration) -> u64 {
    let secs = elapsed.as_secs_f64();
    if secs <= 0.0 || !secs.is_finite() {
        return 0;
    }
    ((bytes as f64) / secs).max(0.0).round() as u64
}

pub fn parse_apps_folders_json(body: &str) -> Result<Vec<String>, AppError> {
    let parsed: Value = serde_json::from_str(body).map_err(|e| AppError::InternalError {
        details: e.to_string(),
    })?;

    if let Some(arr) = parsed.as_array() {
        return Ok(arr
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect());
    }

    if let Some(obj) = parsed.as_object() {
        if let Some(folders) = obj.get("folders").and_then(|f| f.as_array()) {
            return Ok(folders
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect());
        }
    }

    Ok(Vec::new())
}

pub struct GitHubClient {
    client: Client,
}

impl GitHubClient {
    pub fn new() -> Self {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .user_agent(concat!("FoidyHub/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self { client }
    }

    pub async fn get_apps_folders_conditional(
        &self,
        etag: Option<&str>,
    ) -> Result<FetchOutcome<Vec<String>>, AppError> {
        let url = format!("{}/index.json", APPS_REPO_RAW);
        let mut req = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(15))
            .header("Cache-Control", "no-cache");

        if let Some(tag) = etag.filter(|s| !s.trim().is_empty()) {
            req = req.header(IF_NONE_MATCH, tag);
        }

        let res = req.send().await.map_err(|e| AppError::GithubConnectionFailed {
            details: e.to_string(),
        })?;

        if res.status() == StatusCode::NOT_MODIFIED {
            return Ok(FetchOutcome::NotModified);
        }

        if !res.status().is_success() {
            return Err(AppError::GithubHttpError {
                status: res.status().to_string(),
            });
        }

        let new_etag = res
            .headers()
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);

        let body = res.text().await.map_err(|e| AppError::InternalError {
            details: e.to_string(),
        })?;
        let folders = parse_apps_folders_json(&body)?;

        Ok(FetchOutcome::Modified {
            data: folders,
            etag: new_etag,
        })
    }

    pub async fn get_manifest_conditional(
        &self,
        folder: &str,
        etag: Option<&str>,
    ) -> Result<FetchOutcome<RemoteManifest>, AppError> {
        let clean_folder = encode_uri_segment(folder);
        let url = format!("{}/{}/manifest.json", APPS_REPO_RAW, clean_folder);
        let mut req = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(15))
            .header("Cache-Control", "no-cache");

        if let Some(tag) = etag.filter(|s| !s.trim().is_empty()) {
            req = req.header(IF_NONE_MATCH, tag);
        }

        let res = req.send().await.map_err(|e| AppError::ManifestFetchFailed {
            folder: folder.to_string(),
            details: e.to_string(),
        })?;

        if res.status() == StatusCode::NOT_MODIFIED {
            return Ok(FetchOutcome::NotModified);
        }

        if !res.status().is_success() {
            return Err(AppError::ManifestNotFound {
                status: res.status().to_string(),
            });
        }

        let new_etag = res
            .headers()
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);

        let body = res.text().await.map_err(|e| AppError::InternalError {
            details: e.to_string(),
        })?;
        let mut manifest: RemoteManifest =
            serde_json::from_str(&body).map_err(|e| AppError::InternalError {
                details: e.to_string(),
            })?;
        if manifest.id.trim().is_empty() {
            manifest.id = folder.to_string();
        }
        manifest.folder_name = folder.to_string();

        Ok(FetchOutcome::Modified {
            data: manifest,
            etag: new_etag,
        })
    }

    pub async fn download_file<F>(
        &self,
        url: &str,
        dest_path: &Path,
        progress_callback: F,
        cancel_token: Option<Arc<AtomicBool>>,
    ) -> Result<(), AppError>
    where
        F: Fn(u32, Option<u64>) + Send + 'static,
    {
        if let Some(parent) = dest_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let temp_path = std::path::PathBuf::from(format!("{}.download_tmp", dest_path.display()));
        let safe_url = url.replace(' ', "%20");

        let response = self
            .client
            .get(&safe_url)
            .timeout(Duration::from_secs(600))
            .send()
            .await
            .map_err(|e| AppError::DownloadRequestFailed {
                details: e.to_string(),
            })?;

        if !response.status().is_success() {
            return Err(AppError::DownloadHttpError {
                status: response.status().to_string(),
            });
        }

        let total_size = response.content_length().unwrap_or(0);
        let mut stream = response.bytes_stream();
        let mut downloaded: u64 = 0;
        let mut last_speed_time = Instant::now();
        let mut bytes_since_last: u64 = 0;
        let mut current_speed_bps: Option<u64> = None;

        let mut file = File::create(&temp_path).map_err(|e| AppError::FileCreateFailed {
            details: e.to_string(),
        })?;

        while let Some(chunk) = stream.next().await {
            if let Some(ref cancel) = cancel_token {
                if cancel.load(Ordering::Relaxed) {
                    drop(file);
                    let _ = std::fs::remove_file(&temp_path);
                    return Err(AppError::DownloadCancelled);
                }
            }

            let chunk = match chunk {
                Ok(c) => c,
                Err(e) => {
                    drop(file);
                    let _ = std::fs::remove_file(&temp_path);
                    return Err(AppError::DownloadStreamFailed {
                        details: e.to_string(),
                    });
                }
            };

            if let Err(e) = file.write_all(&chunk) {
                drop(file);
                let _ = std::fs::remove_file(&temp_path);
                return Err(AppError::FileWriteFailed {
                    details: e.to_string(),
                });
            }

            let chunk_len = chunk.len() as u64;
            downloaded += chunk_len;
            bytes_since_last += chunk_len;

            let elapsed = last_speed_time.elapsed();
            if elapsed >= Duration::from_millis(400) {
                current_speed_bps = Some(compute_speed_bps(bytes_since_last, elapsed));
                last_speed_time = Instant::now();
                bytes_since_last = 0;
            }

            if total_size > 0 {
                let percent = ((downloaded as f64 / total_size as f64) * 100.0) as u32;
                progress_callback(percent.min(100), current_speed_bps);
            }
        }

        if let Err(e) = file.flush() {
            drop(file);
            let _ = std::fs::remove_file(&temp_path);
            return Err(AppError::FileWriteFailed {
                details: e.to_string(),
            });
        }
        drop(file);

        if let Some(ref cancel) = cancel_token {
            if cancel.load(Ordering::Relaxed) {
                let _ = std::fs::remove_file(&temp_path);
                return Err(AppError::DownloadCancelled);
            }
        }

        if downloaded == 0 {
            let _ = std::fs::remove_file(&temp_path);
            return Err(AppError::DownloadEmptyFile);
        }

        if total_size > 0 && downloaded != total_size {
            let _ = std::fs::remove_file(&temp_path);
            return Err(AppError::DownloadIncomplete {
                downloaded,
                total: total_size,
            });
        }

        let existed = dest_path.exists();
        if let Err(e) = replace_file_with_retry(&temp_path, dest_path).await {
            let _ = std::fs::remove_file(&temp_path);
            return Err(if existed {
                AppError::FileReplaceFailed {
                    details: e.to_string(),
                }
            } else {
                AppError::FileMoveFailed {
                    details: e.to_string(),
                }
            });
        }

        progress_callback(100, None);
        Ok(())
    }

    pub async fn download_icon_conditional(
        &self,
        url: &str,
        dest_path: &Path,
        etag: Option<&str>,
    ) -> Result<FetchOutcome<()>, AppError> {
        const MAX_ICON_BYTES: u64 = 2 * 1024 * 1024;

        let safe_url = url.replace(' ', "%20");
        let mut req = self
            .client
            .get(&safe_url)
            .timeout(Duration::from_secs(12))
            .header("Cache-Control", "no-cache");

        if dest_path.exists() {
            if let Some(tag) = etag.filter(|s| !s.trim().is_empty()) {
                req = req.header(IF_NONE_MATCH, tag);
            }
        }

        let res = req.send().await.map_err(|e| AppError::DownloadRequestFailed {
            details: e.to_string(),
        })?;

        if res.status() == StatusCode::NOT_MODIFIED {
            return Ok(FetchOutcome::NotModified);
        }

        if !res.status().is_success() {
            return Err(AppError::DownloadHttpError {
                status: res.status().to_string(),
            });
        }

        if let Some(content_len) = res.content_length() {
            if content_len > MAX_ICON_BYTES {
                return Err(AppError::InternalError {
                    details: "Icon exceeds maximum allowed size".to_string(),
                });
            }
        }

        let new_etag = res
            .headers()
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);

        if let Some(parent) = dest_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let temp_path = std::path::PathBuf::from(format!("{}.download_tmp", dest_path.display()));
        let mut stream = res.bytes_stream();
        let mut downloaded: u64 = 0;

        let mut file = File::create(&temp_path).map_err(|e| AppError::FileCreateFailed {
            details: e.to_string(),
        })?;

        while let Some(chunk) = stream.next().await {
            let chunk = match chunk {
                Ok(c) => c,
                Err(e) => {
                    drop(file);
                    let _ = std::fs::remove_file(&temp_path);
                    return Err(AppError::DownloadStreamFailed {
                        details: e.to_string(),
                    });
                }
            };

            downloaded = downloaded.saturating_add(chunk.len() as u64);
            if downloaded > MAX_ICON_BYTES {
                drop(file);
                let _ = std::fs::remove_file(&temp_path);
                return Err(AppError::InternalError {
                    details: "Icon exceeds maximum allowed size".to_string(),
                });
            }

            if let Err(e) = file.write_all(&chunk) {
                drop(file);
                let _ = std::fs::remove_file(&temp_path);
                return Err(AppError::FileWriteFailed {
                    details: e.to_string(),
                });
            }
        }

        if let Err(e) = file.flush() {
            drop(file);
            let _ = std::fs::remove_file(&temp_path);
            return Err(AppError::FileWriteFailed {
                details: e.to_string(),
            });
        }
        drop(file);

        if downloaded == 0 {
            let _ = std::fs::remove_file(&temp_path);
            return Err(AppError::DownloadEmptyFile);
        }

        if let Err(e) = replace_file_with_retry(&temp_path, dest_path).await {
            let _ = std::fs::remove_file(&temp_path);
            return Err(AppError::FileMoveFailed {
                details: e.to_string(),
            });
        }

        Ok(FetchOutcome::Modified {
            data: (),
            etag: new_etag,
        })
    }

    pub async fn url_exists(&self, url: &str) -> Option<bool> {
        let safe_url = url.replace(' ', "%20");
        let res = self
            .client
            .head(&safe_url)
            .timeout(Duration::from_secs(8))
            .header("Cache-Control", "no-cache")
            .send()
            .await
            .ok()?;

        if res.status().is_success() {
            Some(true)
        } else if matches!(res.status(), StatusCode::NOT_FOUND | StatusCode::GONE) {
            Some(false)
        } else {
            None
        }
    }

    pub async fn download_optional_text_file(
        &self,
        url: &str,
        dest_path: &Path,
        cancel_token: Option<Arc<AtomicBool>>,
    ) -> Result<bool, AppError> {
        const MAX_LEGAL_FILE_BYTES: u64 = 1024 * 1024;

        if let Some(ref cancel) = cancel_token {
            if cancel.load(Ordering::Relaxed) {
                return Err(AppError::DownloadCancelled);
            }
        }

        let safe_url = url.replace(' ', "%20");
        let res = match self
            .client
            .get(&safe_url)
            .timeout(Duration::from_secs(15))
            .header("Cache-Control", "no-cache")
            .send()
            .await
        {
            Ok(r) => r,
            Err(_) => return Ok(false),
        };

        if !res.status().is_success() {
            return Ok(false);
        }

        if let Some(content_len) = res.content_length() {
            if content_len == 0 || content_len > MAX_LEGAL_FILE_BYTES {
                return Ok(false);
            }
        }

        if let Some(parent) = dest_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let temp_path = std::path::PathBuf::from(format!("{}.download_tmp", dest_path.display()));
        let mut stream = res.bytes_stream();
        let mut downloaded: u64 = 0;

        let mut file = match File::create(&temp_path) {
            Ok(f) => f,
            Err(_) => return Ok(false),
        };

        while let Some(chunk) = stream.next().await {
            if let Some(ref cancel) = cancel_token {
                if cancel.load(Ordering::Relaxed) {
                    drop(file);
                    let _ = std::fs::remove_file(&temp_path);
                    return Err(AppError::DownloadCancelled);
                }
            }

            let chunk = match chunk {
                Ok(c) => c,
                Err(_) => {
                    drop(file);
                    let _ = std::fs::remove_file(&temp_path);
                    return Ok(false);
                }
            };

            downloaded = downloaded.saturating_add(chunk.len() as u64);
            if downloaded > MAX_LEGAL_FILE_BYTES {
                drop(file);
                let _ = std::fs::remove_file(&temp_path);
                return Ok(false);
            }

            if file.write_all(&chunk).is_err() {
                drop(file);
                let _ = std::fs::remove_file(&temp_path);
                return Ok(false);
            }
        }

        if file.flush().is_err() {
            drop(file);
            let _ = std::fs::remove_file(&temp_path);
            return Ok(false);
        }
        drop(file);

        if let Some(ref cancel) = cancel_token {
            if cancel.load(Ordering::Relaxed) {
                let _ = std::fs::remove_file(&temp_path);
                return Err(AppError::DownloadCancelled);
            }
        }

        if downloaded == 0 {
            let _ = std::fs::remove_file(&temp_path);
            return Ok(false);
        }

        if replace_file_with_retry(&temp_path, dest_path).await.is_err() {
            let _ = std::fs::remove_file(&temp_path);
            return Ok(false);
        }

        Ok(true)
    }
}

fn parse_expanded_assets_html(html: &str, clean_repo: &str) -> Vec<GitHubReleaseAsset> {
    let prefix = format!("/{}/releases/download/", clean_repo);
    let prefix_lower = prefix.to_ascii_lowercase();
    let html_lower = html.to_ascii_lowercase();
    let mut seen = std::collections::HashSet::new();
    let mut assets = Vec::new();
    let mut pos = 0usize;

    while let Some(rel_idx) = html_lower[pos..].find(&prefix_lower) {
        let start = pos + rel_idx;
        let rest = &html[start..];
        let end_rel = rest
            .find(|c: char| c == '"' || c == '\'' || c == '<' || c == '>' || c.is_whitespace())
            .unwrap_or(rest.len());
        let rel_path = &rest[..end_rel];
        pos = start + end_rel.max(1);

        let full_url = format!("https://github.com{}", rel_path);
        if !is_valid_github_release_asset_url(clean_repo, &full_url) {
            continue;
        }
        let key = full_url.to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        let raw_name = rel_path.rsplit('/').next().unwrap_or("");
        let name = raw_name.replace("%20", " ");
        if !name.is_empty() {
            assets.push(GitHubReleaseAsset {
                name,
                download_url: full_url,
            });
        }
    }
    assets
}

impl GitHubClient {
    async fn fetch_repo_latest_release_web(
        &self,
        clean_repo: &str,
        etag: Option<&str>,
    ) -> Result<FetchOutcome<(String, Vec<GitHubReleaseAsset>)>, AppError> {
        let latest_url = format!("https://github.com/{}/releases/latest", clean_repo);
        let res = self
            .client
            .get(&latest_url)
            .timeout(Duration::from_secs(12))
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| AppError::ReleaseFetchFailed {
                repo: clean_repo.to_string(),
                details: e.to_string(),
            })?;

        if !res.status().is_success() {
            return Err(AppError::ReleaseHttpError {
                status: res.status().to_string(),
                repo: clean_repo.to_string(),
            });
        }

        let final_url = res.url().to_string();
        let raw_text = res.text().await.map_err(|e| AppError::InternalError {
            details: e.to_string(),
        })?;
        let tag_name = serde_json::from_str::<Value>(&raw_text)
            .ok()
            .and_then(|v| v.get("tag_name").and_then(|t| t.as_str()).map(str::to_string))
            .or_else(|| {
                final_url
                    .split("/releases/tag/")
                    .nth(1)
                    .map(|s| s.split(['?', '#']).next().unwrap_or("").to_string())
            })
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| AppError::ReleaseTagNotFound {
                repo: clean_repo.to_string(),
            })?;

        let synthetic_etag = format!("web:{}", tag_name);
        if etag.is_some_and(|e| e == synthetic_etag) {
            return Ok(FetchOutcome::NotModified);
        }

        let expanded_url = format!(
            "https://github.com/{}/releases/expanded_assets/{}",
            clean_repo,
            encode_uri_segment(&tag_name)
        );
        let exp_res = self
            .client
            .get(&expanded_url)
            .timeout(Duration::from_secs(12))
            .send()
            .await
            .map_err(|e| AppError::ReleaseAssetsFetchFailed {
                repo: clean_repo.to_string(),
                details: e.to_string(),
            })?;

        if !exp_res.status().is_success() {
            return Err(AppError::ReleaseAssetsHttpError {
                status: exp_res.status().to_string(),
                repo: clean_repo.to_string(),
            });
        }

        let html = exp_res.text().await.map_err(|e| AppError::InternalError {
            details: e.to_string(),
        })?;
        let assets = parse_expanded_assets_html(&html, clean_repo);
        Ok(FetchOutcome::Modified {
            data: (tag_name, assets),
            etag: Some(synthetic_etag),
        })
    }

    pub async fn get_repo_latest_release_conditional(
        &self,
        repo: &str,
        etag: Option<&str>,
    ) -> Result<FetchOutcome<GitHubReleaseInfo>, AppError> {
        let clean_repo = normalize_github_repo(repo).ok_or_else(|| AppError::InvalidGithubRepo {
            repo: repo.to_string(),
        })?;

        match self.fetch_repo_latest_release_web(&clean_repo, etag).await {
            Ok(FetchOutcome::NotModified) => return Ok(FetchOutcome::NotModified),
            Ok(FetchOutcome::Modified {
                data: (tag_name, assets),
                etag: synthetic_etag,
            }) => {
                let version = tag_name.trim().trim_start_matches(['v', 'V']).to_string();
                return Ok(FetchOutcome::Modified {
                    data: GitHubReleaseInfo { version, assets },
                    etag: synthetic_etag,
                });
            }
            Err(_) => {}
        }

        let url = format!("https://api.github.com/repos/{}/releases/latest", clean_repo);
        let mut req = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(10))
            .header("Accept", "application/vnd.github.v3+json");

        if let Some(tag) = etag.filter(|s| !s.trim().is_empty() && !s.starts_with("web:")) {
            req = req.header(IF_NONE_MATCH, tag);
        }

        let res = req.send().await.map_err(|e| AppError::ReleaseFetchFailed {
            repo: clean_repo.clone(),
            details: e.to_string(),
        })?;

        if res.status() == StatusCode::NOT_MODIFIED {
            return Ok(FetchOutcome::NotModified);
        }

        if !res.status().is_success() {
            return Err(AppError::ReleaseHttpError {
                status: res.status().to_string(),
                repo: clean_repo,
            });
        }

        let new_etag = res
            .headers()
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);

        let val = res.json::<Value>().await.map_err(|e| AppError::InternalError {
            details: e.to_string(),
        })?;
        let version = val
            .get("tag_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .trim_start_matches(['v', 'V'])
            .to_string();

        let mut assets = Vec::new();
        if let Some(arr) = val.get("assets").and_then(|v| v.as_array()) {
            for item in arr {
                if let (Some(name), Some(dl)) = (
                    item.get("name").and_then(|v| v.as_str()),
                    item.get("browser_download_url").and_then(|v| v.as_str()),
                ) {
                    assets.push(GitHubReleaseAsset {
                        name: name.to_string(),
                        download_url: dl.to_string(),
                    });
                }
            }
        }

        Ok(FetchOutcome::Modified {
            data: GitHubReleaseInfo { version, assets },
            etag: new_etag,
        })
    }

    pub async fn get_hub_latest_release(&self) -> Result<Value, AppError> {
        let url = format!("{}/releases/latest", HUB_REPO_API);
        let api_res = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(10))
            .header("Accept", "application/vnd.github.v3+json")
            .send()
            .await;

        let mut api_err: Option<AppError> = None;
        match api_res {
            Ok(res) if res.status().is_success() => {
                if let Ok(json) = res.json::<Value>().await {
                    return Ok(json);
                }
            }
            Ok(res) if res.status() == StatusCode::NOT_FOUND => {
                return Ok(serde_json::json!({
                    "tag_name": "",
                    "body": "",
                    "html_url": "https://github.com/foidy/FoidyHub/releases",
                    "assets": [],
                }));
            }
            Ok(res) => {
                api_err = Some(AppError::HubReleaseApiError {
                    status: res.status().to_string(),
                });
            }
            Err(e) => {
                api_err = Some(AppError::HubUpdateCheckFailed {
                    details: e.to_string(),
                });
            }
        }

        if let Ok(FetchOutcome::Modified {
            data: (tag_name, assets),
            ..
        }) = self
            .fetch_repo_latest_release_web("foidy/FoidyHub", None)
            .await
        {
            let assets_json: Vec<Value> = assets
                .into_iter()
                .map(|a| {
                    serde_json::json!({
                        "name": a.name,
                        "browser_download_url": a.download_url,
                    })
                })
                .collect();
            let release_page_url = if tag_name.trim().is_empty() {
                "https://github.com/foidy/FoidyHub/releases/latest".to_string()
            } else {
                format!(
                    "https://github.com/foidy/FoidyHub/releases/tag/{}",
                    encode_uri_segment(tag_name.trim())
                )
            };
            return Ok(serde_json::json!({
                "tag_name": tag_name,
                "body": "",
                "html_url": release_page_url,
                "assets": assets_json,
            }));
        }

        Err(api_err.unwrap_or_else(|| AppError::HubUpdateCheckFailed {
            details: "GitHub Releases unavailable".to_string(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_speed_bps() {
        assert_eq!(compute_speed_bps(0, Duration::from_secs(1)), 0);
        assert_eq!(compute_speed_bps(1024, Duration::ZERO), 0);
        assert_eq!(compute_speed_bps(2_097_152, Duration::from_millis(500)), 4_194_304);
    }

    #[test]
    fn test_encode_uri_segment() {
        assert_eq!(encode_uri_segment("Sample App"), "Sample%20App");
        assert_eq!(encode_uri_segment("app_1.0-beta~2"), "app_1.0-beta~2");
    }

    #[test]
    fn test_parse_apps_folders_array_and_object() {
        let arr = parse_apps_folders_json(r#"["app-one", "app-two"]"#).unwrap();
        assert_eq!(arr, vec!["app-one", "app-two"]);

        let obj = parse_apps_folders_json(r#"{"folders": ["app-three"]}"#).unwrap();
        assert_eq!(obj, vec!["app-three"]);
    }

    #[test]
    fn test_normalize_github_repo_and_asset_selection() {
        assert_eq!(
            normalize_github_repo("foidy/demo-app").as_deref(),
            Some("foidy/demo-app")
        );
        assert_eq!(
            normalize_github_repo("https://github.com/foidy/demo-app.git").as_deref(),
            Some("foidy/demo-app")
        );
        assert!(normalize_github_repo("foidy/demo-app/extra").is_none());
        assert!(normalize_github_repo("../invalid/repo").is_none());

        let rel = GitHubReleaseInfo {
            version: "1.2.0".to_string(),
            assets: vec![
                GitHubReleaseAsset {
                    name: "DemoApp.exe".to_string(),
                    download_url: "https://github.com/foidy/demo-app/releases/download/v1.2.0/DemoApp.exe".to_string(),
                },
                GitHubReleaseAsset {
                    name: "DemoAppSetup.exe".to_string(),
                    download_url: "https://github.com/foidy/demo-app/releases/download/v1.2.0/DemoAppSetup.exe".to_string(),
                },
            ],
        };
        let (dl, is_inst) = select_release_asset(
            &rel,
            "foidy/demo-app",
            Some("installer"),
            Some("DemoAppSetup.exe"),
            "DemoApp.exe",
        )
        .unwrap();
        assert!(is_inst);
        assert!(dl.contains("DemoAppSetup.exe"));

        let (dl_port, is_inst_port) = select_release_asset(
            &rel,
            "foidy/demo-app",
            Some("portable"),
            None,
            "DemoApp.exe",
        )
        .unwrap();
        assert!(!is_inst_port);
        assert!(dl_port.ends_with("DemoApp.exe"));
    }

    #[test]
    fn test_is_valid_github_release_asset_url_rejects_traversal() {
        assert!(is_valid_github_release_asset_url(
            "foidy/demo-app",
            "https://github.com/foidy/demo-app/releases/download/v1.0.0/DemoApp.exe"
        ));
        assert!(is_valid_github_release_asset_url(
            "foidy/demo-app",
            "https://github.com/Foidy/Demo-App/releases/download/V1.0.0/DemoApp.EXE"
        ));
        assert!(!is_valid_github_release_asset_url(
            "foidy/demo-app",
            "https://github.com/foidy/demo-app/releases/download/../../../attacker/repo/releases/download/v1/evil.exe"
        ));
        assert!(!is_valid_github_release_asset_url(
            "foidy/demo-app",
            "https://github.com/foidy/demo-app/releases/download/v1.0.0/%2e%2e/evil.exe"
        ));
        assert!(!is_valid_github_release_asset_url(
            "foidy/demo-app",
            "https://github.com/foidy/demo-app/releases/download/v1.0.0/sub%2fevil.exe"
        ));
        assert!(!is_valid_github_release_asset_url(
            "foidy/demo-app",
            "https://github.com/foidy/demo-app/releases/download/v1.0.0\\evil.exe"
        ));
        assert!(!is_valid_github_release_asset_url(
            "foidy/demo-app",
            "https://github.com/foidy/demo-app/releases/download/v1.0.0/DemoApp.exe?foo=bar"
        ));
        assert!(!is_valid_github_release_asset_url(
            "foidy/demo-app",
            "https://github.com/foidy/demo-app/releases/download/v1.0.0/DemoApp.exe#hash"
        ));
        assert!(!is_valid_github_release_asset_url(
            "foidy/demo-app",
            "https://github.com/foidy/demo-app/releases/download/v1.0.0/extra/DemoApp.exe"
        ));
        assert!(!is_valid_github_release_asset_url(
            "foidy/demo-app",
            "https://evil.com/foidy/demo-app/releases/download/v1.0.0/DemoApp.exe"
        ));
        assert!(!is_valid_github_release_asset_url(
            "foidy/demo-app",
            "http://github.com/foidy/demo-app/releases/download/v1.0.0/DemoApp.exe"
        ));
    }

    #[test]
    fn test_move_file_replace_overwrites_existing_file_atomically() {
        let dir = std::env::temp_dir().join(format!("foidyhub_atomic_replace_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let dest = dir.join("app.exe");
        let tmp = dir.join("app.exe.download_tmp");
        std::fs::write(&dest, b"old-binary").expect("write old");
        std::fs::write(&tmp, b"new-binary").expect("write new");

        move_file_replace(&tmp, &dest).expect("replace should succeed");
        assert!(!tmp.exists());
        assert_eq!(std::fs::read(&dest).expect("read replaced"), b"new-binary");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
