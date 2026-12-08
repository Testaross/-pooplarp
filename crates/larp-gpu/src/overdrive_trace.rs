//! Opt-in Overdrive wait diagnostics. No queue ordering is changed.
use std::sync::OnceLock;
use std::time::Instant;
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LARP_OVERDRIVE_TRACE").is_some_and(|v| v == "1"))
}

fn qpc() -> i64 {
    let mut ticks = 0;
    // SAFETY: valid writable i64.
    unsafe { QueryPerformanceCounter(&mut ticks) };
    ticks
}

fn frequency() -> i64 {
    static HZ: OnceLock<i64> = OnceLock::new();
    *HZ.get_or_init(|| {
        let mut hz = 0;
        // SAFETY: valid writable i64.
        unsafe { QueryPerformanceFrequency(&mut hz) };
        hz
    })
}

fn tid() -> u32 {
    // SAFETY: a plain query.
    unsafe { GetCurrentThreadId() }
}

pub(crate) struct Wait {
    reason: &'static str,
    why: u64,
    queue: Option<usize>,
    fence: Option<u64>,
    bytes: Option<u64>,
    frame: u64,
    start: Instant,
    start_qpc: i64,
}

impl Wait {
    pub(crate) fn begin(
        reason: &'static str, why: u64, queue: Option<usize>, fence: Option<u64>, bytes: Option<u64>,
    ) -> Option<Self> {
        if !enabled() {
            return None;
        }
        Some(Self { reason, why, queue, fence, bytes, frame: crate::frame::current(),
            start: Instant::now(), start_qpc: qpc() })
    }
}

impl Drop for Wait {
    fn drop(&mut self) {
        let duration_us = self.start.elapsed().as_micros() as u64;
        if duration_us >= 1000 {
            tracing::info!(reason = self.reason, why = self.why, queue = ?self.queue,
                fence = ?self.fence, bytes = ?self.bytes, frame = self.frame,
                end_frame = crate::frame::current(), tid = tid(), start_qpc = self.start_qpc,
                end_qpc = qpc(), qpc_hz = frequency(), duration_us, "overdrive cpu wait");
        }
    }
}

/// A submitted GPU dependency, not its actual duration on the GPU.
/// Join with ETW queue packets / fence events for the GPU wait duration.
pub(crate) fn queue_wait(reason: &'static str, queue: usize, fence: u64, why: u64) {
    if enabled() {
        tracing::info!(reason, queue, fence, why, frame = crate::frame::current(),
            tid = tid(), qpc = qpc(), qpc_hz = frequency(), "overdrive queue wait enqueued");
    }
}

/// Input bytes before any copy coalescing; the next copy signal covers them.
/// Multiple input batches may share one signal; this is not VRAM residency.
pub(crate) fn copy_batch(submission: u64, next_fence: u64, records: usize, bytes: u64) {
    if enabled() {
        tracing::info!(submission, next_fence, records, bytes, frame = crate::frame::current(),
            tid = tid(), qpc = qpc(), qpc_hz = frequency(), "overdrive copy batch input");
    }
}
