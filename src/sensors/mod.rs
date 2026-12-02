//! System sensors. No driver, no admin. All sources are user-mode Windows APIs.
//!
//! PUBLIC API CONTRACT (used by the UI — do not change signatures):
//!
//!   let mut s = Sensors::new();
//!   let (snap, stages) = s.sample_timed(&SampleOpts { .. }); // ~once per interval; stages = slowest parts
//!   let list: Vec<AdapterInfo> = worker::adapters();        // for the tray menu
//!   let pid: Option<u32> = sensors::find_process("Memory Compression"); // one-shot, never per tick
//!
//!   CPU ceiling fields on `Snapshot` (PDH, attached once to the shared query; `None` when the
//!   counter does not exist on this PC, which is common for the thermal zone one):
//!     cpu_perf_limit         % of max performance the system allows right now (100 = no cap)
//!     cpu_perf_pct           current speed as % of nominal (above 100 with turbo)
//!     cpu_perf_flags         raw "Performance Limit Flags" bit mask (nonzero = some limit active)
//!     thermal_passive_limit  lowest "% Passive Limit" across ACPI thermal zones

mod cpu;
pub mod deep;
pub mod detail;
pub mod hw;
mod disk;
mod gpu;
mod gpu_temp;
mod mem;
mod net;
mod pdh;
mod perf;
mod power;
mod procs;
pub mod appname;
mod volume;
pub mod worker;

use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

#[derive(Clone, Debug, Default)]
pub struct ProcStat {
    pub pid: u32,
    /// Image name without ".exe" (e.g. "chrome").
    pub name: String,
    /// Percent of total machine CPU, 0..100.
    pub cpu: f32,
    /// Read+write+other I/O bytes per second.
    pub io_bps: f64,
    /// Private working set / working set bytes.
    pub mem: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Battery {
    /// 0..100
    pub percent: u8,
    pub charging: bool,
    pub on_ac: bool,
    /// Remaining seconds when known.
    pub secs_left: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct AdapterInfo {
    /// Stable key used in settings (interface alias, e.g. "Wi-Fi").
    pub alias: String,
    /// Human description (e.g. "Intel(R) Wi-Fi 6E AX211").
    pub description: String,
    pub connected: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// Total CPU 0..100 (matches Task Manager where possible).
    pub cpu: f32,
    pub ram_pct: f32,
    pub ram_used: u64,
    pub ram_total: u64,
    /// Busiest GPU engine utilisation 0..100. None = unavailable.
    pub gpu: Option<f32>,
    /// Dedicated VRAM in use (busiest adapter), bytes.
    pub vram_used: Option<u64>,
    /// Hottest GPU adapter temperature in deg C (WDDM driver). None = unavailable.
    pub gpu_temp: Option<f32>,
    pub gpu_fan_rpm: Option<u32>,
    /// Reserved: the driver reports power only as a fraction of TDP, so this stays None.
    pub gpu_power_w: Option<f32>,
    /// System drive space (refreshed every ~30 s).
    pub disk_used_pct: Option<f32>,
    pub disk_used: u64,
    pub disk_total: u64,
    /// Bytes/s, all physical disks.
    pub disk_read: f64,
    pub disk_write: f64,
    /// Disk active time 0..100 (max over physical disks).
    pub disk_active: Option<f32>,
    /// Bytes/s for selected adapter(s).
    pub net_up: f64,
    pub net_down: f64,
    /// Exact byte counts since previous sample (for usage accounting).
    pub net_sent_delta: u64,
    pub net_recv_delta: u64,
    /// Up to 5 each, sorted descending. Empty unless SampleOpts::procs.
    pub top_cpu: Vec<ProcStat>,
    pub top_io: Vec<ProcStat>,
    pub top_mem: Vec<ProcStat>,
    pub proc_count: u32,
    pub battery: Option<Battery>,
    pub uptime_secs: u64,
    /// `% Performance Limit`: share of max CPU performance currently allowed, 0..100.
    pub cpu_perf_limit: Option<f32>,
    /// `% Processor Performance`: current speed vs nominal; above 100 when boosting.
    pub cpu_perf_pct: Option<f32>,
    /// `Performance Limit Flags` bit mask (thinly documented; nonzero = some limit is active).
    pub cpu_perf_flags: Option<u32>,
    /// Lowest `% Passive Limit` over the ACPI thermal zones (below 100 = thermal throttling).
    pub thermal_passive_limit: Option<f32>,
    /// Seconds since previous sample (first sample: 0).
    pub elapsed: f64,
}

#[derive(Clone, Debug, Default)]
pub struct SampleOpts {
    /// None/empty = auto (all connected physical adapters, no double counting).
    pub adapter: Option<String>,
    pub gpu: bool,
    pub disk: bool,
    pub procs: bool,
    /// The Monitor page is on screen: collect `Detail` too (implies gpu, disk and procs).
    pub detail: bool,
    /// The device page open on the Monitor page (with `detail`): its deep live values.
    pub dev: Option<deep::Dev>,
    /// The Bluetooth module is on: list paired devices while the Monitor page is on screen.
    pub bt: bool,
    /// Add-ons that are on: read while the Monitor page is on screen.
    pub addons: deep::addons::On,
    /// What the hover window's items need (with `detail`, while it is open).
    pub hover: deep::Needs,
    /// `detail` is for the hover window alone.
    pub hover_only: bool,
}

/// Gap between the priming collection and the real one when counters were just attached:
/// long enough for steady rates, short enough that the first numbers feel instant.
const PRIME_MS: u64 = 150;

/// Monotonic clock based on QueryPerformanceCounter.
struct Clock {
    freq: f64,
    last: Option<i64>,
}

impl Clock {
    fn new() -> Self {
        let mut f = 0i64;
        // SAFETY: valid out pointer.
        unsafe { QueryPerformanceFrequency(&mut f) };
        Clock { freq: f.max(1) as f64, last: None }
    }

    /// Seconds since the previous call (0 on the first call).
    fn tick(&mut self) -> f64 {
        let mut now = 0i64;
        // SAFETY: valid out pointer.
        unsafe { QueryPerformanceCounter(&mut now) };
        let elapsed = self.last.map_or(0.0, |l| (now - l).max(0) as f64 / self.freq);
        self.last = Some(now);
        elapsed
    }
}

pub struct Sensors {
    snap: Snapshot,
    clock: Clock,
    cpu: cpu::Cpu,
    perf: perf::Perf,
    gpu: gpu::Gpu,
    gpu_temp: gpu_temp::GpuTemp,
    sys_drive: volume::SystemDrive,
    disk: disk::Disk,
    net: net::Net,
    procs: procs::Procs,
    detail: detail::DetailSensors,
    net_detail: net::NetDetail,
    deep: deep::live::LiveSensors,
    gpu_pids: Vec<(u32, f32)>,
    /// `pdh::Query::added` at the last priming collection.
    primed: u32,
    // Declared last: counters above are dropped before the query that owns them.
    pdh: Option<pdh::Query>,
}

impl Sensors {
    pub fn new() -> Self {
        let s = Sensors {
            snap: Snapshot::default(),
            clock: Clock::new(),
            cpu: cpu::Cpu::default(),
            perf: perf::Perf::default(),
            gpu: gpu::Gpu::default(),
            gpu_temp: gpu_temp::GpuTemp::default(),
            sys_drive: volume::SystemDrive::default(),
            disk: disk::Disk::default(),
            net: net::Net::default(),
            procs: procs::Procs::new(),
            detail: detail::DetailSensors::default(),
            net_detail: net::NetDetail::default(),
            deep: deep::live::LiveSensors::default(),
            gpu_pids: Vec::new(),
            primed: 0,
            pdh: pdh::Query::open(),
        };
        s.warm_up()
    }

    /// Runs as the sensor thread starts, before the first tick: the first counter added in a
    /// process loads the PDH libraries and counter names (a few hundred ms). Done here, the
    /// first sample is not held up by it, and CPU has a previous reading by then.
    fn warm_up(mut self) -> Self {
        if let Some(q) = &self.pdh {
            self.cpu.attach(q);
            self.perf.attach(q);
            q.collect();
            self.primed = q.added();
        }
        self
    }

    /// Take a sample. Also returns what took the time ("PDH collect 190 ms, processes 9 ms")
    /// and how long it paused to prime new counters, ms.
    pub fn sample_timed(&mut self, opts: &SampleOpts) -> (&Snapshot, String, f32) {
        use crate::perf::Stage;
        let mut st = crate::perf::Stages::start();
        let mut owned;
        let opts = if opts.detail && !(opts.gpu && opts.disk && opts.procs) {
            owned = opts.clone();
            owned.gpu = true;
            owned.disk = true;
            owned.procs = true;
            &owned
        } else {
            opts
        };

        // One PDH collection per sample; counters are attached only while their metric is enabled.
        if let Some(q) = &self.pdh {
            st.enter(Stage::Attach);
            self.cpu.attach(q);
            self.perf.attach(q);
            self.gpu.sync(q, opts.gpu);
            self.disk.sync(q, opts.disk);
            self.detail.sync(q, opts.detail);
            if opts.detail {
                self.deep.sync(q, opts.dev, opts.hover);
            } else {
                self.deep.sync(q, None, deep::Needs::default());
            }
            self.deep.hover_only = opts.hover_only;
            self.deep.bt_on = opts.bt;
            self.deep.addons_on = opts.addons;
            // Counters just attached (app start, Monitor or a device page opening) have no
            // previous value, and rate counters read nothing on their first collection: the
            // page would show 0% and "Collecting..." for a whole interval. Collect once now
            // and again a moment later, so the very first numbers are real.
            if q.added() != self.primed {
                st.enter(Stage::Prime);
                self.primed = q.added();
                q.collect();
                if opts.procs && self.procs.cold() {
                    let mut scratch = Snapshot::default();
                    self.procs.sample(&mut scratch, None);
                }
                std::thread::sleep(std::time::Duration::from_millis(PRIME_MS));
            }
            st.enter(Stage::Collect);
            q.collect();
        }
        let elapsed = self.clock.tick();

        let s = &mut self.snap;
        s.elapsed = elapsed;
        st.enter(Stage::Cpu);
        s.cpu = self.cpu.sample();
        self.perf.sample(s);
        st.enter(Stage::Memory);
        (s.ram_used, s.ram_total) = mem::usage();
        s.ram_pct = if s.ram_total > 0 {
            (s.ram_used as f64 / s.ram_total as f64 * 100.0) as f32
        } else {
            0.0
        };

        st.enter(Stage::Gpu);
        (s.gpu, s.vram_used) = if opts.gpu { self.gpu.sample() } else { (None, None) };

        st.enter(Stage::GpuTemp);
        (s.gpu_temp, s.gpu_fan_rpm) = if opts.gpu { self.gpu_temp.sample() } else { (None, None) };
        s.gpu_power_w = None;
        st.enter(Stage::DriveSpace);
        (s.disk_used, s.disk_total, s.disk_used_pct) = self.sys_drive.sample(elapsed);

        st.enter(Stage::Disk);
        if opts.disk {
            let d = self.disk.sample();
            (s.disk_read, s.disk_write, s.disk_active) = (d.read, d.write, d.active);
        } else {
            (s.disk_read, s.disk_write, s.disk_active) = (0.0, 0.0, None);
        }

        st.enter(Stage::Network);
        self.net.sample(opts.adapter.as_deref(), elapsed, s);

        st.enter(Stage::Processes);
        if opts.procs {
            let all = opts.detail.then_some(&mut self.detail.d.procs);
            self.procs.sample(s, all);
        } else {
            self.procs.reset();
            s.top_cpu.clear();
            s.top_io.clear();
            s.top_mem.clear();
            s.proc_count = 0;
        }

        if opts.detail {
            st.enter(Stage::Detail);
            self.detail.sample(elapsed);
            st.enter(Stage::GpuDetail);
            let d = &mut self.detail.d;
            self.gpu.detail(&mut d.engines, &mut self.gpu_pids);
            for p in &mut d.procs {
                p.gpu = self.gpu_pids.iter().find(|g| g.0 == p.pid).map_or(0.0, |g| g.1);
            }
            st.enter(Stage::Adapters);
            let slow = self.detail.slow_due();
            self.net_detail.sample(elapsed, slow, &mut self.detail.d.adapters);
            st.enter(Stage::DevicePage);
            let d = &mut self.detail.d;
            let nums: Vec<u32> = d.disks.iter().filter_map(|x| x.num).collect();
            self.deep.sample(elapsed, &nums, &mut d.deep);
        } else {
            self.net_detail.reset();
        }

        st.enter(Stage::Power);
        let s = &mut self.snap;
        s.battery = power::battery();
        s.uptime_secs = power::uptime_secs();
        let (breakdown, prime) = st.finish();
        (&self.snap, breakdown, prime)
    }

    /// Monitor page detail from the last sample taken with `SampleOpts::detail`.
    pub fn detail(&self) -> &detail::Detail {
        &self.detail.d
    }
}

/// PID of the first process whose image name (without ".exe") matches `name`, ignoring case.
/// One full process-list query: call once at start (or after a failure), never per tick.
pub fn find_process(name: &str) -> Option<u32> {
    procs::find_pid(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first Monitor sample after the page opens already holds real numbers: per-core
    /// load, process rows and memory, not zeros waiting for a second tick. Counters attached
    /// just now are primed once; the next sample does not wait again.
    #[test]
    fn first_monitor_sample_is_real_and_quick() {
        let mut s = Sensors::new();
        let opts = SampleOpts { detail: true, gpu: true, disk: true, procs: true, bt: true, ..Default::default() };
        let t = std::time::Instant::now();
        let (snap, stages, _) = s.sample_timed(&opts);
        let snap = snap.clone();
        let ms = t.elapsed().as_millis();
        let d = s.detail().clone();
        println!(
            "first Monitor sample: {ms} ms ({stages}); per-core {} of {} logical, processes {}, rows {}, ram {} MB",
            d.core_pct.len(),
            d.logical,
            d.processes,
            d.procs.len(),
            snap.ram_used >> 20
        );
        assert!(ms < 1500, "first Monitor sample took {ms} ms ({stages})");
        assert!(d.logical > 0 && !d.core_pct.is_empty(), "no per-core values on the first sample");
        assert!(d.processes > 0 && !d.procs.is_empty(), "no processes on the first sample");
        assert!(snap.ram_total > 0 && snap.ram_used > 0, "no memory numbers on the first sample");
        assert!(snap.uptime_secs > 0);
        let primed = s.primed;
        let t = std::time::Instant::now();
        let (_, stages, prime) = s.sample_timed(&opts);
        assert_eq!(prime, 0.0);
        let ms = t.elapsed().as_millis();
        println!("second Monitor sample: {ms} ms ({stages})");
        assert_eq!(s.primed, primed, "the second sample primed again");
        assert!(!stages.contains("prime"), "the second sample waited to prime: {stages}");
    }

    /// A slow source on the sensor thread names itself: the breakdown lists the stages.
    #[test]
    fn stages_name_the_slow_part() {
        let mut st = crate::perf::Stages::start();
        st.enter(crate::perf::Stage::Collect);
        std::thread::sleep(std::time::Duration::from_millis(30));
        st.enter(crate::perf::Stage::Processes);
        let (b, prime) = st.finish();
        assert!(b.starts_with("PDH collect"), "{b}");
        assert_eq!(prime, 0.0);
    }
}
