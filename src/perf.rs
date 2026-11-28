//! Frame-time probe. Off unless `RESMON_PERF=1` is in the environment; then
//! each named span (paint, sample, layout, frame interval, ...) is timed and
//! every few seconds a summary line per span goes to diagnostics.log:
//! `perf paint: n=240 avg=3.1ms p50=2.9 p95=4.8 max=7.2`.
//! The CI frame-time benchmark reads those lines. Costs one load when off.

use std::cell::RefCell;
use std::sync::OnceLock;
use std::time::Instant;

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("RESMON_PERF").is_ok_and(|v| v != "0"))
}

struct Store {
    since: Instant,
    spans: Vec<(&'static str, Vec<f32>)>,
}

thread_local! {
    static STORE: RefCell<Option<Store>> = const { RefCell::new(None) };
}

/// Record `ms` under `name`.
pub fn record(name: &'static str, ms: f32) {
    if !on() {
        return;
    }
    STORE.with(|s| {
        let mut s = s.borrow_mut();
        let st = s.get_or_insert_with(|| Store { since: Instant::now(), spans: Vec::new() });
        match st.spans.iter_mut().find(|x| x.0 == name) {
            Some(x) => x.1.push(ms),
            None => st.spans.push((name, vec![ms])),
        }
        if st.since.elapsed().as_secs_f32() >= 4.0 {
            for (n, v) in st.spans.iter_mut() {
                if v.is_empty() {
                    continue;
                }
                crate::util::diag(&summary(n, v));
                v.clear();
            }
            st.since = Instant::now();
        }
    });
}

fn summary(name: &str, v: &mut [f32]) -> String {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    let avg = v.iter().sum::<f32>() / n as f32;
    let q = |p: f32| v[((n as f32 - 1.0) * p).round() as usize];
    format!("perf {name}: n={n} avg={avg:.2}ms p50={:.2} p95={:.2} max={:.2}", q(0.5), q(0.95), v[n - 1])
}

/// Times its own life; records on drop.
pub struct Span(&'static str, Instant);

impl Drop for Span {
    fn drop(&mut self) {
        record(self.0, self.1.elapsed().as_secs_f32() * 1000.0);
    }
}

pub fn span(name: &'static str) -> Option<Span> {
    on().then(|| Span(name, Instant::now()))
}

// ---- startup timing guard -------------------------------------------------------------------

/// First data later than this after launch is a regression: logged to diagnostics.log
/// even with the probe off. CI fails the build on it (startup timing step).
pub const STARTUP_BUDGET_MS: u128 = 2500;
/// One sensor sample slower than this holds every number on screen: logged (once a minute).
pub const SLOW_SAMPLE_MS: u128 = 400;

/// Process start; `mark_start` sets it first thing in `main`.
pub fn started() -> Instant {
    static T: OnceLock<Instant> = OnceLock::new();
    *T.get_or_init(Instant::now)
}

pub fn mark_start() {
    let _ = started();
}

/// Record one startup milestone ("first sample", "first Monitor detail"). Logged once
/// per name: always when over budget, else only with the probe on.
pub fn milestone(name: &'static str) {
    use std::sync::Mutex;
    static SEEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    {
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if seen.contains(&name) {
            return;
        }
        seen.push(name);
    }
    let ms = started().elapsed().as_millis();
    if ms > STARTUP_BUDGET_MS {
        crate::util::diag(&format!("startup {name}: {ms} ms (slow, budget {STARTUP_BUDGET_MS} ms)"));
    } else if on() {
        crate::util::diag(&format!("startup {name}: {ms} ms"));
    }
}

// ---- sensor stages ---------------------------------------------------------------------------

/// The parts of one sensor sample, for the slow-sample breakdown and the stall watchdog.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Stage {
    Idle,
    Attach,
    Prime,
    Collect,
    Cpu,
    Memory,
    Gpu,
    GpuTemp,
    DriveSpace,
    Disk,
    Network,
    Processes,
    Detail,
    GpuDetail,
    Adapters,
    DevicePage,
    Power,
}

const STAGE_NAMES: [&str; 17] = [
    "idle", "attach counters", "prime counters", "PDH collect", "cpu", "memory", "gpu", "gpu temp", "drive space",
    "disk", "network", "processes", "monitor detail", "gpu engines", "adapters", "device page", "power",
];

impl Stage {
    pub fn name(self) -> &'static str {
        STAGE_NAMES[self as usize]
    }
    fn from_u8(v: u8) -> Stage {
        use Stage::*;
        [Idle, Attach, Prime, Collect, Cpu, Memory, Gpu, GpuTemp, DriveSpace, Disk, Network, Processes, Detail, GpuDetail, Adapters, DevicePage, Power]
            .get(v as usize)
            .copied()
            .unwrap_or(Idle)
    }
}

/// What the sensor thread is doing right now (read by the watchdog on the UI thread).
static STAGE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn current_stage() -> Stage {
    Stage::from_u8(STAGE.load(std::sync::atomic::Ordering::Relaxed))
}

/// Times each stage of one sample. Cheap: one clock read per stage.
pub struct Stages {
    t: Instant,
    cur: Stage,
    ms: [f32; STAGE_NAMES.len()],
}

impl Stages {
    pub fn start() -> Stages {
        Stages { t: Instant::now(), cur: Stage::Idle, ms: [0.0; STAGE_NAMES.len()] }
    }

    /// The sample moves on to `s`.
    pub fn enter(&mut self, s: Stage) {
        let now = Instant::now();
        self.ms[self.cur as usize] += (now - self.t).as_secs_f32() * 1000.0;
        self.t = now;
        self.cur = s;
        STAGE.store(s as u8, std::sync::atomic::Ordering::Relaxed);
    }

    /// End of the sample: the slowest stages, slowest first ("PDH collect 190 ms, processes 9 ms"),
    /// and the time spent waiting on purpose to prime new counters (not work).
    pub fn finish(mut self) -> (String, f32) {
        self.enter(Stage::Idle);
        let prime = self.ms[Stage::Prime as usize];
        let mut v: Vec<(usize, f32)> = self.ms.iter().copied().enumerate().filter(|(i, ms)| *i != 0 && *ms >= 1.0).collect();
        v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        (v.iter().take(4).map(|(i, ms)| format!("{} {:.0} ms", STAGE_NAMES[*i], ms)).collect::<Vec<_>>().join(", "), prime)
    }
}

/// Log a slow sensor sample with what took the time, at most once a minute. `ms` leaves
/// out the priming pause. The process's first sample also loads the PDH libraries: it only
/// counts as slow past the startup budget (the startup milestones time it too).
pub fn slow_sample(ms: u128, detail: bool, breakdown: &str, first: bool) {
    use std::sync::Mutex;
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    if first && on() {
        crate::util::diag(&format!("first sensor sample {ms} ms (detail {detail}): {breakdown}"));
    }
    if ms < if first { STARTUP_BUDGET_MS } else { SLOW_SAMPLE_MS } {
        return;
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|t| t.elapsed().as_secs() < 60) {
        return;
    }
    *last = Some(Instant::now());
    crate::util::diag(&format!("slow: sensor sample {ms} ms (detail {detail}): {breakdown}"));
}

/// A sample has been running for `secs` (the UI asked for the next one meanwhile): logged once
/// per stall, naming the stage it is stuck in. Every number on screen waits while this lasts.
pub fn stalled(secs: u64) {
    crate::util::diag(&format!("stalled: sensor sample running for {secs} s, in {}", current_stage().name()));
}

/// A background read (hardware inventory, device facts, Full speed check) that took over a
/// second: the page shows "Reading..." meanwhile, so it is worth a line in diagnostics.log.
pub fn slow_read(what: &str, ms: u128) {
    if ms >= 1000 {
        crate::util::diag(&format!("slow: {what} read {ms} ms"));
    } else if on() {
        crate::util::diag(&format!("{what} read {ms} ms"));
    }
}

// ---- live cadence -----------------------------------------------------------------------------

/// Samples reaching the UI: count and the longest gap, logged every 10 s with the probe on
/// (`cadence: 20 samples in 10.0 s, interval 500 ms, max gap 540 ms, detail true`). The CI
/// guard checks the widgets and the Monitor page keep moving at the set interval.
pub fn sample_arrived(interval_ms: u32, detail: bool) {
    use std::sync::Mutex;
    struct C {
        since: Instant,
        last: Instant,
        n: u32,
        gap: u128,
    }
    static S: Mutex<Option<C>> = Mutex::new(None);
    if !on() {
        return;
    }
    let now = Instant::now();
    let mut g = S.lock().unwrap_or_else(|e| e.into_inner());
    let c = g.get_or_insert(C { since: now, last: now, n: 0, gap: 0 });
    c.gap = c.gap.max((now - c.last).as_millis());
    c.last = now;
    c.n += 1;
    let span = (now - c.since).as_secs_f32();
    if span >= 10.0 {
        crate::util::diag(&format!(
            "cadence: {} samples in {span:.1} s, interval {interval_ms} ms, max gap {} ms, detail {detail}",
            c.n, c.gap
        ));
        *c = C { since: now, last: now, n: 0, gap: 0 };
    }
}

/// Time from a page opening to its first data. Over budget is always logged.
pub fn page_data(page: &str, ms: u128) {
    if ms > STARTUP_BUDGET_MS {
        crate::util::diag(&format!("open {page}: first data {ms} ms (slow, budget {STARTUP_BUDGET_MS} ms)"));
    } else if on() {
        crate::util::diag(&format!("open {page}: first data {ms} ms"));
    }
}
