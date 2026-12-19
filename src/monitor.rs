//! CPU and RAM monitoring while a job runs (reads /proc, no extra crates).

/// (busy + idle ticks, idle ticks) from the first line of /proc/stat.
pub fn parse_cpu(stat: &str) -> Option<(u64, u64)> {
    let line = stat.lines().next()?;
    let mut it = line.split_whitespace();
    if it.next()? != "cpu" {
        return None;
    }
    let v: Vec<u64> = it.filter_map(|x| x.parse().ok()).collect();
    if v.len() < 4 {
        return None;
    }
    let idle = v[3] + v.get(4).copied().unwrap_or(0); // idle + iowait
    Some((v.iter().take(8).sum(), idle))
}

/// CPU load in percent between two readings.
pub fn cpu_percent(prev: (u64, u64), now: (u64, u64)) -> f64 {
    let total = now.0.saturating_sub(prev.0) as f64;
    let idle = now.1.saturating_sub(prev.1) as f64;
    if total <= 0.0 { 0.0 } else { (100.0 * (total - idle) / total).clamp(0.0, 100.0) }
}

/// (total GB, available GB) from /proc/meminfo.
pub fn parse_meminfo(text: &str) -> Option<(f64, f64)> {
    let kb = |key: &str| -> Option<f64> {
        text.lines().find(|l| l.starts_with(key))?.split_whitespace().nth(1)?.parse::<f64>().ok()
    };
    Some((kb("MemTotal:")? / 1.0e6, kb("MemAvailable:")? / 1.0e6))
}

/// One sample every time `sample` is called; keeps the history for plotting.
#[derive(Default)]
pub struct Sampler {
    prev: Option<(u64, u64)>,
    /// (seconds, cpu %, RAM used in GB)
    pub history: Vec<[f64; 3]>,
    pub total_gb: f64,
}

impl Sampler {
    pub fn clear(&mut self) {
        self.prev = None;
        self.history.clear();
    }

    pub fn sample(&mut self, seconds: f64) {
        let now = std::fs::read_to_string("/proc/stat").ok().and_then(|t| parse_cpu(&t));
        let mem = std::fs::read_to_string("/proc/meminfo").ok().and_then(|t| parse_meminfo(&t));
        if let (Some(now), Some((total, avail))) = (now, mem) {
            let cpu = self.prev.map_or(0.0, |p| cpu_percent(p, now));
            self.prev = Some(now);
            self.total_gb = total;
            self.history.push([seconds, cpu, total - avail]);
        }
    }

    pub fn peak_ram_gb(&self) -> f64 {
        self.history.iter().map(|h| h[2]).fold(0.0, f64::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_load_between_two_readings() {
        let a = parse_cpu("cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 1 2 3 4").unwrap();
        let b = parse_cpu("cpu  250 0 250 900 0 0 0 0 0 0").unwrap();
        // 400 more ticks, 100 of them idle: 75 % busy
        assert!((cpu_percent(a, b) - 75.0).abs() < 1e-9);
        assert_eq!(cpu_percent(a, a), 0.0);
        assert!(parse_cpu("nonsense").is_none());
    }

    #[test]
    fn memory_numbers() {
        let t = "MemTotal:       16000000 kB\nMemFree: 1 kB\nMemAvailable:    6000000 kB\n";
        let (total, avail) = parse_meminfo(t).unwrap();
        assert!((total - 16.0).abs() < 1e-9 && (avail - 6.0).abs() < 1e-9);
        assert!(parse_meminfo("MemTotal: 1 kB").is_none());
    }

    #[test]
    fn sampler_collects_history_on_this_machine() {
        let mut s = Sampler::default();
        s.sample(0.0);
        s.sample(1.0);
        assert_eq!(s.history.len(), 2);
        assert!(s.history[1][1] >= 0.0 && s.history[1][1] <= 100.0 && s.history[1][2] > 0.0);
        assert!(s.peak_ram_gb() > 0.0);
        s.clear();
        assert!(s.history.is_empty());
    }
}
