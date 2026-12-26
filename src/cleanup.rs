use crate::config::{get_appdata_dir, get_apps_dir, get_icons_cache_dir, get_temp_dir};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

pub const STALE_FILE_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
pub const ORPHAN_TEMP_MIN_AGE: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct GcReport {
    pub removed_files: usize,
    pub freed_bytes: u64,
}

impl GcReport {
    fn record_removal(&mut self, bytes: u64) {
        self.removed_files += 1;
        self.freed_bytes = self.freed_bytes.saturating_add(bytes);
    }
}

pub fn run_startup_gc(active_app_ids: &HashSet<String>) -> GcReport {
    run_gc_in_dirs(
        &get_appdata_dir(),
        &get_temp_dir(),
        &get_apps_dir(),
        &get_icons_cache_dir(),
        active_app_ids,
        STALE_FILE_MAX_AGE,
        SystemTime::now(),
    )
}

pub fn run_gc_in_dirs(
    appdata_dir: &Path,
    temp_dir: &Path,
    apps_dir: &Path,
    icons_cache_dir: &Path,
    active_app_ids: &HashSet<String>,
    max_age: Duration,
    now: SystemTime,
) -> GcReport {
    let mut report = GcReport::default();

    clean_orphaned_json_temps(appdata_dir, now, &mut report);
    clean_temp_dir(temp_dir, max_age, now, &mut report);
    clean_apps_download_temps(apps_dir, now, &mut report);
    clean_icons_cache_dir(icons_cache_dir, active_app_ids, max_age, now, &mut report);

    report
}

fn is_download_temp(file_name_lower: &str) -> bool {
    file_name_lower.ends_with(".download_tmp") || file_name_lower.ends_with(".tmp")
}

fn is_leftover_installer(file_name_lower: &str) -> bool {
    file_name_lower == "foidyhubsetup.exe"
        || file_name_lower.ends_with("_setup.exe")
        || file_name_lower.ends_with("-setup.exe")
}

fn is_older_than(meta: &fs::Metadata, now: SystemTime, max_age: Duration) -> bool {
    meta.modified()
        .ok()
        .and_then(|mtime| now.duration_since(mtime).ok())
        .is_some_and(|age| age >= max_age)
}

fn remove_file_and_record(path: &Path, size: u64, report: &mut GcReport) {
    if fs::remove_file(path).is_ok() {
        report.record_removal(size);
    }
}

fn clean_orphaned_json_temps(appdata_dir: &Path, now: SystemTime, report: &mut GcReport) {
    let Ok(entries) = fs::read_dir(appdata_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let name_lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name_lower.ends_with(".json.tmp")
            || (name_lower.contains(".json.") && name_lower.ends_with(".tmp"))
        {
            if let Ok(meta) = entry.metadata() {
                if is_older_than(&meta, now, ORPHAN_TEMP_MIN_AGE) {
                    remove_file_and_record(&path, meta.len(), report);
                }
            }
        }
    }
}

fn clean_temp_dir(temp_dir: &Path, max_age: Duration, now: SystemTime, report: &mut GcReport) {
    let Ok(entries) = fs::read_dir(temp_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };

        if file_type.is_dir() {
            clean_temp_dir(&path, max_age, now, report);
            let is_empty = fs::read_dir(&path)
                .map(|mut d| d.next().is_none())
                .unwrap_or(false);
            if is_empty {
                let _ = fs::remove_dir(&path);
            }
            continue;
        }

        if !file_type.is_file() {
            continue;
        }

        let name_lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let meta = entry.metadata().ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);

        let is_old_temp = meta
            .as_ref()
            .is_some_and(|m| is_older_than(m, now, ORPHAN_TEMP_MIN_AGE));
        let should_remove = ((is_download_temp(&name_lower) || is_leftover_installer(&name_lower))
            && is_old_temp)
            || meta
                .as_ref()
                .is_some_and(|m| is_older_than(m, now, max_age));

        if should_remove {
            remove_file_and_record(&path, size, report);
        }
    }
}

fn clean_apps_download_temps(apps_dir: &Path, now: SystemTime, report: &mut GcReport) {
    let Ok(app_folders) = fs::read_dir(apps_dir) else {
        return;
    };
    for folder in app_folders.flatten() {
        if !folder.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Ok(files) = fs::read_dir(folder.path()) else {
            continue;
        };
        for file in files.flatten() {
            if !file.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let name_lower = file.file_name().to_string_lossy().to_ascii_lowercase();
            if name_lower.ends_with(".download_tmp") {
                if let Ok(meta) = file.metadata() {
                    if is_older_than(&meta, now, ORPHAN_TEMP_MIN_AGE) {
                        remove_file_and_record(&file.path(), meta.len(), report);
                    }
                }
            }
        }
    }
}

fn clean_icons_cache_dir(
    icons_cache_dir: &Path,
    active_app_ids: &HashSet<String>,
    max_age: Duration,
    now: SystemTime,
    report: &mut GcReport,
) {
    let Ok(entries) = fs::read_dir(icons_cache_dir) else {
        return;
    };

    let active_lower: HashSet<String> = active_app_ids
        .iter()
        .map(|id| id.to_ascii_lowercase())
        .collect();

    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        let name_lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let meta = entry.metadata().ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);

        if is_download_temp(&name_lower) {
            if meta
                .as_ref()
                .is_some_and(|m| is_older_than(m, now, ORPHAN_TEMP_MIN_AGE))
            {
                remove_file_and_record(&path, size, report);
            }
            continue;
        }

        let stem_lower = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();

        let is_active = !stem_lower.is_empty() && active_lower.contains(&stem_lower);
        if !is_active && meta.as_ref().is_some_and(|m| is_older_than(m, now, max_age)) {
            remove_file_and_record(&path, size, report);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn make_temp_sandbox(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "foidyhub_gc_test_{}_{}_{}",
            name,
            std::process::id(),
            nanos
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn gc_removes_temp_fragments_installers_and_stale_cache_only() {
        let root = make_temp_sandbox("basic");
        let temp_dir = root.join("temp");
        let apps_dir = root.join("apps");
        let app_sub = apps_dir.join("sample-app");
        let icons_dir = root.join("cache").join("icons");

        fs::create_dir_all(&temp_dir).expect("create temp");
        fs::create_dir_all(&app_sub).expect("create app sub");
        fs::create_dir_all(&icons_dir).expect("create icons");

        fs::write(root.join("catalog_cache.json.tmp"), b"orphan").expect("write json tmp");
        fs::write(root.join("config.json.42.0.tmp"), b"atomic tmp").expect("write atomic tmp");
        fs::write(root.join("config.json"), b"{}").expect("write config");
        fs::write(root.join("config.json.bak"), b"{}").expect("write config bak");
        fs::write(temp_dir.join("FoidyHubSetup.exe"), b"installer").expect("write hub setup");
        fs::write(temp_dir.join("sample-app_setup.exe"), b"app setup").expect("write app setup");
        fs::write(temp_dir.join("partial.download_tmp"), b"chunk").expect("write dl tmp");
        fs::write(temp_dir.join("fresh_note.txt"), b"fresh").expect("write fresh");
        fs::write(app_sub.join("SampleApp.exe.download_tmp"), b"half").expect("write app tmp");
        fs::write(app_sub.join("SampleApp.exe"), b"exe").expect("write app exe");
        fs::write(icons_dir.join("sample-app.png"), b"png").expect("write active icon");
        fs::write(icons_dir.join("removed_app.png"), b"oldpng").expect("write stale icon");
        fs::write(icons_dir.join("broken.png.download_tmp"), b"tmp").expect("write icon tmp");

        let mut active = HashSet::new();
        active.insert("sample-app".to_string());

        let future_now = SystemTime::now() + Duration::from_secs(8 * 24 * 60 * 60);
        let report = run_gc_in_dirs(
            &root,
            &temp_dir,
            &apps_dir,
            &icons_dir,
            &active,
            STALE_FILE_MAX_AGE,
            future_now,
        );

        assert!(!root.join("catalog_cache.json.tmp").exists());
        assert!(!root.join("config.json.42.0.tmp").exists());
        assert!(root.join("config.json").exists());
        assert!(root.join("config.json.bak").exists());
        assert!(!temp_dir.join("FoidyHubSetup.exe").exists());
        assert!(!temp_dir.join("sample-app_setup.exe").exists());
        assert!(!temp_dir.join("partial.download_tmp").exists());
        assert!(!temp_dir.join("fresh_note.txt").exists());
        assert!(!app_sub.join("SampleApp.exe.download_tmp").exists());
        assert!(app_sub.join("SampleApp.exe").exists());
        assert!(icons_dir.join("sample-app.png").exists());
        assert!(!icons_dir.join("removed_app.png").exists());
        assert!(!icons_dir.join("broken.png.download_tmp").exists());
        assert_eq!(report.removed_files, 9);
        assert!(report.freed_bytes > 0);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn gc_keeps_fresh_unreferenced_icons_and_fresh_temp_misc() {
        let root = make_temp_sandbox("fresh");
        let temp_dir = root.join("temp");
        let apps_dir = root.join("apps");
        let icons_dir = root.join("cache").join("icons");

        fs::create_dir_all(&temp_dir).expect("create temp");
        fs::create_dir_all(&apps_dir).expect("create apps");
        fs::create_dir_all(&icons_dir).expect("create icons");

        fs::write(temp_dir.join("recent.log"), b"log").expect("write recent log");
        fs::write(icons_dir.join("other.png"), b"icon").expect("write fresh icon");

        let active = HashSet::new();
        let report = run_gc_in_dirs(
            &root,
            &temp_dir,
            &apps_dir,
            &icons_dir,
            &active,
            STALE_FILE_MAX_AGE,
            SystemTime::now(),
        );

        assert!(temp_dir.join("recent.log").exists());
        assert!(icons_dir.join("other.png").exists());
        assert_eq!(report.removed_files, 0);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn gc_preserves_fresh_active_temp_files_and_removes_them_after_grace_period() {
        let root = make_temp_sandbox("fresh_tmp");
        let temp_dir = root.join("temp");
        let apps_dir = root.join("apps");
        let app_sub = apps_dir.join("sample-app");
        let icons_dir = root.join("cache").join("icons");

        fs::create_dir_all(&temp_dir).expect("create temp");
        fs::create_dir_all(&app_sub).expect("create app sub");
        fs::create_dir_all(&icons_dir).expect("create icons");

        fs::write(root.join("config.json.42.0.tmp"), b"active write").expect("write json tmp");
        fs::write(temp_dir.join("partial.download_tmp"), b"active dl").expect("write dl tmp");
        fs::write(app_sub.join("SampleApp.exe.download_tmp"), b"active app")
            .expect("write app tmp");
        fs::write(icons_dir.join("icon.png.download_tmp"), b"active icon")
            .expect("write icon tmp");

        let active = HashSet::new();
        let fresh_report = run_gc_in_dirs(
            &root,
            &temp_dir,
            &apps_dir,
            &icons_dir,
            &active,
            STALE_FILE_MAX_AGE,
            SystemTime::now(),
        );
        assert_eq!(fresh_report.removed_files, 0);
        assert!(root.join("config.json.42.0.tmp").exists());
        assert!(temp_dir.join("partial.download_tmp").exists());
        assert!(app_sub.join("SampleApp.exe.download_tmp").exists());
        assert!(icons_dir.join("icon.png.download_tmp").exists());

        let aged_now = SystemTime::now() + ORPHAN_TEMP_MIN_AGE + Duration::from_secs(10);
        let aged_report = run_gc_in_dirs(
            &root,
            &temp_dir,
            &apps_dir,
            &icons_dir,
            &active,
            STALE_FILE_MAX_AGE,
            aged_now,
        );
        assert_eq!(aged_report.removed_files, 4);
        assert!(!root.join("config.json.42.0.tmp").exists());
        assert!(!temp_dir.join("partial.download_tmp").exists());
        assert!(!app_sub.join("SampleApp.exe.download_tmp").exists());
        assert!(!icons_dir.join("icon.png.download_tmp").exists());

        let _ = fs::remove_dir_all(&root);
    }
}
