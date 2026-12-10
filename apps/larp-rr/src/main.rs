//! LARP-RR Launcher: custom obsidian/cyan sidebar launcher for DLSS 4.5 Ray Reconstruction,
//! simplified VRAM tuning (`Shared GPU Memory`, `Texture Cache Cap`), offline shader
//! pre-compilation (`Pre-compile Shaders`), and direct game launching.

#![windows_subsystem = "windows"]

mod gpu;
mod ini;
mod sys;
mod ui;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use ui::{BadgeTone, HitBox, HitTarget, RowModel, UiModel};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MONITORINFOEXW,
    MonitorFromWindow, ValidateRect,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F4, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR,
    VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Input::XboxController::{
    XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_LEFT,
    XINPUT_GAMEPAD_DPAD_RIGHT, XINPUT_GAMEPAD_DPAD_UP, XINPUT_GAMEPAD_LEFT_SHOULDER,
    XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_Y, XINPUT_STATE, XInputGetState,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

const WM_GAME_ENDED: u32 = WM_APP + 1;
const WM_PRECOMPILE_ENDED: u32 = WM_APP + 2;
const WM_SCRIPT_ENDED: u32 = WM_APP + 3;
const WM_PRECOMPILE_PROGRESS: u32 = WM_APP + 4;
const WM_NVPROFILE_ENDED: u32 = WM_APP + 5;

const BASE_W: f32 = 1260.0;
const BASE_H: f32 = 780.0;
const VISIBLE_ROWS: usize = 9;
const BACKDROP: [f32; 4] = [0.063, 0.086, 0.125, 1.0];

const FOLDER_KEYS: [&str; 4] = ["cache_dir", "data_dir", "dlss_dir", "fsr_dir"];
const FOLDER_LABELS: [&str; 4] = ["Shader Cache Folder", "Saves & Settings Folder", "DLSS DLL Folder", "FSR DLL Folder"];
const FOLDER_ABOUT: [&str; 4] = [
    "Where pre-compiled shaders and GPU pipelines are cached. Default uses cache\\ inside this installation.",
    "Where game saves and F10 settings.ini are stored. Default uses data\\ inside this installation.",
    "Folder containing NVIDIA DLSS & Ray Reconstruction DLLs (nvngx_dlss.dll, nvngx_dlssd.dll). Default uses bin\\dlss\\.",
    "Folder containing AMD FidelityFX FSR DLLs. Default uses bin\\fsr\\.",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    GameExe,
    Runtime,
    NvProfile,
    PrecompileRow,
    ClearShaderCache,
    SkipIntro,
    OpenLog,
    Monitor,
    Opt(&'static str),
    Folder(usize),
}

const TABS: &[&str] = &[
    "Launch & Setup",
    "Display & Picture",
    "Upscaling & RR",
    "VRAM & Memory",
    "Visual Effects",
    "Controls & Input",
    "Folders",
];

const PAGES: &[&[Item]] = &[
    // 0: Launch & Setup
    &[
        Item::GameExe,
        Item::Runtime,
        Item::NvProfile,
        Item::PrecompileRow,
        Item::ClearShaderCache,
        Item::SkipIntro,
        Item::Opt("warm_up"),
        Item::Opt("pipeline_compile"),
        Item::Opt("extra_cpu_opt"),
        Item::Opt("movies"),
        Item::Opt("priority"),
        Item::Opt("trainer"),
        Item::Opt("log_level"),
        Item::OpenLog,
    ],
    // 1: Display & Picture
    &[
        Item::Opt("frame_rate"),
        Item::Opt("resolution"),
        Item::Opt("display_mode"),
        Item::Opt("vsync"),
        Item::Monitor,
        Item::Opt("hdr"),
        Item::Opt("first_person"),
        Item::Opt("hud_placement"),
        Item::Opt("hud_scale"),
    ],
    // 2: Upscaling & RR
    &[
        Item::Opt("upscaler"),
        Item::Opt("upscaler_quality"),
        Item::Opt("dlss_rr"),
        Item::Opt("rr_model"),
        Item::Opt("rr_hit_distance"),
        Item::Opt("rr_rt_denoiser"),
        Item::Opt("rr_shadow_denoiser"),
        Item::Opt("frame_generation"),
        Item::Opt("frame_generator"),
        Item::Opt("fg_backend"),
        Item::Opt("mfg_unlocker"),
        Item::Opt("sharpening"),
        Item::Opt("luma_sharpen"),
    ],
    // 3: VRAM & Memory
    &[
        Item::Opt("shared_gpu_memory"),
        Item::Opt("texture_cache_cap"),
        Item::Opt("tex_block_mb"),
        Item::Opt("card_reserve_mb"),
        Item::Opt("stream_budget"),
        Item::Opt("texture_detail"),
        Item::Opt("driver_cache_trim"),
        Item::Opt("backbuffer_budget"),
        Item::Opt("rt_struct_cache"),
        Item::Opt("nv_user_zero"),
        Item::Opt("arena_keep"),
    ],
    // 4: Visual Effects
    &[
        Item::Opt("exposure"),
        Item::Opt("vibrance"),
        Item::Opt("vignette"),
        Item::Opt("screen_overlay"),
        Item::Opt("lens_flare"),
        Item::Opt("depth_of_field"),
    ],
    // 5: Controls & Input
    &[
        Item::Opt("controls_profile"),
        Item::Opt("mouse_look"),
        Item::Opt("mouse_smooth"),
        Item::Opt("mouse_sensitivity"),
        Item::Opt("mouse_invert"),
        Item::Opt("vehicle_camera"),
        Item::Opt("prompts"),
        Item::Opt("ds_triggers"),
        Item::Opt("ds_lightbar"),
    ],
    // 6: Folders
    &[Item::Folder(0), Item::Folder(1), Item::Folder(2), Item::Folder(3), Item::ClearShaderCache],
];

struct Paths {
    root: PathBuf,
    bin_dir: PathBuf,
    ini: PathBuf,
    game_file: PathBuf,
    exe: PathBuf,
    runtime: [PathBuf; 2],
    log: PathBuf,
    agility: Option<PathBuf>,
}

impl Paths {
    fn find() -> Self {
        let current = std::env::current_exe().ok();
        let find_bin = |dir: &Path| -> Option<(PathBuf, PathBuf)> {
            let bin = dir.join("bin");
            for name in ["larp.exe", "bandaid.exe"] {
                let candidate = bin.join(name);
                if candidate.is_file() {
                    return Some((bin, candidate));
                }
            }
            let target = dir.join("target").join("release");
            for name in ["bandaid.exe", "larp.exe"] {
                let candidate = target.join(name);
                if candidate.is_file() {
                    return Some((target, candidate));
                }
            }
            None
        };

        let root = current
            .as_deref()
            .and_then(|e| e.ancestors().skip(1).find(|d| find_bin(d).is_some()).map(Path::to_owned))
            .or_else(|| current.as_deref().and_then(|e| e.parent().map(Path::to_owned)))
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));

        let (bin_dir, exe) = find_bin(&root).unwrap_or_else(|| (root.join("bin"), root.join("bin").join("larp.exe")));
        let agility = [bin_dir.join("agility.ps1"), root.join("scripts").join("agility.ps1")]
            .into_iter()
            .find(|p| p.is_file());

        Self {
            ini: root.join("options.ini"),
            game_file: root.join("game-dir.txt"),
            runtime: [bin_dir.join("D3D12").join("D3D12Core.dll"), bin_dir.join("D3D12").join("d3d12SDKLayers.dll")],
            log: root.join("logs").join("play.log"),
            bin_dir,
            exe,
            agility,
            root,
        }
    }
}

fn read_game(file: &Path) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    let line = text.lines().next()?.trim_start_matches('\u{FEFF}').trim().to_owned();
    (!line.is_empty()).then_some(line)
}

fn resolve_game(named: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(named);
    if p.is_dir() {
        let preferred = p.join("game_scarlett_master.exe");
        if preferred.is_file() {
            return Ok(preferred);
        }
        let exes: Vec<PathBuf> = std::fs::read_dir(&p)
            .map(|d| {
                d.filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|f| f.is_file() && f.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")))
                    .collect()
            })
            .unwrap_or_default();
        return match exes.as_slice() {
            [one] => Ok(one.clone()),
            _ => Err("Select the game's .exe file in Launch & Setup.".into()),
        };
    }
    if p.is_file() {
        Ok(p)
    } else {
        Err("Configured game executable was not found. Select it in Launch & Setup.".into())
    }
}

fn short_path(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        s.to_owned()
    } else {
        format!("\u{2026}{}", s.chars().skip(n - max + 1).collect::<String>())
    }
}

fn monitors() -> Vec<(u32, i32, i32)> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> windows::core::BOOL {
        let found = unsafe { &mut *(data.0 as *mut Vec<(u32, i32, i32)>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(m, (&raw mut info).cast()) }.as_bool() {
            let n = info.szDevice.iter().position(|c| *c == 0).unwrap_or(info.szDevice.len());
            let name = String::from_utf16_lossy(&info.szDevice[..n]);
            if let Some(num) = name.to_ascii_uppercase().rsplit_once("DISPLAY").and_then(|(_, d)| d.parse().ok()) {
                let r = info.monitorInfo.rcMonitor;
                found.push((num, r.right - r.left, r.bottom - r.top));
            }
        }
        true.into()
    }
    let mut found = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut found as isize)) };
    found.sort_unstable();
    found
}

struct App {
    paths: Paths,
    ini: ini::Ini,
    tab: usize,
    selected: [usize; TABS.len()],
    scroll: [usize; TABS.len()],
    hovered: HitTarget,
    skip_intro: bool,
    game_running: bool,
    precompiling: bool,
    precompile_job: Option<sys::PrecompileHandle>,
    precompile_modal_open: bool,
    confirm_clear_cache: bool,
    script_running: bool,
    nvprofile_running: bool,
    nv_heap: sys::NvHeapStatus,
    minimise: bool,
    quit: bool,
    toast: Option<(String, BadgeTone)>,
    monitors: Vec<(u32, i32, i32)>,
}

impl App {
    fn new() -> Self {
        let paths = Paths::find();
        let ini = ini::Ini::load(&paths.ini);
        let nv_heap = sys::query_nv_shader_heap(&paths.exe);
        Self {
            paths,
            ini,
            tab: 0,
            selected: [0; TABS.len()],
            scroll: [0; TABS.len()],
            hovered: HitTarget::None,
            skip_intro: true,
            game_running: false,
            precompiling: false,
            precompile_job: None,
            precompile_modal_open: false,
            confirm_clear_cache: false,
            script_running: false,
            nvprofile_running: false,
            nv_heap,
            minimise: false,
            quit: false,
            toast: None,
            monitors: monitors(),
        }
    }

    fn runtime_ready(&self) -> bool {
        self.paths.runtime[0].is_file()
    }

    fn ready(&self) -> Result<PathBuf, String> {
        if !self.paths.exe.is_file() {
            return Err(format!("Runtime binary not found at {}", self.paths.exe.display()));
        }
        if !self.runtime_ready() {
            return Err("D3D12 Agility SDK missing in bin\\D3D12\\D3D12Core.dll".into());
        }
        let named = read_game(&self.paths.game_file).ok_or("No game executable selected (Launch & Setup)")?;
        resolve_game(&named)
    }

    fn set_toast(&mut self, msg: impl Into<String>, tone: BadgeTone) {
        self.toast = Some((msg.into(), tone));
    }

    fn set_opt(&mut self, key: &str, value: &str) {
        match self.ini.set(key, value) {
            Ok(()) => self.toast = None,
            Err(e) => self.set_toast(format!("Failed to save options.ini: {e}"), BadgeTone::Warn),
        }
    }

    fn keep_visible(&mut self) {
        let sel = self.selected[self.tab];
        let scr = &mut self.scroll[self.tab];
        if sel < *scr {
            *scr = sel;
        } else if sel >= *scr + VISIBLE_ROWS {
            *scr = sel + 1 - VISIBLE_ROWS;
        }
    }

    fn move_cursor(&mut self, dir: i32) {
        let len = PAGES[self.tab].len() as i32;
        self.selected[self.tab] = (self.selected[self.tab] as i32 + dir).rem_euclid(len) as usize;
        self.keep_visible();
    }

    fn scroll_list(&mut self, delta: i32) {
        let len = PAGES[self.tab].len();
        if len <= VISIBLE_ROWS {
            self.move_cursor(if delta > 0 { -1 } else { 1 });
            return;
        }
        let max_scroll = len - VISIBLE_ROWS;
        let cur = self.scroll[self.tab] as i32;
        let next = (cur + if delta > 0 { -1 } else { 1 }).clamp(0, max_scroll as i32) as usize;
        self.scroll[self.tab] = next;
        if self.selected[self.tab] < next {
            self.selected[self.tab] = next;
        } else if self.selected[self.tab] >= next + VISIBLE_ROWS {
            self.selected[self.tab] = next + VISIBLE_ROWS - 1;
        }
    }

    fn switch_tab(&mut self, next: usize) {
        self.tab = next.min(TABS.len() - 1);
        self.confirm_clear_cache = false;
        self.toast = None;
    }

    fn step_tab(&mut self, dir: i32) {
        self.tab = (self.tab as i32 + dir).rem_euclid(TABS.len() as i32) as usize;
        self.confirm_clear_cache = false;
        self.toast = None;
    }

    fn monitor_choices(&self) -> Vec<String> {
        let mut out = vec!["main".to_owned()];
        for (n, _, _) in &self.monitors {
            out.push(n.to_string());
        }
        let cur = self.ini.get("monitor");
        if !out.iter().any(|c| c.eq_ignore_ascii_case(&cur)) {
            out.push(cur);
        }
        out
    }

    fn step_item(&mut self, item: Item, dir: i32, owner: HWND) {
        match item {
            Item::Opt(key) => {
                if let Some(def) = ini::def(key) {
                    let cur = self.ini.get(key);
                    let at = def
                        .values
                        .iter()
                        .position(|(v, _, _)| v.eq_ignore_ascii_case(&cur))
                        .unwrap_or(0) as i32;
                    let next = (at + dir).rem_euclid(def.values.len() as i32) as usize;
                    self.set_opt(key, def.values[next].0);
                }
            }
            Item::Monitor => {
                let list = self.monitor_choices();
                let cur = self.ini.get("monitor");
                let at = list.iter().position(|c| c.eq_ignore_ascii_case(&cur)).unwrap_or(0) as i32;
                let next = (at + dir).rem_euclid(list.len() as i32) as usize;
                self.set_opt("monitor", &list[next]);
            }
            Item::SkipIntro => self.skip_intro = !self.skip_intro,
            Item::Folder(i) => self.browse_folder(i, owner),
            _ => {}
        }
    }

    fn activate_item(&mut self, item: Item, owner: HWND) {
        if item != Item::ClearShaderCache {
            self.confirm_clear_cache = false;
        }
        match item {
            Item::GameExe => self.browse_game(owner),
            Item::Runtime => self.fetch_runtime(owner),
            Item::NvProfile => self.apply_nv_profile(owner),
            Item::PrecompileRow => self.start_precompile(owner),
            Item::ClearShaderCache => self.clear_shader_cache(),
            Item::SkipIntro => self.skip_intro = !self.skip_intro,
            Item::OpenLog => {
                if !self.paths.log.is_file() {
                    self.set_toast("No play.log yet — it is created when you launch the game.", BadgeTone::Warn);
                } else if !sys::open(&self.paths.log) {
                    self.set_toast("Could not open logs\\play.log.", BadgeTone::Warn);
                }
            }
            Item::Folder(i) => self.browse_folder(i, owner),
            Item::Monitor | Item::Opt(_) => self.step_item(item, 1, owner),
        }
    }

    fn reset_selected(&mut self) {
        let item = PAGES[self.tab][self.selected[self.tab]];
        match item {
            Item::Opt(key) => {
                self.set_opt(key, ini::default_of(key));
                self.set_toast(format!("Reset '{key}' to default."), BadgeTone::Accent);
            }
            Item::Monitor => {
                self.set_opt("monitor", "main");
                self.set_toast("Reset display monitor to Main.", BadgeTone::Accent);
            }
            Item::Folder(i) => {
                self.set_opt(FOLDER_KEYS[i], "default");
                self.set_toast(format!("Reset {} to default.", FOLDER_LABELS[i]), BadgeTone::Accent);
            }
            Item::SkipIntro => {
                self.skip_intro = true;
                self.set_toast("Reset Skip Intro to On.", BadgeTone::Accent);
            }
            _ => {}
        }
    }

    fn browse_game(&mut self, owner: HWND) {
        let start = read_game(&self.paths.game_file).map(PathBuf::from);
        let Some(chosen) = sys::pick(owner, false, "Select Game Executable (.exe)", start.as_deref()) else {
            return;
        };
        let text = format!("\u{FEFF}{}\r\n", chosen.display());
        match std::fs::write(&self.paths.game_file, text.as_bytes()) {
            Ok(()) => self.set_toast("Saved game executable to game-dir.txt.", BadgeTone::Good),
            Err(e) => self.set_toast(format!("Could not write game-dir.txt: {e}"), BadgeTone::Warn),
        }
    }

    fn browse_folder(&mut self, i: usize, owner: HWND) {
        let key = FOLDER_KEYS[i];
        let cur = self.ini.get(key);
        let start = (!cur.eq_ignore_ascii_case("default") && !cur.eq_ignore_ascii_case("none"))
            .then(|| PathBuf::from(&cur));
        let Some(dir) = sys::pick(owner, true, FOLDER_LABELS[i], start.as_deref()) else {
            return;
        };
        let text = dir.display().to_string();
        if text.contains([';', '#']) {
            self.set_toast("Folder paths containing ';' or '#' cannot be saved in options.ini.", BadgeTone::Warn);
            return;
        }
        self.set_opt(key, &text);
        self.set_toast(format!("Updated {} folder.", FOLDER_LABELS[i]), BadgeTone::Good);
    }

    fn fetch_runtime(&mut self, owner: HWND) {
        if self.script_running {
            return;
        }
        if let Some(script) = self.paths.agility.clone() {
            match sys::run_powershell(&script, &self.paths.root, owner, WM_SCRIPT_ENDED) {
                Ok(()) => {
                    self.script_running = true;
                    self.set_toast("Running agility.ps1 to install D3D12 Agility SDK...", BadgeTone::Accent);
                }
                Err(e) => self.set_toast(format!("Failed to start agility.ps1: {e}"), BadgeTone::Warn),
            }
        } else if self.runtime_ready() {
            self.set_toast("D3D12 Agility SDK is already installed in bin\\D3D12.", BadgeTone::Good);
        } else {
            self.set_toast("Place D3D12Core.dll and d3d12SDKLayers.dll in bin\\D3D12\\.", BadgeTone::Warn);
        }
    }

    fn apply_nv_profile(&mut self, owner: HWND) {
        if self.nvprofile_running {
            return;
        }
        if self.nv_heap == sys::NvHeapStatus::NotNvidia {
            self.set_toast("NVIDIA driver not detected — shader heap fix is only for NVIDIA GPUs.", BadgeTone::Neutral);
            return;
        }
        if !self.paths.exe.is_file() {
            self.set_toast("bin\\larp.exe not found.", BadgeTone::Warn);
            return;
        }
        match sys::install_nv_shader_heap(&self.paths.exe, &self.paths.root, owner, WM_NVPROFILE_ENDED) {
            Ok(()) => {
                self.nvprofile_running = true;
                self.set_toast("Applying 2048 MB NVIDIA shader heap profile (accept UAC if prompted)...", BadgeTone::Accent);
            }
            Err(e) => self.set_toast(format!("Failed to apply NVIDIA shader heap profile: {e}"), BadgeTone::Warn),
        }
    }

    fn cache_root_dir(&self) -> PathBuf {
        let val = self.ini.get("cache_dir");
        if val.eq_ignore_ascii_case("default") || val.is_empty() {
            self.paths.root.join("cache")
        } else {
            let p = PathBuf::from(&val);
            if p.is_absolute() { p } else { self.paths.root.join(p) }
        }
    }

    fn shader_cache_dir(&self) -> PathBuf {
        self.cache_root_dir().join("shaders")
    }

    fn clear_shader_cache(&mut self) {
        if self.game_running || self.precompiling {
            self.set_toast("Wait for the game or shader pre-compiler to finish first.", BadgeTone::Warn);
            self.confirm_clear_cache = false;
            return;
        }
        let shaders_dir = self.shader_cache_dir();
        let blobs_dir = self.cache_root_dir().join("pipelines").join("blobs");
        if !shaders_dir.is_dir() && !blobs_dir.is_dir() {
            self.confirm_clear_cache = false;
            self.set_toast("Shader & pipeline blob cache is already empty.", BadgeTone::Neutral);
            return;
        }
        if !self.confirm_clear_cache {
            self.confirm_clear_cache = true;
            self.set_toast("Click 'Delete Shader Cache' again to clear shaders & pipeline blobs.", BadgeTone::Warn);
            return;
        }
        self.confirm_clear_cache = false;
        let mut errs = Vec::new();
        for dir in [&shaders_dir, &blobs_dir] {
            if dir.is_dir() {
                if let Err(e) = std::fs::remove_dir_all(dir) {
                    errs.push(e.to_string());
                } else {
                    let _ = std::fs::create_dir_all(dir);
                }
            }
        }
        if errs.is_empty() {
            self.set_toast("Deleted shader & pipeline blob caches cleanly. Click Pre-compile Shaders to rebuild.", BadgeTone::Good);
        } else {
            self.set_toast(format!("Partial cache delete: {}", errs.join("; ")), BadgeTone::Warn);
        }
    }

    fn start_precompile(&mut self, owner: HWND) {
        if self.precompiling {
            self.precompile_modal_open = true;
            return;
        }
        if self.game_running {
            self.set_toast("Close the running game before pre-compiling shaders.", BadgeTone::Warn);
            return;
        }
        let game = match self.ready() {
            Ok(g) => g,
            Err(why) => {
                self.set_toast(why, BadgeTone::Warn);
                return;
            }
        };
        let scan_dir = game.parent().unwrap_or(&game).display().to_string();
        let envs = self.ini.build_env(&self.paths.root, &self.paths.bin_dir);
        let args = vec!["precompile".to_owned(), scan_dir, "--progress".to_owned()];
        match sys::spawn_precompile_hidden(
            &self.paths.exe,
            &args,
            &envs,
            &self.paths.root,
            owner,
            WM_PRECOMPILE_PROGRESS,
            WM_PRECOMPILE_ENDED,
        ) {
            Ok(handle) => {
                self.precompiling = true;
                self.precompile_job = Some(handle);
                self.precompile_modal_open = true;
                self.toast = None;
            }
            Err(e) => self.set_toast(format!("Could not start shader pre-compiler: {e}"), BadgeTone::Warn),
        }
    }

    fn handle_modal_action(&mut self) {
        if let Some(job) = self.precompile_job.as_ref() {
            let snap = job.snapshot();
            if snap.finished {
                self.precompile_modal_open = false;
                self.precompile_job = None;
            } else {
                job.cancel();
                self.precompiling = false;
            }
        } else {
            self.precompile_modal_open = false;
        }
    }

    fn launch(&mut self, series_s: bool, owner: HWND) {
        if self.game_running {
            self.set_toast("The game is already running.", BadgeTone::Warn);
            return;
        }
        if self.precompiling {
            self.set_toast("Wait for shader pre-compilation to finish before launching.", BadgeTone::Warn);
            return;
        }
        let game = match self.ready() {
            Ok(g) => g,
            Err(why) => {
                self.set_toast(why, BadgeTone::Warn);
                return;
            }
        };

        let envs = self.ini.build_env(&self.paths.root, &self.paths.bin_dir);
        let mut args = vec!["run".to_owned(), game.display().to_string(), "--execute".to_owned()];
        if series_s {
            args.push("--console".to_owned());
            args.push("series-s".to_owned());
        }
        let budget = self.ini.get("stream_budget");
        if !budget.eq_ignore_ascii_case("default") && budget.chars().all(|c| c.is_ascii_digit()) && !budget.is_empty() {
            args.push("--stream-budget".to_owned());
            args.push(budget);
        }
        args.push("--".to_owned());
        if self.skip_intro {
            args.push("-skipToIIS".to_owned());
        }

        let prio = self.ini.get("priority");
        match sys::launch_logged(
            &self.paths.exe,
            &args,
            &envs,
            &self.paths.root,
            &self.paths.log,
            &prio,
            owner,
            WM_GAME_ENDED,
        ) {
            Ok(()) => {
                self.game_running = true;
                self.minimise = true;
                self.set_toast(
                    format!(
                        "Launched as Xbox Series {} — log: logs\\play.log",
                        if series_s { 'S' } else { 'X' }
                    ),
                    BadgeTone::Good,
                );
            }
            Err(e) => self.set_toast(format!("Launch failed: {e}"), BadgeTone::Warn),
        }
    }

    fn row_model(&self, item: Item) -> RowModel {
        match item {
            Item::GameExe => {
                let named = read_game(&self.paths.game_file);
                let (value, tone, status) = match named.as_deref().map(resolve_game) {
                    Some(Ok(p)) => {
                        let fname = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        (short_path(&fname, 30), BadgeTone::Good, format!("Executable: {}", p.display()))
                    }
                    Some(Err(e)) => ("NOT FOUND".into(), BadgeTone::Warn, e),
                    None => ("BROWSE...".into(), BadgeTone::Warn, "Click to select game_scarlett_master.exe".into()),
                };
                RowModel {
                    label: "Game Executable".into(),
                    value,
                    is_switch: false,
                    switch_on: false,
                    is_action: true,
                    is_default: false,
                    badge_tone: tone,
                    index: 0,
                    count: 0,
                    about: "Path to the Xbox Series game executable stored in game-dir.txt. Click to browse for the .exe file.".into(),
                    status,
                }
            }
            Item::Runtime => {
                let ok = self.runtime_ready();
                RowModel {
                    label: "D3D12 Agility SDK Runtime".into(),
                    value: if self.script_running {
                        "FETCHING...".into()
                    } else if ok {
                        "INSTALLED".into()
                    } else {
                        "MISSING".into()
                    },
                    is_switch: false,
                    switch_on: false,
                    is_action: true,
                    is_default: false,
                    badge_tone: if ok { BadgeTone::Good } else { BadgeTone::Warn },
                    index: 0,
                    count: 0,
                    about: "Microsoft Direct3D 12 Agility SDK (bin\\D3D12\\D3D12Core.dll) required to run modern D3D12 ray-tracing and mesh shader features.".into(),
                    status: if ok {
                        "bin\\D3D12\\D3D12Core.dll verified.".into()
                    } else {
                        "Missing bin\\D3D12\\D3D12Core.dll — click to install.".into()
                    },
                }
            }
            Item::NvProfile => {
                let (value, tone, status) = if self.nvprofile_running {
                    ("APPLYING...".into(), BadgeTone::Accent, "Writing NVIDIA driver profile (0x001ABC0F = 2048 MB)...".into())
                } else {
                    match self.nv_heap {
                        sys::NvHeapStatus::Active(mb) => (
                            format!("{mb} MB ACTIVE"),
                            BadgeTone::Good,
                            format!("NVIDIA shader heap profile active at {mb} MiB (prevents 0x887A0005 crashes)."),
                        ),
                        sys::NvHeapStatus::Default512 => (
                            "FIX (2048 MB)".into(),
                            BadgeTone::Warn,
                            "Driver is at default 512 MiB — click to set 2048 MiB and prevent 0x887A0005 Device Lost crashes.".into(),
                        ),
                        sys::NvHeapStatus::NotNvidia => (
                            "NOT NEEDED".into(),
                            BadgeTone::Neutral,
                            "No NVIDIA driver detected — this fix applies to NVIDIA GPUs only.".into(),
                        ),
                        sys::NvHeapStatus::Unknown => (
                            "APPLY FIX".into(),
                            BadgeTone::Accent,
                            "Click to apply NVIDIA 2048 MiB shader heap profile (may prompt for Administrator).".into(),
                        ),
                    }
                };
                RowModel {
                    label: "NVIDIA Shader Heap Fix".into(),
                    value,
                    is_switch: false,
                    switch_on: false,
                    is_action: true,
                    is_default: false,
                    badge_tone: tone,
                    index: 0,
                    count: 0,
                    about: "Sets NVIDIA driver setting 0x001ABC0F to 2048 MiB for larp.exe and bandaid.exe to prevent 0x887A0005 Device Lost crashes on NVIDIA GPUs (no NVIDIA Profile Inspector needed).".into(),
                    status,
                }
            }
            Item::PrecompileRow => RowModel {
                label: "Pre-compile Game Shaders".into(),
                value: if self.precompiling { "RUNNING...".into() } else { "RUN NOW".into() },
                is_switch: false,
                switch_on: false,
                is_action: true,
                is_default: false,
                badge_tone: if self.precompiling { BadgeTone::Warn } else { BadgeTone::Accent },
                index: 0,
                count: 0,
                about: "Scans the game directory and pre-translates all shaders into cache\\shaders\\ using your GPU's exact limits before launching. Greatly reduces first-run stutter and loading times.".into(),
                status: "Uses current cache folder and visual effect switches.".into(),
            },
            Item::ClearShaderCache => {
                let dir = self.shader_cache_dir();
                let exists = dir.is_dir();
                RowModel {
                    label: "Delete Shader Cache".into(),
                    value: if self.confirm_clear_cache {
                        "CONFIRM DELETE?".into()
                    } else if exists {
                        "DELETE CACHE".into()
                    } else {
                        "EMPTY".into()
                    },
                    is_switch: false,
                    switch_on: false,
                    is_action: true,
                    is_default: false,
                    badge_tone: if self.confirm_clear_cache {
                        BadgeTone::Warn
                    } else if exists {
                        BadgeTone::Accent
                    } else {
                        BadgeTone::Neutral
                    },
                    index: 0,
                    count: 0,
                    about: "Deletes all cached translated shaders in cache\\shaders\\ (leaves game saves and settings untouched). Useful after driver updates or troubleshooting visual glitches.".into(),
                    status: format!("Target folder: {}", dir.display()),
                }
            }
            Item::SkipIntro => RowModel {
                label: "Skip Intro Video".into(),
                value: if self.skip_intro { "On".into() } else { "Off".into() },
                is_switch: true,
                switch_on: self.skip_intro,
                is_action: false,
                is_default: self.skip_intro,
                badge_tone: BadgeTone::Neutral,
                index: usize::from(self.skip_intro),
                count: 2,
                about: "Skips straight to the main menu past the opening intro sequence (-skipToIIS). Turn Off to watch the intro.".into(),
                status: "Applies to the next launch from LARP-RR.".into(),
            },
            Item::OpenLog => {
                let exists = self.paths.log.is_file();
                RowModel {
                    label: "Launch Log".into(),
                    value: if exists { "OPEN LOG".into() } else { "NO LOG YET".into() },
                    is_switch: false,
                    switch_on: false,
                    is_action: true,
                    is_default: false,
                    badge_tone: if exists { BadgeTone::Accent } else { BadgeTone::Neutral },
                    index: 0,
                    count: 0,
                    about: "Opens logs\\play.log containing runtime diagnostics, DLSS 4.5 Ray Reconstruction status, and any error details from your latest session.".into(),
                    status: format!("Path: {}", self.paths.log.display()),
                }
            }
            Item::Monitor => {
                let list = self.monitor_choices();
                let cur = self.ini.get("monitor");
                let at = list.iter().position(|c| c.eq_ignore_ascii_case(&cur)).unwrap_or(0);
                let display_val = if cur.eq_ignore_ascii_case("main") {
                    "Primary Display".to_owned()
                } else if let Some((n, w, h)) = self.monitors.iter().find(|m| m.0.to_string() == cur) {
                    format!("Display {n} ({w}x{h})")
                } else {
                    format!("Display {cur}")
                };
                RowModel {
                    label: "Target Display".into(),
                    value: display_val,
                    is_switch: false,
                    switch_on: false,
                    is_action: false,
                    is_default: cur.eq_ignore_ascii_case("main"),
                    badge_tone: BadgeTone::Neutral,
                    index: at,
                    count: list.len(),
                    about: "Selects which monitor the game window opens on. With Borderless Fullscreen enabled, the game fills that chosen display.".into(),
                    status: "Saved immediately to options.ini.".into(),
                }
            }
            Item::Folder(i) => {
                let key = FOLDER_KEYS[i];
                let cur = self.ini.get(key);
                let is_def = cur.eq_ignore_ascii_case("default") || cur.is_empty();
                let value = if is_def { "DEFAULT".into() } else { short_path(&cur, 20) };
                RowModel {
                    label: FOLDER_LABELS[i].into(),
                    value,
                    is_switch: false,
                    switch_on: false,
                    is_action: true,
                    is_default: is_def,
                    badge_tone: if is_def { BadgeTone::Neutral } else { BadgeTone::Accent },
                    index: 0,
                    count: 0,
                    about: FOLDER_ABOUT[i].into(),
                    status: if is_def {
                        "Using default install folder. Click to pick a custom directory (R resets).".into()
                    } else {
                        format!("Custom path: {cur} (press R to reset to Default)")
                    },
                }
            }
            Item::Opt(key) => {
                let def = ini::def(key).expect("known option");
                let cur = self.ini.get(key);
                let at = def
                    .values
                    .iter()
                    .position(|(v, _, _)| v.eq_ignore_ascii_case(&cur))
                    .unwrap_or(0);
                let (_, label_val, _) = def.values[at];
                let is_switch = def.values.len() == 2
                    && def.values.iter().any(|(v, _, _)| *v == "on")
                    && def.values.iter().any(|(v, _, _)| *v == "off");
                let switch_on = cur.eq_ignore_ascii_case("on");
                RowModel {
                    label: def.label.into(),
                    value: label_val.into(),
                    is_switch,
                    switch_on,
                    is_action: false,
                    is_default: cur.eq_ignore_ascii_case(def.default),
                    badge_tone: BadgeTone::Neutral,
                    index: at,
                    count: def.values.len(),
                    about: def.about.into(),
                    status: "Saved automatically to options.ini — applied on next launch.".into(),
                }
            }
        }
    }

    fn build_rows(&self) -> Vec<RowModel> {
        PAGES[self.tab].iter().map(|&item| self.row_model(item)).collect()
    }
}

// --- Win32 Event Loop ---

#[derive(Clone, Copy, Debug)]
enum Ev {
    Key(u16),
    Move(f32, f32),
    Click(f32, f32),
    RightClick(f32, f32),
    Wheel(i32),
    Size(u32, u32),
    Minimised(bool),
    Dpi,
    Paint,
    GameEnded(u32),
    PrecompileProgress,
    PrecompileEnded(u32),
    ScriptEnded,
    NvProfileEnded(u32),
}

thread_local! {
    static EVENTS: RefCell<Vec<Ev>> = const { RefCell::new(Vec::new()) };
}

fn push(ev: Ev) {
    EVENTS.with(|q| q.borrow_mut().push(ev));
}

fn lo(l: LPARAM) -> i32 {
    (l.0 & 0xFFFF) as i16 as i32
}
fn hi(l: LPARAM) -> i32 {
    ((l.0 >> 16) & 0xFFFF) as i16 as i32
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_KEYDOWN | WM_SYSKEYDOWN if wp.0 as u16 != VK_F4.0 => {
                push(Ev::Key(wp.0 as u16));
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                push(Ev::Move(lo(lp) as f32, hi(lp) as f32));
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                push(Ev::Click(lo(lp) as f32, hi(lp) as f32));
                LRESULT(0)
            }
            WM_RBUTTONDOWN => {
                push(Ev::RightClick(lo(lp) as f32, hi(lp) as f32));
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                push(Ev::Wheel(hi(LPARAM(wp.0 as isize))));
                LRESULT(0)
            }
            WM_SIZE => {
                let min = wp.0 as u32 == SIZE_MINIMIZED;
                push(Ev::Minimised(min));
                if !min {
                    push(Ev::Size((lo(lp) as u32) & 0xFFFF, (hi(lp) as u32) & 0xFFFF));
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                push(Ev::Dpi);
                LRESULT(0)
            }
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
                push(Ev::Paint);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_GAME_ENDED => {
                push(Ev::GameEnded(wp.0 as u32));
                LRESULT(0)
            }
            WM_PRECOMPILE_PROGRESS => {
                push(Ev::PrecompileProgress);
                LRESULT(0)
            }
            WM_PRECOMPILE_ENDED => {
                push(Ev::PrecompileEnded(wp.0 as u32));
                LRESULT(0)
            }
            WM_SCRIPT_ENDED => {
                push(Ev::ScriptEnded);
                LRESULT(0)
            }
            WM_NVPROFILE_ENDED => {
                push(Ev::NvProfileEnded(wp.0 as u32));
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

fn handle_key(app: &mut App, vk: u16, hwnd: HWND) {
    let k = |v: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY| vk == v.0;
    if app.precompile_modal_open {
        if k(VK_ESCAPE) || k(VK_RETURN) || k(VK_SPACE) {
            app.handle_modal_action();
        }
        return;
    }
    let item = PAGES[app.tab][app.selected[app.tab]];
    if k(VK_UP) {
        app.move_cursor(-1);
    } else if k(VK_DOWN) {
        app.move_cursor(1);
    } else if k(VK_HOME) {
        app.selected[app.tab] = 0;
        app.keep_visible();
    } else if k(VK_END) {
        app.selected[app.tab] = PAGES[app.tab].len() - 1;
        app.keep_visible();
    } else if k(VK_LEFT) {
        app.step_item(item, -1, hwnd);
    } else if k(VK_RIGHT) {
        app.step_item(item, 1, hwnd);
    } else if k(VK_RETURN) || k(VK_SPACE) {
        app.activate_item(item, hwnd);
    } else if k(VK_ESCAPE) {
        app.quit = true;
    } else if k(VK_TAB) {
        let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        app.step_tab(if back { -1 } else { 1 });
    } else if k(VK_PRIOR) || vk == b'Q' as u16 {
        app.step_tab(-1);
    } else if k(VK_NEXT) || vk == b'E' as u16 {
        app.step_tab(1);
    } else if k(VK_DELETE) || k(VK_BACK) || vk == b'R' as u16 {
        app.reset_selected();
    } else if (b'1'..=b'7').contains(&(vk as u8)) && vk < 0x100 {
        app.switch_tab((vk as u8 - b'1') as usize);
    }
}

fn handle_click(app: &mut App, hit: HitTarget, hwnd: HWND) {
    match hit {
        HitTarget::Tab(i) => app.switch_tab(i),
        HitTarget::Row(i) => {
            if i < PAGES[app.tab].len() {
                app.selected[app.tab] = i;
                app.keep_visible();
                let item = PAGES[app.tab][i];
                app.activate_item(item, hwnd);
            }
        }
        HitTarget::RowPrev(i) => {
            if i < PAGES[app.tab].len() {
                app.selected[app.tab] = i;
                let item = PAGES[app.tab][i];
                app.step_item(item, -1, hwnd);
            }
        }
        HitTarget::RowNext(i) => {
            if i < PAGES[app.tab].len() {
                app.selected[app.tab] = i;
                let item = PAGES[app.tab][i];
                app.step_item(item, 1, hwnd);
            }
        }
        HitTarget::PlayX => app.launch(false, hwnd),
        HitTarget::PlayS => app.launch(true, hwnd),
        HitTarget::Precompile => app.start_precompile(hwnd),
        HitTarget::ResetSelected => app.reset_selected(),
        HitTarget::ModalAction => app.handle_modal_action(),
        HitTarget::None => {}
    }
}

struct Pad {
    held: u16,
    repeat_at: Option<Instant>,
    connected: [bool; 4],
    scanned: Option<Instant>,
}

impl Pad {
    fn new() -> Self {
        Self { held: 0, repeat_at: None, connected: [false; 4], scanned: None }
    }

    fn clear(&mut self) {
        self.held = 0;
        self.repeat_at = None;
    }

    fn poll(&mut self, now: Instant) -> Vec<u16> {
        let scan = self.scanned.is_none_or(|t| now - t > Duration::from_secs(2));
        if scan {
            self.scanned = Some(now);
        }
        let mut buttons = 0u16;
        let mut stick = (0i32, 0i32);
        for i in 0..4 {
            if !scan && !self.connected[i] {
                continue;
            }
            let mut s = XINPUT_STATE::default();
            let ok = unsafe { XInputGetState(i as u32, &mut s) } == 0;
            self.connected[i] = ok;
            if ok {
                buttons |= s.Gamepad.wButtons.0;
                stick = (s.Gamepad.sThumbLX as i32, s.Gamepad.sThumbLY as i32);
            }
        }
        const DEAD: i32 = 16000;
        if stick.1 > DEAD {
            buttons |= XINPUT_GAMEPAD_DPAD_UP.0;
        } else if stick.1 < -DEAD {
            buttons |= XINPUT_GAMEPAD_DPAD_DOWN.0;
        }
        if stick.0 > DEAD {
            buttons |= XINPUT_GAMEPAD_DPAD_RIGHT.0;
        } else if stick.0 < -DEAD {
            buttons |= XINPUT_GAMEPAD_DPAD_LEFT.0;
        }
        let pressed = buttons & !self.held;
        let dirs = XINPUT_GAMEPAD_DPAD_UP.0
            | XINPUT_GAMEPAD_DPAD_DOWN.0
            | XINPUT_GAMEPAD_DPAD_LEFT.0
            | XINPUT_GAMEPAD_DPAD_RIGHT.0;
        let mut fire = pressed;
        if pressed & dirs != 0 {
            self.repeat_at = Some(now + Duration::from_millis(350));
        } else if buttons & dirs != 0 {
            if self.repeat_at.is_some_and(|t| now >= t) {
                fire |= buttons & dirs;
                self.repeat_at = Some(now + Duration::from_millis(90));
            }
        } else {
            self.repeat_at = None;
        }
        self.held = buttons;
        let map: [(u16, u16); 9] = [
            (XINPUT_GAMEPAD_DPAD_UP.0, VK_UP.0),
            (XINPUT_GAMEPAD_DPAD_DOWN.0, VK_DOWN.0),
            (XINPUT_GAMEPAD_DPAD_LEFT.0, VK_LEFT.0),
            (XINPUT_GAMEPAD_DPAD_RIGHT.0, VK_RIGHT.0),
            (XINPUT_GAMEPAD_A.0, VK_RETURN.0),
            (XINPUT_GAMEPAD_B.0, VK_ESCAPE.0),
            (XINPUT_GAMEPAD_Y.0, b'R' as u16),
            (XINPUT_GAMEPAD_LEFT_SHOULDER.0, VK_PRIOR.0),
            (XINPUT_GAMEPAD_RIGHT_SHOULDER.0, VK_NEXT.0),
        ];
        map.iter().filter(|(b, _)| fire & b != 0).map(|(_, k)| *k).collect()
    }
}

fn clock() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);

fn window_size(dpi: u32) -> (i32, i32) {
    let s = dpi as f32 / 96.0;
    let mut r = RECT { left: 0, top: 0, right: (BASE_W * s).round() as i32, bottom: (BASE_H * s).round() as i32 };
    let _ = unsafe { AdjustWindowRectExForDpi(&mut r, STYLE, false, WS_EX_APPWINDOW, dpi) };
    (r.right - r.left, r.bottom - r.top)
}

fn run() -> windows::core::Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: LoadIconW(None, IDI_APPLICATION)?,
            lpszClassName: w!("larp_rr_launcher"),
            ..Default::default()
        };
        RegisterClassExW(&class);

        let (w0, h0) = window_size(96);
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            w!("larp_rr_launcher"),
            w!("LARP-RR Launcher"),
            STYLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            w0,
            h0,
            None,
            None,
            Some(instance.into()),
            None,
        )?;

        // Dark title bar matching the obsidian theme
        let dark: u32 = 1;
        let caption_col: u32 = 0x0015_0E0A; // BGR for #0A0E15
        let border_col: u32 = 0x004A_3426;
        let text_col: u32 = 0x00FC_F5F0;
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, (&raw const caption_col).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&raw const border_col).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR, (&raw const text_col).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), 4);

        let dpi = GetDpiForWindow(hwnd).max(96);
        let (ww, wh) = window_size(dpi);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut wx, mut wy) = (100, 80);
        if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY), &mut mi).as_bool() {
            let wa = mi.rcWork;
            wx = wa.left + ((wa.right - wa.left) - ww) / 2;
            wy = wa.top + ((wa.bottom - wa.top) - wh) / 2;
        }
        let _ = SetWindowPos(hwnd, None, wx, wy, ww, wh, SWP_NOZORDER);

        let mut cr = RECT::default();
        let _ = GetClientRect(hwnd, &mut cr);
        let mut gpu = gpu::Gpu::new(hwnd, (cr.right - cr.left).max(1) as u32, (cr.bottom - cr.top).max(1) as u32)?;
        let mut app = App::new();
        let mut pad = Pad::new();
        let mut hits: Vec<HitBox> = Vec::new();
        let mut minimised = false;
        let mut dirty = true;
        let mut running = true;

        let _ = ShowWindow(hwnd, SW_SHOW);

        let mut msg = MSG::default();
        while running {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    running = false;
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if !running {
                break;
            }

            if !minimised && !app.game_running && GetForegroundWindow() == hwnd {
                for vk in pad.poll(Instant::now()) {
                    handle_key(&mut app, vk, hwnd);
                    dirty = true;
                }
            } else {
                pad.clear();
            }

            let drained: Vec<Ev> = EVENTS.with(|q| std::mem::take(&mut *q.borrow_mut()));
            for ev in drained {
                match ev {
                    Ev::Key(vk) => {
                        handle_key(&mut app, vk, hwnd);
                        dirty = true;
                    }
                    Ev::Move(x, y) => {
                        let next = ui::hit_test(&hits, x, y);
                        if next != app.hovered {
                            app.hovered = next;
                            // Smoothly preview hovered option in the inspector without modifying anything
                            if let HitTarget::Row(i) | HitTarget::RowPrev(i) | HitTarget::RowNext(i) = next
                                && i < PAGES[app.tab].len()
                            {
                                app.selected[app.tab] = i;
                            }
                            dirty = true;
                        }
                    }
                    Ev::Click(x, y) => {
                        let target = ui::hit_test(&hits, x, y);
                        handle_click(&mut app, target, hwnd);
                        dirty = true;
                    }
                    Ev::RightClick(x, y) => {
                        if let HitTarget::Row(i) | HitTarget::RowPrev(i) | HitTarget::RowNext(i) =
                            ui::hit_test(&hits, x, y)
                            && i < PAGES[app.tab].len()
                        {
                            app.selected[app.tab] = i;
                            app.reset_selected();
                            dirty = true;
                        }
                    }
                    Ev::Wheel(delta) => {
                        if delta != 0 {
                            app.scroll_list(delta);
                            dirty = true;
                        }
                    }
                    Ev::Size(w, h) => {
                        let _ = gpu.resize(w, h);
                        dirty = true;
                    }
                    Ev::Minimised(m) => {
                        minimised = m;
                        if !m {
                            dirty = true;
                        }
                    }
                    Ev::Dpi | Ev::Paint => dirty = true,
                    Ev::GameEnded(code) => {
                        app.game_running = false;
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                        let _ = SetForegroundWindow(hwnd);
                        app.set_toast(
                            if code == 0 {
                                "Game session ended cleanly.".into()
                            } else {
                                format!("Game exited with code {code}. See logs\\play.log.")
                            },
                            if code == 0 { BadgeTone::Good } else { BadgeTone::Warn },
                        );
                        dirty = true;
                    }
                    Ev::PrecompileProgress => {
                        dirty = true;
                    }
                    Ev::PrecompileEnded(code) => {
                        app.precompiling = false;
                        let cancelled = app
                            .precompile_job
                            .as_ref()
                            .is_some_and(|j| j.snapshot().cancelled);
                        app.set_toast(
                            if cancelled {
                                "Shader pre-compilation cancelled.".into()
                            } else if code == 0 {
                                "Shader pre-compilation finished! Shaders are cached in cache\\shaders\\.".into()
                            } else {
                                format!("Shader pre-compilation exited with code {code}.")
                            },
                            if code == 0 && !cancelled { BadgeTone::Good } else { BadgeTone::Warn },
                        );
                        dirty = true;
                    }
                    Ev::ScriptEnded => {
                        app.script_running = false;
                        app.set_toast(
                            if app.runtime_ready() {
                                "D3D12 Agility SDK installed and ready."
                            } else {
                                "Agility SDK script ended — D3D12Core.dll still not found."
                            },
                            if app.runtime_ready() { BadgeTone::Good } else { BadgeTone::Warn },
                        );
                        dirty = true;
                    }
                    Ev::NvProfileEnded(code) => {
                        app.nvprofile_running = false;
                        app.nv_heap = sys::query_nv_shader_heap(&app.paths.exe);
                        match app.nv_heap {
                            sys::NvHeapStatus::Active(mb) => app.set_toast(
                                format!("NVIDIA shader heap set to {mb} MiB (0x887A0005 fix active)."),
                                BadgeTone::Good,
                            ),
                            _ if code == 0 => app.set_toast(
                                "NVIDIA shader heap profile updated.",
                                BadgeTone::Good,
                            ),
                            _ => app.set_toast(
                                "Could not update NVIDIA profile — accept the Administrator prompt or run `bin\\larp.exe nv-profile --mb 2048` as Admin.",
                                BadgeTone::Warn,
                            ),
                        }
                        dirty = true;
                    }
                }
            }

            if app.minimise {
                app.minimise = false;
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
            }
            if app.quit {
                let _ = DestroyWindow(hwnd);
                break;
            }

            if dirty && !minimised {
                dirty = false;
                let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
                let rows = app.build_rows();
                let ready_res = app.ready();
                let ready = ready_res.is_ok();
                let ready_msg = ready_res.err().unwrap_or_default();
                let toast_ref = app.toast.as_ref().map(|(s, t)| (s.as_str(), *t));
                let modal_snap = if app.precompile_modal_open {
                    app.precompile_job.as_ref().map(|j| j.snapshot())
                } else {
                    None
                };
                let model = UiModel {
                    width: gpu.width as f32,
                    height: gpu.height as f32,
                    scale,
                    tabs: TABS,
                    active_tab: app.tab,
                    rows: &rows,
                    selected: app.selected[app.tab].min(rows.len().saturating_sub(1)),
                    hovered: app.hovered,
                    scroll: app.scroll[app.tab],
                    visible_rows: VISIBLE_ROWS,
                    gpu_name: &gpu.adapter_label,
                    ready,
                    ready_msg: &ready_msg,
                    game_running: app.game_running,
                    precompiling: app.precompiling,
                    modal: modal_snap.as_ref(),
                    toast: toast_ref,
                };
                let (panel, new_hits) = ui::build(&model);
                hits = new_hits;
                let _ = gpu.draw_panel(&panel, scale, clock(), BACKDROP);
            } else {
                std::thread::sleep(Duration::from_millis(16));
            }
        }
        if let Some(job) = app.precompile_job.as_ref() {
            job.cancel();
        }
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        let msg = HSTRING::from(format!("LARP-RR Launcher failed to start:\n{e}"));
        unsafe {
            let _ = MessageBoxW(None, &msg, w!("LARP-RR Launcher"), MB_ICONERROR);
        }
    }
}
