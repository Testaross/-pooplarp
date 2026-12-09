//! Opt-in CUDA execution on real, already-retired relay merge bytes.
//! The original D3D12 hash comparison and CPU merge remain authoritative.
//! No shared GPU resources here: this is a bounded host-staging experiment.
use std::os::windows::ffi::OsStrExt;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
type BoundsFn = unsafe extern "C" fn(u32, i32, *const u8, *const u8, u32, *mut u32, *mut u32) -> i32;
static BACKEND: OnceLock<Option<BoundsFn>> = OnceLock::new();
static ENABLED: OnceLock<bool> = OnceLock::new();
static STOP: AtomicBool = AtomicBool::new(false);
static BATCHES: AtomicU32 = AtomicU32::new(0);

fn load() -> Option<BoundsFn> {
    let path = std::env::current_exe().ok()?.with_file_name("overdrive_live_cuda.dll");
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: absolute executable-relative filename and NUL-terminated strings.
    // Keep the module loaded for the process lifetime, including outstanding GPU state.
    unsafe {
        let dll = LoadLibraryExW(
            PCWSTR::from_raw(wide.as_ptr()), None,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        ).ok()?;
        let f = GetProcAddress(dll, PCSTR::from_raw(c"overdrive_compare_bounds".as_ptr().cast()))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, BoundsFn>(f))
    }
}
pub(crate) fn validate(a: &[u8], b: &[u8], expected: Option<(usize, usize)>) {
    if !*ENABLED.get_or_init(|| std::env::var_os("LARP_OVERDRIVE_CUDA_MERGE").is_some_and(|v| v == "1"))
        || STOP.load(Ordering::Relaxed) || a.len() != b.len() || !(4096..=65552).contains(&a.len()) {
        return;
    }
    // Sample at most 32 pieces per process. The relay is latency-sensitive;
    // this staging-based backend is not enabled as a performance replacement.
    let ticket = BATCHES.fetch_add(1, Ordering::Relaxed);
    if ticket >= 32 { STOP.store(true, Ordering::Relaxed); return; }
    let Some(f) = *BACKEND.get_or_init(load) else {
        eprintln!("overdrive live CUDA: DLL unavailable; using stock merge");
        STOP.store(true, Ordering::Relaxed); return;
    };
    let Some(host) = crate::host::host() else { return; };
    // SAFETY: the device is live and GetAdapterLuid only queries its identity.
    let luid = unsafe { host.device.GetAdapterLuid() };
    let mut first = a.len() as u32;
    let mut last = 0u32;
    let start = std::time::Instant::now();
    // SAFETY: slices and output words live through the synchronous ABI call.
    // DLL copies inputs into its own fixed staging memory before GPU submission.
    let ok = unsafe { f(luid.LowPart, luid.HighPart, a.as_ptr(), b.as_ptr(), a.len() as u32, &mut first, &mut last) };
    let valid = ok == 1 && (first == a.len() as u32 && last == 0 || first <= last && (last as usize) < a.len());
    let actual = if first == a.len() as u32 { None } else { Some((first as usize, last as usize)) };
    if !valid || actual != expected {
        STOP.store(true, Ordering::Relaxed);
        eprintln!("overdrive live CUDA: failed/mismatch ticket={ticket} status={ok}; stock merge retained");
    } else {
        eprintln!("overdrive live CUDA: PASS ticket={ticket} frame={} bytes={} end_to_end_us={}",
            crate::frame::current(), a.len(), start.elapsed().as_micros());
    }
}

// A second backend consumes actual live find_pieces batches, not relay
// validation results. The stock compare is used during calibration and on
// any failure. Never call CUDA while waiting for another CUDA batch.
#[repr(C)]
pub(crate) struct ScanInput {
    pub now: *const u8,
    pub old: *const u8,
    pub len: u32,
}
type ScanFn = unsafe extern "C" fn(u32, i32, *const ScanInput, u32, *mut u32) -> i32;
static SCAN_FN: OnceLock<Option<ScanFn>> = OnceLock::new();
static SCAN_MODE: OnceLock<u8> = OnceLock::new();
#[derive(Default)]
struct Calibration { warm: u32, good: u32, cpu_ns: u128, gpu_ns: u128, rejected: bool, active: bool, calls: u64 }
static SCAN_CAL: std::sync::Mutex<Calibration> = std::sync::Mutex::new(Calibration {
    warm: 0, good: 0, cpu_ns: 0, gpu_ns: 0, rejected: false, active: false, calls: 0,
});
static SCAN_REJECTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub(crate) fn scan_enabled() -> bool { scan_mode() != 0 && !SCAN_REJECTED.load(Ordering::Relaxed) }
fn scan_mode() -> u8 {
    *SCAN_MODE.get_or_init(|| match std::env::var("LARP_OVERDRIVE_CUDA_SCAN").as_deref() {
        Ok("1") => 1, Ok("force") => 2, _ => 0,
    })
}
fn load_scan() -> Option<ScanFn> {
    let path = std::env::current_exe().ok()?.with_file_name("overdrive_live_cuda.dll");
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: absolute DLL path and static symbol. Module retained for process lifetime.
    unsafe {
        let dll = LoadLibraryExW(PCWSTR::from_raw(wide.as_ptr()), None,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let f = GetProcAddress(dll, PCSTR::from_raw(c"overdrive_scan_pages".as_ptr().cast()))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, ScanFn>(f))
    }
}
/// SAFETY: every descriptor must point to two readable, immutable slices
/// for len bytes, valid until this call returns (including CPU parity scan).
pub(crate) unsafe fn scan(inputs: &[ScanInput]) -> Option<Vec<u32>> {
    let mode = scan_mode();
    if mode == 0 || inputs.is_empty() || inputs.len() > 256 { return None; }
    let total: usize = inputs.iter().map(|r| r.len as usize).sum();
    if !(512 * 1024..=2 * 1024 * 1024).contains(&total)
        || inputs.iter().any(|r| r.len == 0 || r.len > 65536) { return None; }
    let mut cal = SCAN_CAL.try_lock().ok()?;
    if cal.rejected { return None; }
    let Some(f) = *SCAN_FN.get_or_init(load_scan) else {
        cal.rejected = true; SCAN_REJECTED.store(true, Ordering::Relaxed);
        eprintln!("overdrive CUDA scan: DLL/symbol unavailable; CPU retained");
        return None;
    };
    let host = crate::host::host()?;
    let luid = unsafe { host.device.GetAdapterLuid() };
    let mut result = vec![0u32; inputs.len()];
    let t = std::time::Instant::now();
    let ok = unsafe { f(luid.LowPart,luid.HighPart,inputs.as_ptr(),inputs.len() as u32,result.as_mut_ptr()) };
    let gpu = t.elapsed().as_nanos();
    if ok != 1 || result.iter().any(|&v| v > 1) {
        cal.rejected = true; SCAN_REJECTED.store(true, Ordering::Relaxed);
        eprintln!("overdrive CUDA scan: failure; CPU retained");
        return None;
    }
    cal.calls += 1;
    // Warm once; compare exact output on next eight batches and periodically
    // after enabling. Do not count first-time CUDA context creation as warm cost.
    if !cal.active || cal.calls % 256 == 0 {
        let t = std::time::Instant::now();
        let cpu: Vec<u32> = inputs.iter().map(|r| {
            let (a,b) = unsafe { (std::slice::from_raw_parts(r.now,r.len as usize),
                std::slice::from_raw_parts(r.old,r.len as usize)) };
            u32::from(a != b)
        }).collect();
        let cpu_time = t.elapsed().as_nanos();
        if cpu != result {
            cal.rejected = true; SCAN_REJECTED.store(true, Ordering::Relaxed);
            eprintln!("overdrive CUDA scan: parity mismatch; CPU retained");
            return Some(cpu);
        }
        if !cal.active {
            if cal.warm == 0 { cal.warm = 1; return Some(cpu); }
            cal.good += 1; cal.cpu_ns += cpu_time; cal.gpu_ns += gpu;
            if cal.good == 8 {
                // The staged backend needs a material margin before replacing
                // CPU work automatically. Force is experimental, not a speed claim.
                cal.active = mode == 2 || cal.gpu_ns * 5 < cal.cpu_ns * 4;
                cal.rejected = !cal.active;
                if cal.rejected { SCAN_REJECTED.store(true, Ordering::Relaxed); }
                eprintln!("overdrive CUDA scan: calibrated active={} CPU={}us GPU={}us (8 batches; includes staging)",
                    cal.active, cal.cpu_ns / 1000, cal.gpu_ns / 1000);
            }
            return Some(cpu);
        }
        if mode == 1 && gpu * 5 >= cpu_time * 4 {
            cal.active = false; cal.rejected = true; SCAN_REJECTED.store(true, Ordering::Relaxed);
            eprintln!("overdrive CUDA scan: periodic timing lost margin; CPU retained");
            return Some(cpu);
        }
    }
    if cal.calls == 10 || cal.calls % 256 == 0 {
        eprintln!("overdrive CUDA scan: authoritative GPU batch={} pieces={} bytes={} us={}",
            cal.calls, inputs.len(), total, gpu / 1000);
    }
    Some(result)
}
