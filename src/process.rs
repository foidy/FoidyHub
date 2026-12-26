use crate::error::AppError;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use sysinfo::{Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

fn get_shared_system() -> &'static Mutex<System> {
    static SYS: OnceLock<Mutex<System>> = OnceLock::new();
    SYS.get_or_init(|| Mutex::new(System::new()))
}

fn refresh_process_names_and_paths(sys: &mut System) {
    let refresh_kind = ProcessRefreshKind::new().with_exe(UpdateKind::OnlyIfNotSet);
    sys.refresh_processes_specifics(ProcessesToUpdate::All, refresh_kind);
}

fn normalize_win_path(p: &Path) -> String {
    let s = p.to_string_lossy().to_lowercase().replace('/', "\\");
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

fn is_path_under_dir(exe_path: &Path, dir: &Path) -> bool {
    let mut dir_norm = normalize_win_path(dir);
    if !dir_norm.ends_with('\\') {
        dir_norm.push('\\');
    }
    let proc_norm = normalize_win_path(exe_path);
    proc_norm.starts_with(&dir_norm)
}

fn is_process_in_apps_dir(proc_exe: Option<&Path>) -> bool {
    let Some(exe_path) = proc_exe else {
        return true;
    };
    if exe_path.as_os_str().is_empty() {
        return true;
    }
    is_path_under_dir(exe_path, &crate::config::get_apps_dir())
}

fn process_matches_expected_path(proc_exe: Option<&Path>, expected_norm: Option<&str>) -> bool {
    match (proc_exe, expected_norm) {
        (Some(proc_path), Some(exp)) if !proc_path.as_os_str().is_empty() => {
            normalize_win_path(proc_path) == exp
        }
        (proc_exe, None) => is_process_in_apps_dir(proc_exe),
        _ => true,
    }
}

#[cfg(windows)]
fn query_process_session_id(pid: u32) -> Option<u32> {
    use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    let mut session_id: u32 = 0;
    unsafe {
        ProcessIdToSessionId(pid, &mut session_id)
            .is_ok()
            .then_some(session_id)
    }
}

#[cfg(not(windows))]
fn query_process_session_id(_pid: u32) -> Option<u32> {
    None
}

#[cfg(windows)]
fn current_process_session_id() -> Option<u32> {
    use windows::Win32::System::Threading::GetCurrentProcessId;
    let pid = unsafe { GetCurrentProcessId() };
    query_process_session_id(pid)
}

#[cfg(not(windows))]
fn current_process_session_id() -> Option<u32> {
    None
}

#[cfg(windows)]
fn collect_process_sessions() -> HashMap<u32, u32> {
    use windows::Win32::System::RemoteDesktop::{
        WTSEnumerateProcessesW, WTSFreeMemory, WTS_CURRENT_SERVER_HANDLE, WTS_PROCESS_INFOW,
    };

    let mut sessions = HashMap::new();
    unsafe {
        let mut info_ptr: *mut WTS_PROCESS_INFOW = std::ptr::null_mut();
        let mut count: u32 = 0;
        if WTSEnumerateProcessesW(
            WTS_CURRENT_SERVER_HANDLE,
            0,
            1,
            &mut info_ptr,
            &mut count,
        )
        .is_ok()
            && !info_ptr.is_null()
        {
            let slice = std::slice::from_raw_parts(info_ptr, count as usize);
            for item in slice {
                if item.ProcessId != 0 {
                    sessions.insert(item.ProcessId, item.SessionId);
                }
            }
            WTSFreeMemory(info_ptr as *mut _);
        }
    }
    sessions
}

#[cfg(not(windows))]
fn collect_process_sessions() -> HashMap<u32, u32> {
    HashMap::new()
}

#[cfg(windows)]
fn collect_active_service_pids() -> HashSet<u32> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_MORE_DATA;
    use windows::Win32::System::Services::{
        CloseServiceHandle, EnumServicesStatusExW, OpenSCManagerW, ENUM_SERVICE_STATUS_PROCESSW,
        SC_ENUM_PROCESS_INFO, SC_HANDLE, SC_MANAGER_ENUMERATE_SERVICE, SERVICE_ACTIVE,
        SERVICE_WIN32,
    };

    struct ScmGuard(SC_HANDLE);
    impl Drop for ScmGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseServiceHandle(self.0);
            }
        }
    }

    let mut pids = HashSet::new();
    unsafe {
        let Ok(scm) = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_ENUMERATE_SERVICE)
        else {
            return pids;
        };
        let _guard = ScmGuard(scm);

        let mut bytes_needed: u32 = 0;
        let mut services_returned: u32 = 0;
        let mut resume_handle: u32 = 0;

        let _ = EnumServicesStatusExW(
            scm,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_ACTIVE,
            None,
            &mut bytes_needed,
            &mut services_returned,
            Some(&mut resume_handle),
            PCWSTR::null(),
        );

        if bytes_needed == 0 {
            return pids;
        }

        let mut buf_size = (bytes_needed as usize).saturating_add(4096);
        for _ in 0..4 {
            let word_count = buf_size.div_ceil(std::mem::size_of::<usize>());
            let mut aligned_buf = vec![0usize; word_count];
            let byte_len = word_count * std::mem::size_of::<usize>();
            let byte_slice =
                std::slice::from_raw_parts_mut(aligned_buf.as_mut_ptr() as *mut u8, byte_len);

            bytes_needed = 0;
            services_returned = 0;
            resume_handle = 0;

            match EnumServicesStatusExW(
                scm,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_ACTIVE,
                Some(byte_slice),
                &mut bytes_needed,
                &mut services_returned,
                Some(&mut resume_handle),
                PCWSTR::null(),
            ) {
                Ok(()) => {
                    let entry_size = std::mem::size_of::<ENUM_SERVICE_STATUS_PROCESSW>();
                    let max_entries = byte_len / entry_size;
                    let count = (services_returned as usize).min(max_entries);
                    let entries = std::slice::from_raw_parts(
                        aligned_buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW,
                        count,
                    );
                    for entry in entries {
                        let pid = entry.ServiceStatusProcess.dwProcessId;
                        if pid != 0 {
                            pids.insert(pid);
                        }
                    }
                    break;
                }
                Err(err) if err.code() == ERROR_MORE_DATA.into() => {
                    buf_size = buf_size.max(
                        byte_len
                            .saturating_add(bytes_needed as usize)
                            .saturating_add(4096),
                    );
                }
                Err(_) => break,
            }
        }
    }
    pids
}

#[cfg(not(windows))]
fn collect_active_service_pids() -> HashSet<u32> {
    HashSet::new()
}

fn collect_services_exe_pids(sys: &System) -> HashSet<u32> {
    #[cfg(windows)]
    {
        sys.processes()
            .values()
            .filter(|p| p.name().to_string_lossy().eq_ignore_ascii_case("services.exe"))
            .map(|p| p.pid().as_u32())
            .collect()
    }
    #[cfg(not(windows))]
    {
        let _ = sys;
        HashSet::new()
    }
}

struct ProcessFilterContext {
    current_session_id: Option<u32>,
    pid_sessions: HashMap<u32, u32>,
    service_pids: HashSet<u32>,
    services_exe_pids: HashSet<u32>,
}

impl ProcessFilterContext {
    fn collect(sys: &System) -> Self {
        Self {
            current_session_id: current_process_session_id(),
            pid_sessions: collect_process_sessions(),
            service_pids: collect_active_service_pids(),
            services_exe_pids: collect_services_exe_pids(sys),
        }
    }

    fn is_interactive_user_pid_with_session(
        &self,
        pid: u32,
        parent_pid: Option<u32>,
        proc_session: Option<u32>,
    ) -> bool {
        if self.service_pids.contains(&pid) {
            return false;
        }
        if let Some(ppid) = parent_pid {
            if self.services_exe_pids.contains(&ppid) {
                return false;
            }
        }
        if let Some(sid) = proc_session {
            if sid == 0 {
                return false;
            }
            if let Some(cur) = self.current_session_id {
                if cur != 0 && sid != cur {
                    return false;
                }
            }
        }
        true
    }

    fn is_user_app_process(&self, process: &Process) -> bool {
        let pid = process.pid().as_u32();
        let parent_pid = process.parent().map(|p| p.as_u32());
        let proc_session = self
            .pid_sessions
            .get(&pid)
            .copied()
            .or_else(|| query_process_session_id(pid));
        self.is_interactive_user_pid_with_session(pid, parent_pid, proc_session)
    }
}

#[cfg(windows)]
pub struct OwnedProcessHandle(usize);

#[cfg(windows)]
impl OwnedProcessHandle {
    fn from_raw(handle: windows::Win32::Foundation::HANDLE) -> Option<Self> {
        if handle.is_invalid() || handle.0.is_null() {
            None
        } else {
            Some(Self(handle.0 as usize))
        }
    }

    fn as_raw(&self) -> windows::Win32::Foundation::HANDLE {
        windows::Win32::Foundation::HANDLE(self.0 as *mut std::ffi::c_void)
    }
}

#[cfg(windows)]
impl Drop for OwnedProcessHandle {
    fn drop(&mut self) {
        use windows::Win32::Foundation::CloseHandle;
        unsafe {
            let _ = CloseHandle(self.as_raw());
        }
    }
}

pub enum SpawnedProcess {
    Child(std::process::Child),
    #[cfg(windows)]
    WinHandle(OwnedProcessHandle),
    Detached,
}

impl SpawnedProcess {
    pub fn wait_for_exit(self) -> bool {
        match self {
            Self::Child(mut child) => {
                let _ = child.wait();
                true
            }
            #[cfg(windows)]
            Self::WinHandle(handle) => {
                use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
                unsafe {
                    let _ = WaitForSingleObject(handle.as_raw(), INFINITE);
                }
                true
            }
            Self::Detached => false,
        }
    }
}

#[cfg(windows)]
fn launch_with_shell_execute(
    exe_path: &Path,
    dir: &Path,
    verb: &str,
) -> Result<SpawnedProcess, AppError> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_CANCELLED;
    use windows::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let path_wide: Vec<u16> = exe_path.as_os_str().encode_wide().chain(Some(0)).collect();
    let verb_wide: Vec<u16> = OsStr::new(verb).encode_wide().chain(Some(0)).collect();
    let dir_wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();

    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        lpVerb: PCWSTR(verb_wide.as_ptr()),
        lpFile: PCWSTR(path_wide.as_ptr()),
        lpDirectory: PCWSTR(dir_wide.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };

    unsafe {
        if let Err(err) = ShellExecuteExW(&mut sei) {
            if err.code() == ERROR_CANCELLED.into() {
                return Err(AppError::LaunchCancelledUac);
            }
            return Err(AppError::LaunchFailed {
                details: err.to_string(),
            });
        }
    }

    Ok(OwnedProcessHandle::from_raw(sei.hProcess)
        .map_or(SpawnedProcess::Detached, SpawnedProcess::WinHandle))
}

#[cfg(windows)]
pub fn launch_exe(exe_path: &Path, requires_admin: bool) -> Result<SpawnedProcess, AppError> {
    if !exe_path.exists() {
        return Err(AppError::ExeNotFound {
            path: exe_path.display().to_string(),
        });
    }

    let dir = exe_path.parent().unwrap_or(exe_path);

    if requires_admin {
        return launch_with_shell_execute(exe_path, dir, "runas");
    }

    match std::process::Command::new(exe_path)
        .current_dir(dir)
        .spawn()
    {
        Ok(child) => Ok(SpawnedProcess::Child(child)),
        Err(e) => {
            if e.raw_os_error() == Some(740) {
                launch_with_shell_execute(exe_path, dir, "runas")
            } else {
                match launch_with_shell_execute(exe_path, dir, "open") {
                    Ok(proc_handle) => Ok(proc_handle),
                    Err(_) => Err(AppError::LaunchFailed {
                        details: e.to_string(),
                    }),
                }
            }
        }
    }
}

#[cfg(not(windows))]
pub fn launch_exe(exe_path: &Path, _requires_admin: bool) -> Result<SpawnedProcess, AppError> {
    let dir = exe_path.parent().unwrap_or(exe_path);
    let child = std::process::Command::new(exe_path)
        .current_dir(dir)
        .spawn()
        .map_err(|e| AppError::LaunchFailed {
            details: e.to_string(),
        })?;
    Ok(SpawnedProcess::Child(child))
}

pub fn is_exe_running_at(exe_name: &str, expected_exe_path: Option<&Path>) -> bool {
    if exe_name.trim().is_empty() {
        return false;
    }
    let target = exe_name.to_lowercase();
    let expected_norm = expected_exe_path.map(normalize_win_path);
    let mut sys = match get_shared_system().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    refresh_process_names_and_paths(&mut sys);
    let mut filter: Option<ProcessFilterContext> = None;
    sys.processes().values().any(|p| {
        if p.name().to_string_lossy().to_lowercase() != target {
            return false;
        }
        let ctx = filter.get_or_insert_with(|| ProcessFilterContext::collect(&sys));
        if !ctx.is_user_app_process(p) {
            return false;
        }
        process_matches_expected_path(p.exe(), expected_norm.as_deref())
    })
}

pub fn get_running_apps_by_paths(
    targets: &[(String, String, Option<std::path::PathBuf>)],
) -> std::collections::HashSet<String> {
    let mut running_ids = std::collections::HashSet::new();
    if targets.is_empty() {
        return running_ids;
    }

    let prepared: Vec<(&str, String, Option<String>)> = targets
        .iter()
        .filter(|(_, exe, _)| !exe.trim().is_empty())
        .map(|(id, exe, path)| {
            (
                id.as_str(),
                exe.to_lowercase(),
                path.as_deref().map(normalize_win_path),
            )
        })
        .collect();
    if prepared.is_empty() {
        return running_ids;
    }

    let target_names: std::collections::HashSet<&str> =
        prepared.iter().map(|(_, exe, _)| exe.as_str()).collect();

    let mut sys = match get_shared_system().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    refresh_process_names_and_paths(&mut sys);
    let mut filter: Option<ProcessFilterContext> = None;

    for process in sys.processes().values() {
        let name = process.name().to_string_lossy().to_lowercase();
        if !target_names.contains(name.as_str()) {
            continue;
        }
        let ctx = filter.get_or_insert_with(|| ProcessFilterContext::collect(&sys));
        if !ctx.is_user_app_process(process) {
            continue;
        }
        let proc_path = process.exe();
        for (id, target_exe, expected_norm) in &prepared {
            if name != *target_exe {
                continue;
            }
            if process_matches_expected_path(proc_path, expected_norm.as_deref()) {
                running_ids.insert((*id).to_string());
            }
        }
    }
    running_ids
}

#[cfg(windows)]
fn run_elevated_and_wait(
    exe_path: &Path,
    args: &[&str],
    show_window: bool,
) -> Result<u32, AppError> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};

    let verb_wide: Vec<u16> = OsStr::new("runas").encode_wide().chain(Some(0)).collect();
    let file_wide: Vec<u16> = exe_path.as_os_str().encode_wide().chain(Some(0)).collect();
    let params = args.join(" ");
    let params_wide: Vec<u16> = OsStr::new(&params).encode_wide().chain(Some(0)).collect();

    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        lpVerb: PCWSTR(verb_wide.as_ptr()),
        lpFile: PCWSTR(file_wide.as_ptr()),
        lpParameters: PCWSTR(params_wide.as_ptr()),
        nShow: if show_window { SW_SHOWNORMAL.0 } else { SW_HIDE.0 },
        ..Default::default()
    };

    unsafe {
        if let Err(err) = ShellExecuteExW(&mut sei) {
            if err.code() == ERROR_CANCELLED.into() {
                return Err(AppError::InstallCancelledUac);
            }
            return Err(AppError::InstallerElevatedFailed {
                details: err.to_string(),
            });
        }

        let mut exit_code: u32 = 0;
        if !sei.hProcess.is_invalid() {
            let _ = WaitForSingleObject(sei.hProcess, INFINITE);
            let _ = GetExitCodeProcess(sei.hProcess, &mut exit_code);
            let _ = CloseHandle(sei.hProcess);
        }
        Ok(exit_code)
    }
}

fn interpret_installer_exit_code(code: i32) -> Result<(), AppError> {
    match code {
        0 => Ok(()),
        2 | 5 => Err(AppError::InstallCancelled),
        other => Err(AppError::InstallerExitCode { code: other }),
    }
}

fn run_installer_and_wait_inner(
    exe_path: &Path,
    args: &[&str],
    show_window: bool,
) -> Result<(), AppError> {
    if !exe_path.exists() {
        return Err(AppError::InstallerNotFound {
            path: exe_path.display().to_string(),
        });
    }
    let dir = exe_path.parent().unwrap_or(exe_path);

    match std::process::Command::new(exe_path)
        .args(args)
        .current_dir(dir)
        .status()
    {
        Ok(status) => interpret_installer_exit_code(status.code().unwrap_or(-1)),
        Err(e) => {
            #[cfg(windows)]
            if e.raw_os_error() == Some(740) || e.raw_os_error() == Some(5) {
                let code = run_elevated_and_wait(exe_path, args, show_window)?;
                return interpret_installer_exit_code(code as i32);
            }
            #[cfg(not(windows))]
            let _ = show_window;
            Err(AppError::InstallerLaunchFailed {
                details: e.to_string(),
            })
        }
    }
}

pub fn run_silent_installer_and_wait(exe_path: &Path, args: &[&str]) -> Result<(), AppError> {
    run_installer_and_wait_inner(exe_path, args, false)
}

pub fn run_interactive_installer_and_wait(exe_path: &Path, args: &[&str]) -> Result<(), AppError> {
    run_installer_and_wait_inner(exe_path, args, true)
}

pub fn get_running_exes(targets: &[&str]) -> std::collections::HashSet<String> {
    let mut running = std::collections::HashSet::new();
    if targets.is_empty() {
        return running;
    }
    let target_set: std::collections::HashSet<String> =
        targets.iter().map(|s| s.to_lowercase()).collect();

    let mut sys = match get_shared_system().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    refresh_process_names_and_paths(&mut sys);
    let mut filter: Option<ProcessFilterContext> = None;

    for process in sys.processes().values() {
        let name = process.name().to_string_lossy().to_lowercase();
        if target_set.contains(&name) {
            let ctx = filter.get_or_insert_with(|| ProcessFilterContext::collect(&sys));
            if ctx.is_user_app_process(process) && is_process_in_apps_dir(process.exe()) {
                running.insert(name);
            }
        }
    }
    running
}

fn build_taskkill_args(pids: &[u32]) -> String {
    let mut args = String::from("/F");
    for pid in pids {
        args.push_str(&format!(" /PID {}", pid));
    }
    args
}

#[cfg(windows)]
fn kill_pids_elevated(pids: &[u32]) -> Result<(), AppError> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    if pids.is_empty() {
        return Ok(());
    }

    let taskkill_path = std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join("System32").join("taskkill.exe"))
        .filter(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from("taskkill.exe"));

    let verb_wide: Vec<u16> = OsStr::new("runas").encode_wide().chain(Some(0)).collect();
    let file_wide: Vec<u16> = taskkill_path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let params = build_taskkill_args(pids);
    let params_wide: Vec<u16> = OsStr::new(&params).encode_wide().chain(Some(0)).collect();

    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        lpVerb: PCWSTR(verb_wide.as_ptr()),
        lpFile: PCWSTR(file_wide.as_ptr()),
        lpParameters: PCWSTR(params_wide.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };

    unsafe {
        if let Err(err) = ShellExecuteExW(&mut sei) {
            if err.code() == ERROR_CANCELLED.into() {
                return Err(AppError::StopCancelledUac);
            }
            return Err(AppError::StopElevatedFailed {
                details: err.to_string(),
            });
        }

        if !sei.hProcess.is_invalid() {
            let _ = WaitForSingleObject(sei.hProcess, 15_000);
            let mut _exit_code: u32 = 0;
            let _ = GetExitCodeProcess(sei.hProcess, &mut _exit_code);
            let _ = CloseHandle(sei.hProcess);
        }
    }

    Ok(())
}

pub fn kill_exe(exe_name: &str, expected_exe_path: Option<&Path>) -> Result<usize, AppError> {
    if exe_name.trim().is_empty() {
        return Ok(0);
    }
    let target = exe_name.to_lowercase();
    let expected_norm = expected_exe_path.map(normalize_win_path);

    let (count, still_alive) = {
        let mut sys = match get_shared_system().lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        refresh_process_names_and_paths(&mut sys);
        let mut filter: Option<ProcessFilterContext> = None;
        let mut count = 0;
        let mut failed_pids = Vec::new();

        for process in sys.processes().values() {
            if process.name().to_string_lossy().to_lowercase() != target {
                continue;
            }
            let ctx = filter.get_or_insert_with(|| ProcessFilterContext::collect(&sys));
            if !ctx.is_user_app_process(process) {
                continue;
            }
            if process_matches_expected_path(process.exe(), expected_norm.as_deref()) {
                if process.kill() {
                    count += 1;
                } else {
                    failed_pids.push(process.pid());
                }
            }
        }

        if failed_pids.is_empty() {
            return Ok(count);
        }

        refresh_process_names_and_paths(&mut sys);
        let still_alive: Vec<sysinfo::Pid> = failed_pids
            .into_iter()
            .filter(|pid| sys.processes().contains_key(pid))
            .collect();

        (count, still_alive)
    };

    if still_alive.is_empty() {
        return Ok(count);
    }

    #[cfg(windows)]
    {
        let pid_u32s: Vec<u32> = still_alive.iter().map(|p| p.as_u32()).collect();
        kill_pids_elevated(&pid_u32s)?;

        let check_remaining = || {
            let mut sys = match get_shared_system().lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            refresh_process_names_and_paths(&mut sys);
            still_alive
                .iter()
                .filter(|pid| sys.processes().contains_key(pid))
                .count()
        };

        let mut remaining = check_remaining();
        if remaining > 0 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            remaining = check_remaining();
        }

        if remaining > 0 {
            return Err(AppError::StopPermissionDenied);
        }

        Ok(count + still_alive.len())
    }

    #[cfg(not(windows))]
    {
        let _ = count;
        Err(AppError::StopPermissionDenied)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_path_under_dir_requires_path_separator_boundary() {
        let apps_dir = Path::new(r"C:\Users\Test\AppData\Roaming\FoidyTechnologies\FoidyHub\apps");
        assert!(is_path_under_dir(
            Path::new(r"C:\Users\Test\AppData\Roaming\FoidyTechnologies\FoidyHub\apps\aligna\Aligna.exe"),
            apps_dir
        ));
        assert!(!is_path_under_dir(
            Path::new(r"C:\Users\Test\AppData\Roaming\FoidyTechnologies\FoidyHub\apps_other\Aligna.exe"),
            apps_dir
        ));
    }

    #[test]
    fn interpret_installer_exit_code_handles_ok_cancel_and_error() {
        assert!(interpret_installer_exit_code(0).is_ok());
        assert_eq!(interpret_installer_exit_code(2), Err(AppError::InstallCancelled));
        assert_eq!(interpret_installer_exit_code(5), Err(AppError::InstallCancelled));
        assert_eq!(
            interpret_installer_exit_code(1),
            Err(AppError::InstallerExitCode { code: 1 })
        );
    }

    #[test]
    fn build_taskkill_args_formats_single_and_multiple_pids() {
        assert_eq!(build_taskkill_args(&[42]), "/F /PID 42");
        assert_eq!(build_taskkill_args(&[100, 200, 300]), "/F /PID 100 /PID 200 /PID 300");
    }

    #[test]
    fn kill_exe_handles_empty_and_missing_process() {
        assert_eq!(kill_exe("", None).unwrap(), 0);
        assert_eq!(kill_exe("   ", None).unwrap(), 0);
        assert_eq!(
            kill_exe("__nonexistent_foidy_test_process_12345__.exe", None).unwrap(),
            0
        );
    }

    #[test]
    fn spawned_process_wait_for_exit_handles_detached_and_child() {
        assert!(!SpawnedProcess::Detached.wait_for_exit());

        #[cfg(windows)]
        {
            let child = std::process::Command::new("cmd")
                .args(["/C", "exit", "0"])
                .spawn()
                .expect("cmd /C exit 0 should spawn");
            assert!(SpawnedProcess::Child(child).wait_for_exit());
        }
    }

    #[test]
    fn process_filter_excludes_services_session_zero_and_other_sessions() {
        let mut service_pids = HashSet::new();
        service_pids.insert(27568);

        let mut services_exe_pids = HashSet::new();
        services_exe_pids.insert(1068);

        let ctx = ProcessFilterContext {
            current_session_id: Some(1),
            pid_sessions: HashMap::new(),
            service_pids,
            services_exe_pids,
        };

        assert!(ctx.is_interactive_user_pid_with_session(5064, Some(21320), Some(1)));
        assert!(ctx.is_interactive_user_pid_with_session(5065, Some(21320), None));

        assert!(!ctx.is_interactive_user_pid_with_session(27568, Some(1068), Some(0)));
        assert!(!ctx.is_interactive_user_pid_with_session(27568, Some(21320), None));
        assert!(!ctx.is_interactive_user_pid_with_session(27568, Some(21320), Some(1)));

        assert!(!ctx.is_interactive_user_pid_with_session(30000, Some(1068), None));

        assert!(!ctx.is_interactive_user_pid_with_session(30001, Some(27568), Some(0)));

        assert!(!ctx.is_interactive_user_pid_with_session(30002, Some(21320), Some(2)));
    }

    #[cfg(windows)]
    #[test]
    fn windows_process_filter_collect_detects_services_and_allows_current_process() {
        let mut sys = System::new();
        refresh_process_names_and_paths(&mut sys);
        let ctx = ProcessFilterContext::collect(&sys);

        assert!(
            !ctx.service_pids.is_empty(),
            "SCM should report active Windows service PIDs"
        );
        assert!(
            !ctx.services_exe_pids.is_empty(),
            "services.exe should be present in process list"
        );
        assert!(
            !ctx.pid_sessions.is_empty(),
            "WTSEnumerateProcessesW should populate process session IDs"
        );

        let my_pid = sysinfo::Pid::from_u32(std::process::id());
        let my_proc = sys.process(my_pid).expect("current test process should exist");
        if ctx.current_session_id != Some(0) {
            assert!(
                ctx.is_user_app_process(my_proc),
                "current interactive process must not be filtered out"
            );
        }

        for &svc_pid in &ctx.service_pids {
            if let Some(proc_ref) = sys.process(sysinfo::Pid::from_u32(svc_pid)) {
                assert!(
                    !ctx.is_user_app_process(proc_ref),
                    "active service PID {svc_pid} must be excluded"
                );
            }
        }
    }
}
