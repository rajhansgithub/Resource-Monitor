//! System drive capacity via GetDiskFreeSpaceExW, refreshed at most every 30 seconds.

use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

const REFRESH_SECS: f64 = 30.0;

#[derive(Default)]
pub struct SystemDrive {
    /// Seconds since the last read attempt; None = never read.
    age: Option<f64>,
    used: u64,
    total: u64,
}

impl SystemDrive {
    /// Re-reads when due, or now with `force` (the tray popup's read-now lamp). Returns
    /// (used, total, used %) from the cached values.
    pub fn sample(&mut self, elapsed: f64, force: bool) -> (u64, u64, Option<f32>) {
        let due = force || self.age.map_or(true, |a| a + elapsed >= REFRESH_SECS);
        if due {
            self.age = Some(0.0);
            if let Some((total, free)) = query() {
                self.total = total;
                self.used = total.saturating_sub(free);
            }
        } else if let Some(a) = &mut self.age {
            *a += elapsed;
        }
        let pct = (self.total > 0)
            .then(|| (self.used as f64 / self.total as f64 * 100.0).clamp(0.0, 100.0) as f32);
        (self.used, self.total, pct)
    }

    /// Seconds since the values were read (0 right after a read).
    pub fn age(&self) -> f64 {
        self.age.unwrap_or(0.0)
    }
}

fn query() -> Option<(u64, u64)> {
    let mut root: Vec<u16> = Vec::with_capacity(8);
    if let Ok(d) = std::env::var("SystemDrive") {
        root.extend(d.trim_end_matches(['\\', '/']).encode_utf16());
        root.push(b'\\' as u16);
    }
    if root.len() < 3 {
        root.clear();
        root.extend(r"C:\".encode_utf16());
    }
    root.push(0);
    let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
    // SAFETY: root is NUL-terminated; out pointers are valid.
    let ok = unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut avail, &mut total, &mut free) };
    (ok != 0 && total > 0).then_some((total, free))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn force_reads_before_the_30_s_are_up() {
        let mut d = SystemDrive::default();
        d.sample(0.0, false);
        d.sample(4.0, false);
        assert_eq!(d.age(), 4.0);
        d.sample(1.0, true);
        assert_eq!(d.age(), 0.0);
    }
}
