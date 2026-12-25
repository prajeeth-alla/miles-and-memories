//! Phase 0's measurements of the map's frames.

use std::time::{Duration, Instant};

use mm_map_core::FrameTimings;

/// Longer pauses than this are rests between movements, not slow frames.
const REST: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct FrameStats {
    last: Option<Instant>,
    intervals: Vec<Duration>,
    draws: Vec<Duration>,
    readbacks: Vec<Duration>,
}

impl FrameStats {
    pub fn record(&mut self, at: Instant, timings: FrameTimings) {
        if let Some(interval) = self.last.map(|last| at - last).filter(|interval| *interval < REST) {
            self.intervals.push(interval);
        }
        self.last = Some(at);
        self.draws.push(timings.draw);
        self.readbacks.push(timings.readback);
    }

    pub fn summary(&self) -> Option<String> {
        let mean = self.intervals.iter().sum::<Duration>().checked_div(u32::try_from(self.intervals.len()).ok()?)?;
        let millis = |d: Duration| d.as_secs_f64() * 1000.0;
        Some(format!(
            "{} frames, {:.0} fps, interval p95 {:.1} ms, draw p50/p95 {:.1}/{:.1} ms, copy p50/p95 {:.1}/{:.1} ms",
            self.draws.len(),
            1.0 / mean.as_secs_f64(),
            millis(percentile(&self.intervals, 95)),
            millis(percentile(&self.draws, 50)),
            millis(percentile(&self.draws, 95)),
            millis(percentile(&self.readbacks, 50)),
            millis(percentile(&self.readbacks, 95)),
        ))
    }
}

fn percentile(values: &[Duration], percent: usize) -> Duration {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    sorted.get((sorted.len() * percent / 100).min(sorted.len().saturating_sub(1))).copied().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rests_do_not_count_as_slow_frames() {
        let start = Instant::now();
        let mut stats = FrameStats::default();
        for at in [0, 20, 40, 5_000, 5_020] {
            stats.record(start + Duration::from_millis(at), FrameTimings::default());
        }
        let summary = stats.summary().unwrap();
        assert!(summary.starts_with("5 frames, 50 fps, interval p95 20.0 ms"), "{summary}");
    }

    #[test]
    fn nothing_measured_says_nothing() {
        assert_eq!(FrameStats::default().summary(), None);
    }
}
