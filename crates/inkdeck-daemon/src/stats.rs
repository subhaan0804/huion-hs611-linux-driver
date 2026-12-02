//! Latency measurement for `--stats`. Nothing here runs unless the flag is given.

use std::fmt;
use std::time::Duration;

/// Buckets of doubling width: bucket `n` holds 2^(n-1) to 2^n - 1 nanoseconds.
const BUCKETS: usize = 40;

#[derive(Clone)]
pub struct Histogram {
    buckets: [u64; BUCKETS],
    count: u64,
    sum_ns: u128,
    max_ns: u64,
}

impl Default for Histogram {
    fn default() -> Self {
        Self {
            buckets: [0; BUCKETS],
            count: 0,
            sum_ns: 0,
            max_ns: 0,
        }
    }
}

impl Histogram {
    pub fn record(&mut self, duration: Duration) {
        let ns = u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX);
        let bucket = (u64::BITS - ns.leading_zeros()) as usize;
        self.buckets[bucket.min(BUCKETS - 1)] += 1;
        self.count += 1;
        self.sum_ns += u128::from(ns);
        self.max_ns = self.max_ns.max(ns);
    }

    pub fn count(&self) -> u64 {
        self.count
    }

    /// An upper bound of the value that `fraction` of the samples do not exceed. It is exact to
    /// within a factor of two, which is plenty for telling microseconds from milliseconds.
    pub fn percentile(&self, fraction: f64) -> Duration {
        if self.count == 0 {
            return Duration::ZERO;
        }
        let wanted = (self.count as f64 * fraction).ceil().max(1.0) as u64;
        let mut seen = 0;
        for (bucket, count) in self.buckets.iter().enumerate() {
            seen += count;
            if seen >= wanted {
                let upper = if bucket == 0 { 0 } else { (1u64 << bucket) - 1 };
                return Duration::from_nanos(upper.min(self.max_ns));
            }
        }
        Duration::from_nanos(self.max_ns)
    }

    pub fn mean(&self) -> Duration {
        match u64::try_from(self.sum_ns.checked_div(u128::from(self.count)).unwrap_or(0)) {
            Ok(ns) => Duration::from_nanos(ns),
            Err(_) => Duration::MAX,
        }
    }

    pub fn max(&self) -> Duration {
        Duration::from_nanos(self.max_ns)
    }
}

impl fmt::Display for Histogram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let us = |d: Duration| d.as_secs_f64() * 1e6;
        write!(
            f,
            "n={} mean={:.1}us p50<={:.0}us p99<={:.0}us p99.9<={:.0}us max={:.0}us",
            self.count,
            us(self.mean()),
            us(self.percentile(0.5)),
            us(self.percentile(0.99)),
            us(self.percentile(0.999)),
            us(self.max()),
        )
    }
}

/// What `--stats` collects.
#[derive(Default)]
pub struct Stats {
    /// From the report being read to its output having been written.
    pub processing: Histogram,
    /// Only the writing part of that.
    pub writing: Histogram,
    /// Only in a replay: how late each report was handled compared with its recorded time.
    pub lateness: Histogram,
}

impl Stats {
    pub fn summary(&self) -> String {
        let mut text = format!(
            "reading to output: {}\n  of which writing:  {}",
            self.processing, self.writing
        );
        if self.lateness.count() > 0 {
            text.push_str(&format!("\n  wake-up lateness:  {}", self.lateness));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_are_upper_bounds_within_a_factor_of_two() {
        let mut h = Histogram::default();
        for us in 1..=100 {
            h.record(Duration::from_micros(us));
        }
        assert_eq!(h.count(), 100);
        let p50 = h.percentile(0.5);
        assert!(
            (50_000..=100_000).contains(&(p50.as_nanos() as u64)),
            "{p50:?}"
        );
        assert_eq!(h.percentile(1.0), Duration::from_micros(100));
        assert_eq!(h.max(), Duration::from_micros(100));
        assert_eq!(h.mean(), Duration::from_nanos(50_500));
    }

    #[test]
    fn an_empty_histogram_and_extreme_values_do_not_panic() {
        let mut h = Histogram::default();
        assert_eq!(
            (h.percentile(0.99), h.mean(), h.max()),
            (Duration::ZERO, Duration::ZERO, Duration::ZERO)
        );
        h.record(Duration::ZERO);
        h.record(Duration::from_secs(1_000_000));
        assert_eq!(h.count(), 2);
        assert!(h.to_string().contains("n=2"));
    }
}
