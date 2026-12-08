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
