//! Sensor reads on their own thread. A PDH collection (GPU engine counters
//! above all), the process list and the Monitor page's detail can take tens of
//! milliseconds; on the UI thread that stalls a scroll or an animation once a
//! second. The UI asks for a sample, this thread takes it and posts
//! `WM_APP_SAMPLED` back with the result.

use super::detail::Detail;
use super::{SampleOpts, Sensors, Snapshot};
use std::sync::{Arc, Condvar, Mutex};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Posted to the app window when a sample is ready (`Worker::take`).
pub const WM_APP_SAMPLED: u32 = WM_APP + 41;

pub struct Sample {
    pub opts: SampleOpts,
    pub snap: Snapshot,
    /// The Monitor page's detail, when `opts.detail`.
    pub detail: Option<Detail>,
    /// Only primes rates (the popup is about to open): not a tick.
    pub baseline: bool,
    /// When this thread started reading it (a read-now ask counts only a sample started after it).
    pub started: std::time::Instant,
    /// When the values were read (the popup's freshness lamps count from here).
    pub taken: std::time::Instant,
}

#[derive(Default)]
struct State {
    job: Option<(SampleOpts, bool)>,
    busy: bool,
    /// When the sample being taken started (the watchdog's clock).
    since: Option<std::time::Instant>,
    /// The current stall was logged already.
    stall_logged: bool,
    done: Option<Sample>,
}

/// A sample still running after this long while the UI asks for the next one is a stall:
/// logged once, with the stage it is stuck in.
const STALL_SECS: u64 = 3;

pub struct Worker {
    s: Arc<(Mutex<State>, Condvar)>,
}

impl Worker {
    /// Start the thread; results are posted to `hwnd`.
    pub fn new(hwnd: HWND) -> Worker {
        let s: Arc<(Mutex<State>, Condvar)> = Arc::default();
        let t = s.clone();
        let target = hwnd as isize;
        let _ = std::thread::Builder::new().name("sensors".into()).spawn(move || {
            let mut sensors = Sensors::new();
            let mut first = true;
            let (m, cv) = &*t;
            loop {
                let (opts, baseline) = {
                    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        if let Some(j) = st.job.take() {
                            st.busy = true;
                            st.since = Some(std::time::Instant::now());
                            st.stall_logged = false;
                            break j;
                        }
                        st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
                    }
                };
                let p = crate::perf::span("sample");
                let t0 = std::time::Instant::now();
                let (snap, stages, prime) = sensors.sample_timed(&opts);
                let snap = snap.clone();
                let detail = opts.detail.then(|| sensors.detail().clone());
                let taken = std::time::Instant::now();
                drop(p);
                let work = t0.elapsed().as_millis().saturating_sub(prime as u128);
                crate::perf::slow_sample(work, opts.detail, &stages, first);
                first = false;
                {
                    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
                    st.busy = false;
                    st.since = None;
                    // A baseline never replaces a real tick still waiting.
                    if !(baseline && st.done.as_ref().is_some_and(|d| !d.baseline)) {
                        st.done = Some(Sample { opts, snap, detail, baseline, started: t0, taken });
                    }
                }
                unsafe { PostMessageW(target as HWND, WM_APP_SAMPLED, 0, 0) };
            }
        });
        Worker { s }
    }

    /// Ask for a sample. While one is being taken the newest ask waits and runs the moment
    /// it ends (asks in between collapse into it), so a slow sample delays a tick but never
    /// drops one. A baseline never replaces a real tick that is waiting.
    pub fn request(&self, opts: SampleOpts, baseline: bool) {
        let (m, cv) = &*self.s;
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        if st.busy {
            if let Some(t) = st.since {
                let secs = t.elapsed().as_secs();
                if secs >= STALL_SECS && !st.stall_logged {
                    st.stall_logged = true;
                    crate::perf::stalled(secs);
                }
            }
        }
        if baseline && st.job.as_ref().is_some_and(|j| !j.1) {
            return;
        }
        st.job = Some((opts, baseline));
        cv.notify_one();
    }


    /// The sample the last `WM_APP_SAMPLED` announced.
    pub fn take(&self) -> Option<Sample> {
        self.s.0.lock().unwrap_or_else(|e| e.into_inner()).done.take()
    }
}

/// Network adapters present now (no sensor state needed).
pub fn adapters() -> Vec<super::AdapterInfo> {
    super::net::adapters()
}
