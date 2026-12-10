//! Win32 file/folder pickers, shell open, silent child launching, and piped shader pre-compilation
//! progress reader for LARP-RR.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem,
    SHCreateItemFromParsingName, SIGDN_FILESYSPATH, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};

const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x0000_8000;
const HIGH_PRIORITY_CLASS: u32 = 0x0000_0080;

#[derive(Clone, Debug, Default)]
pub struct PrecompileProgress {
    pub phase: String,
    pub done: u64,
    pub total: u64,
    pub eta_secs: u64,
    pub cached: u64,
    pub compiled: u64,
    pub finished: bool,
    pub cancelled: bool,
    pub exit_code: Option<u32>,
}

pub struct PrecompileHandle {
    pub state: Arc<Mutex<PrecompileProgress>>,
    child: Arc<Mutex<Option<Child>>>,
    cancelled: Arc<AtomicBool>,
}

impl PrecompileHandle {
    pub fn snapshot(&self) -> PrecompileProgress {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(child) = self.child.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let _ = child.kill();
        }
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.cancelled = true;
        st.finished = true;
        st.phase = "cancelled".into();
    }
}

/// Opens a Win32 file or folder picker dialog.
pub fn pick(owner: HWND, folder: bool, title: &str, start: Option<&Path>) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let mut options = dialog.GetOptions().ok()?;
        options |= FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST;
        if folder {
            options |= FOS_PICKFOLDERS;
        }
        dialog.SetOptions(options).ok()?;
        if !folder {
            let types = [
                COMDLG_FILTERSPEC { pszName: w!("Game Executable (*.exe)"), pszSpec: w!("*.exe") },
                COMDLG_FILTERSPEC { pszName: w!("All files"), pszSpec: w!("*.*") },
            ];
            let _ = dialog.SetFileTypes(&types);
        }
        let _ = dialog.SetTitle(&HSTRING::from(title));
        let at = start.and_then(|p| if p.is_dir() { Some(p.to_owned()) } else { p.parent().map(Path::to_owned) });
        if let Some(at) = at.filter(|p| p.is_dir())
            && let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(at.as_os_str()), None)
        {
            let _ = dialog.SetFolder(&item);
        }
        dialog.Show(Some(owner)).ok()?;
        let item = dialog.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        path.map(PathBuf::from)
    }
}

/// Opens a file or folder in its default Windows application.
pub fn open(path: &Path) -> bool {
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(path.as_os_str()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    r.0 as isize > 32
}

/// Launches `exe` directly without popping up a black console window, redirecting stdout/stderr
/// to `log_path`. Posts `done_msg` with the exit code when finished.
pub fn launch_logged(
    exe: &Path,
    args: &[String],
    envs: &[(String, String)],
    cwd: &Path,
    log_path: &Path,
    priority: &str,
    window: HWND,
    done_msg: u32,
) -> std::io::Result<()> {
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let out = File::create(log_path)?;
    let err = out.try_clone()?;

    let mut cmd = Command::new(exe);
    cmd.args(args)
        .current_dir(cwd)
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err));

    for (k, _) in std::env::vars() {
        if k.to_ascii_uppercase().starts_with("LARP_") {
            cmd.env_remove(&k);
        }
    }
    for (k, v) in envs {
        cmd.env(k, v);
    }

    let mut flags = CREATE_NO_WINDOW;
    match priority {
        "above" => flags |= ABOVE_NORMAL_PRIORITY_CLASS,
        "high" => flags |= HIGH_PRIORITY_CLASS,
        _ => {}
    }
    cmd.creation_flags(flags);

    let mut child = cmd.spawn()?;
    let hwnd = window.0 as isize;
    std::thread::spawn(move || {
        let code = child.wait().ok().and_then(|s| s.code()).map_or(u32::MAX, |c| c as u32);
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), done_msg, WPARAM(code as usize), LPARAM(0));
        }
    });
    Ok(())
}

/// Spawns `exe precompile <scan_dir> --progress` completely hidden (`CREATE_NO_WINDOW`), reading
/// live `progress <done>/<total> <phase> <eta> <cached> <compiled>` lines from stdout to drive
/// the in-app modal progress popup.
pub fn spawn_precompile_hidden(
    exe: &Path,
    args: &[String],
    envs: &[(String, String)],
    cwd: &Path,
    window: HWND,
    progress_msg: u32,
    done_msg: u32,
) -> std::io::Result<PrecompileHandle> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);

    for (k, _) in std::env::vars() {
        if k.to_ascii_uppercase().starts_with("LARP_") {
            cmd.env_remove(&k);
        }
    }
    for (k, v) in envs {
        cmd.env(k, v);
    }

    let mut child = cmd.spawn()?;
    let stdout = child.stdout.take();
    let state = Arc::new(Mutex::new(PrecompileProgress {
        phase: "scanning".into(),
        ..Default::default()
    }));
    let child_arc = Arc::new(Mutex::new(Some(child)));
    let cancelled = Arc::new(AtomicBool::new(false));

    let st_bg = state.clone();
    let ch_bg = child_arc.clone();
    let cancel_bg = cancelled.clone();
    let hwnd = window.0 as isize;

    std::thread::spawn(move || {
        if let Some(out) = stdout {
            let reader = BufReader::new(out);
            for line in reader.lines().map_while(Result::ok) {
                if cancel_bg.load(Ordering::Acquire) {
                    break;
                }
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.first() == Some(&"progress") && parts.len() >= 4 {
                    if let Some((d, t)) = parts[1].split_once('/') {
                        let done = d.parse::<u64>().unwrap_or(0);
                        let total = t.parse::<u64>().unwrap_or(0);
                        let phase = parts[2].to_owned();
                        let eta = parts[3].parse::<u64>().unwrap_or(0);
                        let cached = parts.get(4).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
                        let compiled = parts.get(5).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
                        {
                            let mut st = st_bg.lock().unwrap_or_else(|e| e.into_inner());
                            st.done = done;
                            st.total = total;
                            st.phase = phase;
                            st.eta_secs = eta;
                            st.cached = cached;
                            st.compiled = compiled;
                        }
                        unsafe {
                            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), progress_msg, WPARAM(0), LPARAM(0));
                        }
                    }
                }
            }
        }
        let code = ch_bg
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
            .and_then(|c| c.wait().ok())
            .and_then(|s| s.code())
            .map_or(u32::MAX, |c| c as u32);
        {
            let mut st = st_bg.lock().unwrap_or_else(|e| e.into_inner());
            st.finished = true;
            st.exit_code = Some(code);
            if cancel_bg.load(Ordering::Acquire) {
                st.cancelled = true;
                st.phase = "cancelled".into();
            } else if code == 0 {
                st.phase = "done".into();
                if st.total > 0 {
                    st.done = st.total;
                }
            } else {
                st.phase = "error".into();
            }
        }
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), done_msg, WPARAM(code as usize), LPARAM(0));
        }
    });

    Ok(PrecompileHandle { state, child: child_arc, cancelled })
}

/// Runs a PowerShell script in its own console window (e.g. `agility.ps1`).
pub fn run_powershell(script: &Path, cwd: &Path, window: HWND, done_msg: u32) -> std::io::Result<()> {
    let shell = std::env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into());
    let line = format!(
        "/s /c \"powershell -NoProfile -ExecutionPolicy Bypass -File \"{}\" & pause\"",
        script.display()
    );
    let mut child = Command::new(shell)
        .raw_arg(line)
        .current_dir(cwd)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()?;
    let hwnd = window.0 as isize;
    std::thread::spawn(move || {
        let code = child.wait().ok().and_then(|s| s.code()).map_or(u32::MAX, |c| c as u32);
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), done_msg, WPARAM(code as usize), LPARAM(0));
        }
    });
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NvHeapStatus {
    Unknown,
    NotNvidia,
    Default512,
    Active(u32),
}

/// Queries `bin\larp.exe nv-profile` silently to inspect the NVIDIA shader heap profile.
pub fn query_nv_shader_heap(exe: &Path) -> NvHeapStatus {
    if !exe.is_file() {
        return NvHeapStatus::Unknown;
    }
    let Ok(out) = Command::new(exe)
        .arg("nv-profile")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return NvHeapStatus::Unknown;
    };
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if !out.status.success() {
        let lower = combined.to_ascii_lowercase();
        if lower.contains("no nvidia") || lower.contains("nvapi64.dll") {
            return NvHeapStatus::NotNvidia;
        }
        return NvHeapStatus::Unknown;
    }
    let mut active_mb: Option<u32> = None;
    for line in combined.lines() {
        if let Some((_, rest)) = line.split_once("shader heap ") {
            if let Some(num) = rest.split_whitespace().next().and_then(|s| s.parse::<u32>().ok()) {
                active_mb = Some(active_mb.map_or(num, |prev| prev.min(num)));
            } else if rest.contains("not set") {
                return NvHeapStatus::Default512;
            }
        }
    }
    match active_mb {
        Some(mb) => NvHeapStatus::Active(mb),
        None => NvHeapStatus::Default512,
    }
}

/// Applies the 2048 MiB NVIDIA shader heap profile (`nv-profile --mb 2048`).
/// Tries silently first; if the driver requires Administrator privileges, elevates via UAC.
pub fn install_nv_shader_heap(exe: &Path, cwd: &Path, window: HWND, done_msg: u32) -> std::io::Result<()> {
    let exe = exe.to_path_buf();
    let cwd = cwd.to_path_buf();
    let hwnd = window.0 as isize;
    std::thread::spawn(move || {
        let direct = Command::new(&exe)
            .args(["nv-profile", "--mb", "2048"])
            .current_dir(&cwd)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .is_ok_and(|s| s.success());
        let code = if direct {
            0u32
        } else {
            let escaped = exe.display().to_string().replace('\'', "''");
            let ps = format!(
                "$p = Start-Process -FilePath '{escaped}' -ArgumentList 'nv-profile','--mb','2048' -Verb RunAs -WindowStyle Hidden -PassThru -Wait; exit $p.ExitCode"
            );
            Command::new("powershell")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
                .current_dir(&cwd)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .ok()
                .and_then(|s| s.code())
                .map_or(1u32, |c| c as u32)
        };
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), done_msg, WPARAM(code as usize), LPARAM(0));
        }
    });
    Ok(())
}
