use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};
use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppError {
    InvalidAppId,
    InvalidExeName,
    InvalidAppMetadata,
    InvalidExeExtension,
    InvalidGithubRepo { repo: String },
    InvalidDownloadUrl,
    InvalidHubUpdateUrl,
    UnsupportedUrlScheme,

    AppNotInstalled,
    AppAlreadyRunning,
    CannotUninstallRunning,
    CannotInstallWhileRunning,
    DownloadAlreadyInProgress,
    ExeCorruptedOrBlocked,
    ExeNotFound { path: String },

    LaunchCancelledUac,
    LaunchFailed { details: String },
    StopCancelledUac,
    StopElevatedFailed { details: String },
    StopPermissionDenied,
    InstallCancelledUac,
    InstallCancelled,
    InstallerElevatedFailed { details: String },
    InstallerExitCode { code: i32 },
    InstallerNotFound { path: String },
    InstallerLaunchFailed { details: String },
    HubInstallerCancelled,
    HubInstallerLaunchFailed { code: isize },
    UninstallerNotFound,
    UninstallDirFailed { details: String },

    DownloadCancelled,
    GithubConnectionFailed { details: String },
    GithubHttpError { status: String },
    ManifestFetchFailed { folder: String, details: String },
    ManifestNotFound { status: String },
    DownloadRequestFailed { details: String },
    DownloadHttpError { status: String },
    FileCreateFailed { details: String },
    DownloadStreamFailed { details: String },
    FileWriteFailed { details: String },
    DownloadEmptyFile,
    DownloadIncomplete { downloaded: u64, total: u64 },
    FileReplaceFailed { details: String },
    FileMoveFailed { details: String },
    ReleaseListUnavailable,
    ReleaseAssetNotFound { repo: String },
    ReleaseFetchFailed { repo: String, details: String },
    ReleaseHttpError { status: String, repo: String },
    ReleaseTagNotFound { repo: String },
    ReleaseAssetsFetchFailed { repo: String, details: String },
    ReleaseAssetsHttpError { status: String, repo: String },
    HubUpdateCheckFailed { details: String },
    HubReleaseApiError { status: String },

    HotkeyMultiplePrimaryKeys,
    HotkeyUnsupportedKey { key: String },
    HotkeyMissingModifier,
    HotkeyMissingPrimaryKey,
    HotkeyAlreadyInUse { combo: String },
    HotkeyLockError,
    HotkeyUpdateFailed { details: String },
    HotkeyTimeout,

    AutostartRegistryAccessDenied,
    RegistryError { details: String },
    ConfigSaveFailed { details: String },
    OpenFailed { details: String },
    InternalError { details: String },
}

impl AppError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidAppId => "invalid_app_id",
            Self::InvalidExeName => "invalid_exe_name",
            Self::InvalidAppMetadata => "invalid_app_metadata",
            Self::InvalidExeExtension => "invalid_exe_extension",
            Self::InvalidGithubRepo { .. } => "invalid_github_repo",
            Self::InvalidDownloadUrl => "invalid_download_url",
            Self::InvalidHubUpdateUrl => "invalid_hub_update_url",
            Self::UnsupportedUrlScheme => "unsupported_url_scheme",

            Self::AppNotInstalled => "app_not_installed",
            Self::AppAlreadyRunning => "app_already_running",
            Self::CannotUninstallRunning => "cannot_uninstall_running",
            Self::CannotInstallWhileRunning => "cannot_install_while_running",
            Self::DownloadAlreadyInProgress => "download_already_in_progress",
            Self::ExeCorruptedOrBlocked => "exe_corrupted_or_blocked",
            Self::ExeNotFound { .. } => "exe_not_found",

            Self::LaunchCancelledUac => "launch_cancelled_uac",
            Self::LaunchFailed { .. } => "launch_failed",
            Self::StopCancelledUac => "stop_cancelled_uac",
            Self::StopElevatedFailed { .. } => "stop_elevated_failed",
            Self::StopPermissionDenied => "stop_permission_denied",
            Self::InstallCancelledUac => "install_cancelled_uac",
            Self::InstallCancelled => "install_cancelled",
            Self::InstallerElevatedFailed { .. } => "installer_elevated_failed",
            Self::InstallerExitCode { .. } => "installer_exit_code",
            Self::InstallerNotFound { .. } => "installer_not_found",
            Self::InstallerLaunchFailed { .. } => "installer_launch_failed",
            Self::HubInstallerCancelled => "hub_installer_cancelled",
            Self::HubInstallerLaunchFailed { .. } => "hub_installer_launch_failed",
            Self::UninstallerNotFound => "uninstaller_not_found",
            Self::UninstallDirFailed { .. } => "uninstall_dir_failed",

            Self::DownloadCancelled => "download_cancelled",
            Self::GithubConnectionFailed { .. } => "github_connection_failed",
            Self::GithubHttpError { .. } => "github_http_error",
            Self::ManifestFetchFailed { .. } => "manifest_fetch_failed",
            Self::ManifestNotFound { .. } => "manifest_not_found",
            Self::DownloadRequestFailed { .. } => "download_request_failed",
            Self::DownloadHttpError { .. } => "download_http_error",
            Self::FileCreateFailed { .. } => "file_create_failed",
            Self::DownloadStreamFailed { .. } => "download_stream_failed",
            Self::FileWriteFailed { .. } => "file_write_failed",
            Self::DownloadEmptyFile => "download_empty_file",
            Self::DownloadIncomplete { .. } => "download_incomplete",
            Self::FileReplaceFailed { .. } => "file_replace_failed",
            Self::FileMoveFailed { .. } => "file_move_failed",
            Self::ReleaseListUnavailable => "release_list_unavailable",
            Self::ReleaseAssetNotFound { .. } => "release_asset_not_found",
            Self::ReleaseFetchFailed { .. } => "release_fetch_failed",
            Self::ReleaseHttpError { .. } => "release_http_error",
            Self::ReleaseTagNotFound { .. } => "release_tag_not_found",
            Self::ReleaseAssetsFetchFailed { .. } => "release_assets_fetch_failed",
            Self::ReleaseAssetsHttpError { .. } => "release_assets_http_error",
            Self::HubUpdateCheckFailed { .. } => "hub_update_check_failed",
            Self::HubReleaseApiError { .. } => "hub_release_api_error",

            Self::HotkeyMultiplePrimaryKeys => "hotkey_multiple_primary_keys",
            Self::HotkeyUnsupportedKey { .. } => "hotkey_unsupported_key",
            Self::HotkeyMissingModifier => "hotkey_missing_modifier",
            Self::HotkeyMissingPrimaryKey => "hotkey_missing_primary_key",
            Self::HotkeyAlreadyInUse { .. } => "hotkey_already_in_use",
            Self::HotkeyLockError => "hotkey_lock_error",
            Self::HotkeyUpdateFailed { .. } => "hotkey_update_failed",
            Self::HotkeyTimeout => "hotkey_timeout",

            Self::AutostartRegistryAccessDenied => "autostart_registry_access_denied",
            Self::RegistryError { .. } => "registry_error",
            Self::ConfigSaveFailed { .. } => "config_save_failed",
            Self::OpenFailed { .. } => "open_failed",
            Self::InternalError { .. } => "internal_error",
        }
    }

    pub fn params(&self) -> BTreeMap<&'static str, String> {
        let mut map = BTreeMap::new();
        match self {
            Self::InvalidGithubRepo { repo }
            | Self::ReleaseAssetNotFound { repo }
            | Self::ReleaseTagNotFound { repo } => {
                map.insert("repo", repo.clone());
            }
            Self::ExeNotFound { path } | Self::InstallerNotFound { path } => {
                map.insert("path", path.clone());
            }
            Self::LaunchFailed { details }
            | Self::StopElevatedFailed { details }
            | Self::InstallerElevatedFailed { details }
            | Self::InstallerLaunchFailed { details }
            | Self::UninstallDirFailed { details }
            | Self::GithubConnectionFailed { details }
            | Self::DownloadRequestFailed { details }
            | Self::FileCreateFailed { details }
            | Self::DownloadStreamFailed { details }
            | Self::FileWriteFailed { details }
            | Self::FileReplaceFailed { details }
            | Self::FileMoveFailed { details }
            | Self::HubUpdateCheckFailed { details }
            | Self::HotkeyUpdateFailed { details }
            | Self::RegistryError { details }
            | Self::ConfigSaveFailed { details }
            | Self::OpenFailed { details }
            | Self::InternalError { details } => {
                map.insert("details", details.clone());
            }
            Self::InstallerExitCode { code } => {
                map.insert("code", code.to_string());
            }
            Self::HubInstallerLaunchFailed { code } => {
                map.insert("code", code.to_string());
            }
            Self::GithubHttpError { status }
            | Self::ManifestNotFound { status }
            | Self::DownloadHttpError { status }
            | Self::HubReleaseApiError { status } => {
                map.insert("status", status.clone());
            }
            Self::ManifestFetchFailed { folder, details } => {
                map.insert("folder", folder.clone());
                map.insert("details", details.clone());
            }
            Self::DownloadIncomplete { downloaded, total } => {
                map.insert("downloaded", downloaded.to_string());
                map.insert("total", total.to_string());
            }
            Self::ReleaseFetchFailed { repo, details }
            | Self::ReleaseAssetsFetchFailed { repo, details } => {
                map.insert("repo", repo.clone());
                map.insert("details", details.clone());
            }
            Self::ReleaseHttpError { status, repo }
            | Self::ReleaseAssetsHttpError { status, repo } => {
                map.insert("status", status.clone());
                map.insert("repo", repo.clone());
            }
            Self::HotkeyUnsupportedKey { key } => {
                map.insert("key", key.clone());
            }
            Self::HotkeyAlreadyInUse { combo } => {
                map.insert("combo", combo.clone());
            }
            _ => {}
        }
        map
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAppId => write!(f, "Invalid application identifier"),
            Self::InvalidExeName => write!(f, "Invalid executable filename"),
            Self::InvalidAppMetadata => write!(f, "Invalid file name or application identifier"),
            Self::InvalidExeExtension => write!(f, "Executable file must have a .exe extension"),
            Self::InvalidGithubRepo { repo } => {
                if repo.is_empty() {
                    write!(f, "Invalid GitHub repository in manifest")
                } else {
                    write!(f, "Invalid GitHub repository format: {repo}")
                }
            }
            Self::InvalidDownloadUrl => write!(f, "Invalid GitHub Releases download URL"),
            Self::InvalidHubUpdateUrl => write!(f, "Invalid update installer URL"),
            Self::UnsupportedUrlScheme => write!(f, "Unsupported URL scheme"),

            Self::AppNotInstalled => write!(f, "Application is not installed"),
            Self::AppAlreadyRunning => write!(f, "Application is already running"),
            Self::CannotUninstallRunning => {
                write!(f, "Cannot uninstall a running application. Stop it first.")
            }
            Self::CannotInstallWhileRunning => {
                write!(
                    f,
                    "Cannot install or update a running application. Stop it first."
                )
            }
            Self::DownloadAlreadyInProgress => {
                write!(f, "Download for this application is already in progress")
            }
            Self::ExeCorruptedOrBlocked => write!(
                f,
                "Executable file is missing, corrupted, or blocked by antivirus. Click Repair."
            ),
            Self::ExeNotFound { path } => write!(f, "Executable file not found: {path}"),

            Self::LaunchCancelledUac => write!(f, "Launch cancelled by user (UAC)"),
            Self::LaunchFailed { details } => write!(f, "Failed to launch process: {details}"),
            Self::StopCancelledUac => write!(f, "Stop cancelled by user (UAC)"),
            Self::StopElevatedFailed { details } => {
                write!(f, "Failed to terminate elevated process: {details}")
            }
            Self::StopPermissionDenied => {
                write!(f, "Failed to stop process (insufficient permissions)")
            }
            Self::InstallCancelledUac => write!(f, "Installation cancelled by user (UAC)"),
            Self::InstallCancelled => write!(f, "Installation cancelled by user"),
            Self::InstallerElevatedFailed { details } => {
                write!(f, "Failed to launch elevated installer: {details}")
            }
            Self::InstallerExitCode { code } => write!(f, "Installer exited with code {code}"),
            Self::InstallerNotFound { path } => write!(f, "Installer file not found: {path}"),
            Self::InstallerLaunchFailed { details } => {
                write!(f, "Failed to launch installer: {details}")
            }
            Self::HubInstallerCancelled => write!(f, "Update installer cancelled by user"),
            Self::HubInstallerLaunchFailed { code } => {
                write!(f, "Failed to launch update installer (code {code})")
            }
            Self::UninstallerNotFound => {
                write!(f, "Uninstaller for standalone application was not found")
            }
            Self::UninstallDirFailed { details } => {
                write!(f, "Failed to remove application directory: {details}")
            }

            Self::DownloadCancelled => write!(f, "Download cancelled"),
            Self::GithubConnectionFailed { details } => {
                write!(f, "GitHub connection error: {details}")
            }
            Self::GithubHttpError { status } => write!(f, "GitHub returned HTTP {status}"),
            Self::ManifestFetchFailed { folder, details } => {
                write!(f, "Failed to load manifest for {folder}: {details}")
            }
            Self::ManifestNotFound { status } => write!(f, "Manifest not found ({status})"),
            Self::DownloadRequestFailed { details } => {
                write!(f, "Download request failed: {details}")
            }
            Self::DownloadHttpError { status } => write!(f, "File download failed: HTTP {status}"),
            Self::FileCreateFailed { details } => write!(f, "Failed to create file: {details}"),
            Self::DownloadStreamFailed { details } => write!(f, "Stream read error: {details}"),
            Self::FileWriteFailed { details } => write!(f, "File write error: {details}"),
            Self::DownloadEmptyFile => {
                write!(f, "Integrity error: downloaded empty file (0 bytes)")
            }
            Self::DownloadIncomplete { downloaded, total } => write!(
                f,
                "File download incomplete ({downloaded} of {total} bytes). Please try again."
            ),
            Self::FileReplaceFailed { details } => write!(
                f,
                "Failed to replace existing file (application may be running): {details}"
            ),
            Self::FileMoveFailed { details } => {
                write!(f, "Failed to move downloaded file: {details}")
            }
            Self::ReleaseListUnavailable => write!(f, "Failed to retrieve GitHub releases"),
            Self::ReleaseAssetNotFound { repo } => {
                write!(f, "No compatible .exe asset found in latest release of {repo}")
            }
            Self::ReleaseFetchFailed { repo, details } => {
                write!(f, "Failed to fetch releases for {repo}: {details}")
            }
            Self::ReleaseHttpError { status, repo } => {
                write!(f, "GitHub Releases returned {status} for {repo}")
            }
            Self::ReleaseTagNotFound { repo } => {
                write!(f, "Failed to determine latest release tag for {repo}")
            }
            Self::ReleaseAssetsFetchFailed { repo, details } => {
                write!(f, "Failed to fetch release assets for {repo}: {details}")
            }
            Self::ReleaseAssetsHttpError { status, repo } => {
                write!(f, "GitHub release assets returned {status} for {repo}")
            }
            Self::HubUpdateCheckFailed { details } => {
                write!(f, "Failed to check for Hub updates: {details}")
            }
            Self::HubReleaseApiError { status } => write!(f, "Releases API error: {status}"),

            Self::HotkeyMultiplePrimaryKeys => {
                write!(f, "Shortcut can contain only one primary key")
            }
            Self::HotkeyUnsupportedKey { key } => write!(f, "Unsupported key: {key}"),
            Self::HotkeyMissingModifier => {
                write!(
                    f,
                    "Global shortcut must include a modifier (Ctrl, Alt, Shift, or Win)"
                )
            }
            Self::HotkeyMissingPrimaryKey => {
                write!(f, "Specify a primary key along with the modifier")
            }
            Self::HotkeyAlreadyInUse { combo } => {
                write!(f, "Shortcut {combo} is already in use by another application")
            }
            Self::HotkeyLockError => write!(f, "Internal hotkey lock error"),
            Self::HotkeyUpdateFailed { details } => {
                write!(f, "Failed to update global shortcut: {details}")
            }
            Self::HotkeyTimeout => write!(f, "Timed out waiting for hotkey registration"),

            Self::AutostartRegistryAccessDenied => {
                write!(f, "Failed to access Windows startup registry key")
            }
            Self::RegistryError { details } => write!(f, "Windows registry error: {details}"),
            Self::ConfigSaveFailed { details } => {
                write!(f, "Failed to save configuration: {details}")
            }
            Self::OpenFailed { details } => write!(f, "Failed to open target: {details}"),
            Self::InternalError { details } => write!(f, "{details}"),
        }
    }
}

impl std::error::Error for AppError {}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let params = self.params();
        let field_count = if params.is_empty() { 2 } else { 3 };
        let mut state = serializer.serialize_struct("AppError", field_count)?;
        state.serialize_field("code", self.code())?;
        if !params.is_empty() {
            state.serialize_field("params", &params)?;
        }
        state.serialize_field("message", &self.to_string())?;
        state.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_error_serializes_structured_code_without_empty_params() {
        let val = serde_json::to_value(AppError::AppAlreadyRunning).expect("serialize error");
        assert_eq!(val["code"], "app_already_running");
        assert!(val.get("params").is_none());
        assert_eq!(val["message"], "Application is already running");
    }

    #[test]
    fn app_error_serializes_params_for_parameterized_variants() {
        let err = AppError::DownloadIncomplete {
            downloaded: 512,
            total: 1024,
        };
        let val = serde_json::to_value(&err).expect("serialize error");
        assert_eq!(val["code"], "download_incomplete");
        assert_eq!(val["params"]["downloaded"], "512");
        assert_eq!(val["params"]["total"], "1024");
        assert!(val["message"].as_str().unwrap().contains("512"));
    }

    #[test]
    fn app_error_hotkey_in_use_carries_combo_param() {
        let err = AppError::HotkeyAlreadyInUse {
            combo: "Ctrl+Alt+H".to_string(),
        };
        let val = serde_json::to_value(&err).expect("serialize error");
        assert_eq!(val["code"], "hotkey_already_in_use");
        assert_eq!(val["params"]["combo"], "Ctrl+Alt+H");
    }
}
