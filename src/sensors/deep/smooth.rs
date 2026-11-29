//! Per-app byte rates averaged over the last few seconds.
//!
//! The ETW traces (per-app network and per-letter disk bytes) deliver their events in
//! buffers that Windows flushes about once a second (`FlushTimer`). The page samples about
//! once a second too, so the two beat: one sample gets two flushes, the next gets none and
//! every app reads 0 B/s. The "Traffic by app" and per-drive app lists then blinked between
//! the apps and "No app is using ..." several times a second. Averaging over a window a
//! few flushes long keeps every interval's bytes in view, so the list stays put.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

/// Rates are averaged over at least this many seconds of samples.
pub const WINDOW_SECS: f64 = 4.0;

/// (a bytes, b bytes) per key moved in one sample interval.
type Moved<K> = HashMap<K, (f64, f64)>;

/// Bytes moved per key over each recent sample interval.
pub struct Smooth<K> {
    /// (interval seconds, bytes per key), oldest first.
    hist: VecDeque<(f64, Moved<K>)>,
}

impl<K> Default for Smooth<K> {
    fn default() -> Self {
        Smooth { hist: VecDeque::new() }
    }
}

impl<K: Copy + Eq + Hash> Smooth<K> {
    /// Forget everything (the page closed, or the trace restarted).
    pub fn clear(&mut self) {
        self.hist.clear();
    }

    /// Add one interval's per-key rates (`elapsed` seconds long) and return the average
    /// rate per key over the window. Keys that moved nothing in the window are left out.
    pub fn push(&mut self, elapsed: f64, rates: impl Iterator<Item = (K, f64, f64)>) -> HashMap<K, (f64, f64)> {
        if !(elapsed.is_finite() && elapsed > 0.0) {
            return self.average();
        }
        let mut m: HashMap<K, (f64, f64)> = HashMap::new();
        for (k, a, b) in rates {
            let e = m.entry(k).or_default();
            e.0 += a.max(0.0) * elapsed;
            e.1 += b.max(0.0) * elapsed;
        }
        self.hist.push_back((elapsed, m));
        // Drop the oldest interval while the rest still covers the window.
        while self.hist.len() > 1 && self.secs() - self.hist[0].0 >= WINDOW_SECS {
            self.hist.pop_front();
        }
        self.average()
    }

    fn secs(&self) -> f64 {
        self.hist.iter().map(|h| h.0).sum()
    }

    fn average(&self) -> HashMap<K, (f64, f64)> {
        let secs = self.secs();
        let mut out: HashMap<K, (f64, f64)> = HashMap::new();
        if secs <= 0.0 {
            return out;
        }
        for (_, m) in &self.hist {
            for (k, (a, b)) in m {
                let e = out.entry(*k).or_default();
                e.0 += a;
                e.1 += b;
            }
        }
        out.retain(|_, v| v.0 + v.1 > 0.0);
        for v in out.values_mut() {
            v.0 /= secs;
            v.1 /= secs;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The v2.29.0 flicker: bytes arrive in every other 1 s sample (ETW flushes about once
    /// a second). Every sample must still show the app at its true average rate.
    #[test]
    fn bursty_flushes_never_read_zero() {
        let mut s: Smooth<u32> = Smooth::default();
        let mut seen = Vec::new();
        for i in 0..10 {
            let burst = if i % 2 == 0 { 2000.0 } else { 0.0 };
            let avg = s.push(1.0, std::iter::once((7, burst, burst / 2.0)));
            seen.push(avg.get(&7).copied());
        }
        assert!(seen.iter().all(Option::is_some), "app vanished on a quiet sample: {seen:?}");
        let (down, up) = seen.last().unwrap().unwrap();
        assert!((800.0..=1200.0).contains(&down), "down {down}");
        assert!((400.0..=600.0).contains(&up), "up {up}");
    }

    #[test]
    fn steady_rate_is_kept() {
        let mut s: Smooth<u32> = Smooth::default();
        let mut last = HashMap::new();
        for _ in 0..6 {
            last = s.push(1.0, [(1, 500.0, 100.0)].into_iter());
        }
        let (a, b) = last[&1];
        assert!((a - 500.0).abs() < 1e-6 && (b - 100.0).abs() < 1e-6);
    }

    #[test]
    fn app_leaves_after_the_window() {
        let mut s: Smooth<u32> = Smooth::default();
        s.push(1.0, [(1, 500.0, 0.0)].into_iter());
        let mut gone = false;
        for _ in 0..5 {
            gone = !s.push(1.0, std::iter::empty()).contains_key(&1);
        }
        assert!(gone, "an app that stopped must drop out once the window passes");
    }

    #[test]
    fn long_intervals_keep_one_sample() {
        let mut s: Smooth<u32> = Smooth::default();
        s.push(5.0, [(1, 100.0, 0.0)].into_iter());
        let v = s.push(5.0, [(1, 300.0, 0.0)].into_iter());
        assert!((v[&1].0 - 300.0).abs() < 1e-6, "5 s samples need no averaging: {:?}", v[&1]);
    }

    #[test]
    fn bad_interval_is_ignored() {
        let mut s: Smooth<u32> = Smooth::default();
        s.push(1.0, [(1, 100.0, 0.0)].into_iter());
        let v = s.push(0.0, [(1, 1e12, 0.0)].into_iter());
        assert!((v[&1].0 - 100.0).abs() < 1e-6);
    }
}
