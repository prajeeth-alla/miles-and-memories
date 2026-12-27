//! Makes one steady movement of the positions that a phone reports, which
//! wander by metres even when it lies still. It does no I/O and knows no clock.

use crate::Coordinate;

/// After so many seconds without a position, the next one starts anew.
const FORGET: f64 = 10.0;
/// A direction stays for so many seconds after the phone last knew it, so that
/// a pause between two steps doesn't lose it.
const HOLD: f64 = 5.0;
/// Below this many metres a second, someone stands.
const STANDS: f64 = 0.4;
/// Off by so many times what is likely, or by so many metres, is a leap.
const LEAP: f64 = 4.0;
const LEAST_LEAP: f64 = 25.0;

/// What a phone reports.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fix {
    pub at: Coordinate,
    /// In metres. 0 if it isn't known.
    pub accuracy: f64,
    /// In metres a second.
    pub speed: Option<f64>,
    /// Where it is going, in degrees from north. Nothing, if that is a guess.
    pub heading: Option<f64>,
}

/// A Kalman filter whose guess goes on at the speed that the phone reports, or
/// that its positions show.
#[derive(Clone, Copy, Debug, Default)]
pub struct Track {
    now: Option<State>,
}

#[derive(Clone, Copy, Debug)]
struct State {
    at: Coordinate,
    /// How unsure that is, in square metres.
    variance: f64,
    /// Metres a second to the east and to the north.
    going: (f64, f64),
    heading: Option<f64>,
    /// Seconds since a report had a heading.
    held: f64,
    leapt: bool,
}

impl Track {
    /// Takes a report that came so many seconds after the last one, and tells
    /// where the phone most likely is, and where it is going.
    pub fn update(&mut self, fix: Fix, seconds: f64) -> (Coordinate, Option<f64>) {
        let accuracy = if fix.accuracy > 0.0 { fix.accuracy.max(3.0) } else { 15.0 };
        let going = |speed: f64, heading: f64| {
            let (east, north) = heading.to_radians().sin_cos();
            (speed * east, speed * north)
        };
        let reported = fix.speed.zip(fix.heading).map(|(speed, heading)| going(speed, heading));
        let new = State {
            at: fix.at,
            variance: accuracy * accuracy,
            going: reported.unwrap_or_default(),
            heading: fix.heading,
            held: 0.0,
            leapt: false,
        };
        let state = self.now.filter(|_| (0.0..=FORGET).contains(&seconds)).map_or(new, |mut state| {
            let stands = fix.speed.is_some_and(|speed| speed < STANDS);
            let unrest = if stands { 0.15 } else { 0.5 + 0.2 * fix.speed.unwrap_or(1.5) };
            state.going = if stands { (0.0, 0.0) } else { reported.unwrap_or(state.going) };
            let expected = moved(state.at, state.going, seconds);
            let variance = state.variance + unrest * unrest * seconds;
            let away = expected.metres_to(fix.at);
            if away > (LEAP * (variance + accuracy * accuracy).sqrt()).max(LEAST_LEAP) {
                // One is an error. A second one means that it is there.
                if state.leapt {
                    return new;
                }
                state.leapt = true;
            } else {
                let mut trust = variance / (variance + accuracy * accuracy);
                if stands && away < 2.0 * accuracy {
                    trust = trust.min(0.05);
                }
                state.at = expected.towards(fix.at, trust);
                state.variance = variance * (1.0 - trust);
                state.leapt = false;
                if !stands && reported.is_none() && seconds > 0.1 {
                    // What the guess was wrong by says how fast it really goes.
                    let more = away * trust * trust / (2.0 - trust) / seconds;
                    let (east, north) = going(more, expected.heading_to(fix.at));
                    let (east, north) = (state.going.0 + east, state.going.1 + north);
                    let most = fix.speed.map_or(1.0, |speed| (speed / east.hypot(north).max(0.01)).min(1.0));
                    state.going = (east * most, north * most);
                }
            }
            state.held = if fix.heading.is_some() { 0.0 } else { state.held + seconds };
            state.heading = fix.heading.or(state.heading.filter(|_| state.held <= HOLD));
            state
        });
        self.now = Some(state);
        (state.at, state.heading)
    }
}

fn moved(at: Coordinate, (east, north): (f64, f64), seconds: f64) -> Coordinate {
    at.moved(east.hypot(north) * seconds, east.atan2(north).to_degrees())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(east: f64, north: f64) -> Coordinate {
        Coordinate::new(north / 111_195.0, east / 111_195.0).unwrap()
    }

    /// Errors of a few metres that look random and are the same every time.
    fn error(step: u32) -> (f64, f64) {
        let step = f64::from(step);
        (5.0 * (step * 2.4).sin(), 5.0 * (step * 1.7).cos())
    }

    fn fix(at: Coordinate, speed: Option<f64>, heading: Option<f64>) -> Fix {
        Fix { at, accuracy: 6.0, speed, heading }
    }

    #[test]
    fn who_stands_still_stays_there() {
        let mut track = Track::default();
        let shown: Vec<_> = (0..60)
            .map(|step| {
                let (east, north) = error(step);
                track.update(fix(at(east, north), Some(0.0), None), 1.0).0
            })
            .collect();
        let longest = shown.windows(2).map(|two| two[0].metres_to(two[1])).fold(0.0, f64::max);
        assert!(longest < 0.7, "{longest} m in a second");
        assert!(shown[59].metres_to(at(0.0, 0.0)) < 5.0);
    }

    #[test]
    fn who_walks_goes_on_evenly_and_isnt_left_behind() {
        for knows in [true, false] {
            let mut track = Track::default();
            let shown: Vec<_> = (0..60)
                .map(|step| {
                    let (east, north) = error(step);
                    let real = f64::from(step) * 1.4;
                    let report = fix(at(east, real + north), knows.then_some(1.4), knows.then_some(0.0));
                    track.update(report, 1.0).0
                })
                .collect();
            let furthest = shown[20..].windows(2).map(|two| two[0].metres_to(two[1])).fold(0.0, f64::max);
            assert!(furthest < 2.6, "{furthest} m in a second");
            assert!(shown[59].metres_to(at(0.0, 59.0 * 1.4)) < 6.0);
            assert!(shown[20..].windows(2).all(|two| two[1].latitude() > two[0].latitude()), "never back");
        }
    }

    #[test]
    fn one_leap_is_an_error_and_two_are_none() {
        let mut track = Track::default();
        for _ in 0..5 {
            track.update(fix(at(0.0, 0.0), Some(0.0), None), 1.0);
        }
        assert!(track.update(fix(at(80.0, 0.0), Some(0.0), None), 1.0).0.metres_to(at(0.0, 0.0)) < 1.0);
        assert_eq!(track.update(fix(at(81.0, 0.0), Some(0.0), None), 1.0).0, at(81.0, 0.0));
        // After a tunnel, there is nothing to compare with.
        assert_eq!(track.update(fix(at(900.0, 0.0), None, None), 30.0).0, at(900.0, 0.0));
    }

    #[test]
    fn a_direction_outlives_a_short_stop() {
        let mut track = Track::default();
        track.update(fix(at(0.0, 0.0), Some(1.4), Some(90.0)), 1.0);
        assert_eq!(track.update(fix(at(0.0, 0.0), Some(0.0), None), 3.0).1, Some(90.0));
        assert_eq!(track.update(fix(at(0.0, 0.0), Some(0.0), None), 3.0).1, None);
    }
}
