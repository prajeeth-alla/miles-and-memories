//! Moves what the phone reports once a second evenly over the map.

use std::time::{Duration, Instant};

use crate::Location;

/// About how long a turn takes, in seconds: two thirds of it are done by then.
const TURN: f64 = 0.3;
/// Further than this, in metres, nobody goes between two reports.
const FAR: f64 = 500.0;

pub(crate) struct Glide {
    from: Location,
    to: Location,
    begun: Instant,
    takes: Duration,
    heading: Option<f64>,
    stepped: Instant,
}

impl Glide {
    pub(crate) fn new(location: Location, now: Instant) -> Self {
        Self {
            from: location,
            to: location,
            begun: now,
            takes: Duration::ZERO,
            heading: location.heading,
            stepped: now,
        }
    }

    /// From wherever it is now. It takes as long as the next report will.
    pub(crate) fn go_to(&mut self, to: Location, now: Instant) {
        let from = self.step(now);
        if from.at.metres_to(to.at) > FAR {
            *self = Self::new(to, now);
            return;
        }
        // The compass reports more often, and moves nothing.
        if to.at != self.to.at {
            let since = now.saturating_duration_since(self.begun).mul_f64(1.1);
            self.takes = since.clamp(Duration::from_millis(300), Duration::from_millis(1200));
            self.from = from;
            self.begun = now;
        }
        self.to = to;
        self.heading = to.heading.map(|heading| self.heading.unwrap_or(heading));
    }

    pub(crate) fn step(&mut self, now: Instant) -> Location {
        let seconds = now.saturating_duration_since(self.stepped).as_secs_f64();
        self.stepped = now;
        self.heading = self.to.heading.map(|to| turned(self.heading.unwrap_or(to), to, seconds));
        let share = self.share(now);
        Location {
            at: self.from.at.towards(self.to.at, share),
            accuracy: self.from.accuracy + (self.to.accuracy - self.from.accuracy) * share,
            heading: self.heading,
        }
    }

    pub(crate) fn moves(&self, now: Instant) -> bool {
        self.share(now) < 1.0 || self.heading != self.to.heading
    }

    fn share(&self, now: Instant) -> f64 {
        if self.takes.is_zero() {
            return 1.0;
        }
        (now.saturating_duration_since(self.begun).as_secs_f64() / self.takes.as_secs_f64()).min(1.0)
    }
}

/// How far to turn within so many seconds, the short way round. It gets there.
pub(crate) fn turned(from: f64, to: f64, seconds: f64) -> f64 {
    let left = (to - from + 180.0).rem_euclid(360.0) - 180.0;
    let rest = left * (-seconds / TURN).exp();
    if rest.abs() < 0.2 { to } else { (to - rest).rem_euclid(360.0) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mm_domain::Coordinate;

    fn location(north: f64, heading: Option<f64>) -> Location {
        Location { at: Coordinate::new(north / 111_195.0, 0.0).unwrap(), accuracy: 5.0, heading }
    }

    #[test]
    fn it_moves_evenly_whatever_the_compass_says_meanwhile() {
        let start = Instant::now();
        let after = |millis| start + Duration::from_millis(millis);
        let mut glide = Glide::new(location(0.0, Some(350.0)), start);
        glide.go_to(location(11.0, Some(10.0)), after(1000));
        let mut last = 0.0;
        for tick in 1..=10 {
            if tick == 5 {
                glide.go_to(location(11.0, Some(12.0)), after(1500));
            }
            let north = glide.step(after(1000 + tick * 100)).at.latitude() * 111_195.0;
            assert!((north - last - 1.0).abs() < 0.01, "{north} after {last}");
            last = north;
        }
        assert!(glide.moves(after(2000)));
        let end = glide.step(after(5000));
        assert_eq!(end, location(11.0, Some(12.0)));
        assert!(!glide.moves(after(5000)));
        // Another city is no walk.
        glide.go_to(location(9000.0, None), after(6000));
        assert_eq!(glide.step(after(6000)), location(9000.0, None));
    }

    #[test]
    fn it_turns_the_short_way() {
        let step = turned(350.0, 10.0, 0.1);
        assert!(step > 350.0 && step < 360.0, "{step}");
        assert_eq!(turned(359.95, 0.0, 0.1), 0.0);
    }
}
