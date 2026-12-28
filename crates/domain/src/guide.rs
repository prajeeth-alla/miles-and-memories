//! Follows someone along a route: where on it they are, what comes next, and
//! when to say so. It does no I/O and knows no clock.

use crate::{Coordinate, Route, Step, TravelMode};

/// This close to the end is there.
const ARRIVED: f64 = 25.0;
/// So far behind the last position it still looks, because positions jump.
const BACK: f64 = 60.0;
/// And so far ahead, before it looks along the whole route.
const AHEAD: f64 = 600.0;
/// A step that follows so soon is told together with the one before.
const SOON: f64 = 70.0;
/// So many positions in a row have to be away from the route.
const STRAYS: u32 = 3;
/// Someone goes back only after so many metres. Less is the phone's error.
const SLACK: f64 = 10.0;
/// So far ahead the direction of the route is taken.
const LOOK: f64 = 15.0;
/// So close to the route, who walks is on it.
const NEAR: f64 = 10.0;

pub struct Guide {
    route: Route,
    mode: TravelMode,
    /// How far along each point of the line is.
    along: Vec<f64>,
    /// How far along each step is.
    steps: Vec<f64>,
    at: f64,
    /// How far along they are shown.
    shown: f64,
    /// The step that is ahead.
    next: usize,
    said: Said,
    strays: u32,
    started: bool,
    arrived: bool,
}

/// What was said of the step ahead.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Said {
    Nothing,
    Early,
    Now,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Say {
    /// For so many metres there is nothing to do.
    Continue(f64),
    /// The step with this number is so many metres ahead.
    Ahead {
        metres: f64,
        step: usize,
    },
    /// Now, and maybe another one right after.
    Now {
        step: usize,
        then: Option<usize>,
    },
    Arrived,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    /// Where to show them: on the route, or where they are if that is elsewhere.
    pub on_route: Coordinate,
    /// Where the route leads from there, in degrees from north.
    pub heading: f64,
    pub next: usize,
    pub metres_to_next: f64,
    pub metres_left: f64,
    pub seconds_left: f64,
    /// Away from the route for several positions: it is time for another.
    pub strayed: bool,
    pub arrived: bool,
    pub say: Option<Say>,
}

impl Guide {
    /// Nothing, if the route has no line or no steps.
    #[must_use]
    pub fn new(route: Route, mode: TravelMode) -> Option<Self> {
        if route.line.len() < 2 || route.steps.len() < 2 {
            return None;
        }
        let mut length = 0.0;
        let mut along = vec![0.0];
        for ends in route.line.windows(2) {
            length += ends[0].metres_to(ends[1]);
            along.push(length);
        }
        // The service measures a little differently.
        let sum: f64 = route.steps.iter().map(|step| step.metres).sum();
        let scale = if sum > 0.0 { length / sum } else { 1.0 };
        let mut passed = 0.0;
        let mut steps: Vec<f64> = route
            .steps
            .iter()
            .map(|step| {
                let at = passed;
                passed += step.metres * scale;
                at
            })
            .collect();
        if let Some(last) = steps.last_mut() {
            *last = length;
        }
        Some(Self {
            route,
            mode,
            along,
            steps,
            at: 0.0,
            shown: 0.0,
            next: 1,
            said: Said::Nothing,
            strays: 0,
            started: false,
            arrived: false,
        })
    }

    #[must_use]
    pub fn steps(&self) -> &[Step] {
        &self.route.steps
    }

    /// The route from its start to where they are shown on it.
    #[must_use]
    pub fn passed(&self) -> Vec<Coordinate> {
        if self.shown <= 0.0 {
            return Vec::new();
        }
        let whole = self.along.partition_point(|along| *along < self.shown);
        self.route.line[..whole].iter().copied().chain([self.place(self.shown)]).collect()
    }

    /// Takes a new position. `speed` is in metres a second, if it is known.
    pub fn update(&mut self, at: Coordinate, accuracy: f64, speed: Option<f64>) -> Progress {
        let reach = (accuracy * 1.5).clamp(30.0, 100.0);
        let near = self.closest(at, self.at - BACK, self.at + AHEAD);
        let found = near.filter(|(away, _)| *away <= reach).or_else(|| {
            // Someone took a shortcut, or came back to the route.
            self.closest(at, 0.0, f64::MAX).filter(|(away, _)| *away <= reach)
        });
        if let Some((_, along)) = found {
            self.strays = 0;
            let back = self.at - along;
            self.at = if back > 0.0 && back <= BACK { self.at.min(along + SLACK) } else { along };
        } else {
            self.strays += 1;
        }
        let length = self.length();
        self.arrived |= found.is_some() && length - self.at <= ARRIVED;

        // The end is no step to pass.
        let last = self.steps.len() - 1;
        let next = self.steps.iter().position(|step| *step > self.at + 8.0).unwrap_or(last).max(1);
        let turned = next != self.next;
        if turned {
            self.next = next;
            self.said = Said::Nothing;
        }
        let to_next = (self.steps[self.next] - self.at).max(0.0);
        let begins = found.is_some() && !std::mem::replace(&mut self.started, true);
        let say = if found.is_some() { self.say(to_next, speed, turned || begins) } else { None };
        let (on_route, heading) = match found {
            Some((away, _)) => self.shown(at, away, reach, speed),
            None => (at, self.point(self.at).1),
        };
        Progress {
            on_route,
            heading,
            next: self.next,
            metres_to_next: to_next,
            metres_left: length - self.at,
            seconds_left: self.seconds_left(to_next),
            strayed: self.strays >= STRAYS,
            arrived: self.arrived,
            say,
        }
    }

    fn say(&mut self, to_next: f64, speed: Option<f64>, new: bool) -> Option<Say> {
        if self.arrived {
            let before = std::mem::replace(&mut self.said, Said::Now);
            return (before != Said::Now).then_some(Say::Arrived);
        }
        let usual = match self.mode {
            TravelMode::Drive | TravelMode::Motorbike => 11.0,
            TravelMode::Cycle => 5.0,
            TravelMode::Walk => 1.4,
        };
        // Waiting at a light must not make it late.
        let speed = speed.filter(|speed| speed.is_finite()).unwrap_or(usual).max(usual * 0.6);
        let now = (speed * 5.0).clamp(15.0, 160.0);
        let early = (speed * 25.0).clamp(50.0, 900.0);
        let is_end = self.next + 1 == self.steps.len();
        if to_next <= now && self.said < Said::Now && !is_end {
            self.said = Said::Now;
            let then = self.next + 1;
            let soon = then + 1 < self.steps.len() && self.steps[then] - self.steps[self.next] <= SOON;
            return Some(Say::Now { step: self.next, then: soon.then_some(then) });
        }
        if to_next <= early && self.said < Said::Early {
            self.said = Said::Early;
            return Some(Say::Ahead { metres: to_next, step: self.next });
        }
        (new && to_next > early).then_some(Say::Continue(to_next))
    }

    fn length(&self) -> f64 {
        self.along.last().copied().unwrap_or(0.0)
    }

    fn seconds_left(&self, to_next: f64) -> f64 {
        let steps = &self.route.steps;
        let now = &steps[self.next - 1];
        let stretch = self.steps[self.next] - self.steps[self.next - 1];
        let share = if stretch > 0.0 { (to_next / stretch).min(1.0) } else { 0.0 };
        now.seconds * share + steps[self.next..].iter().map(|step| step.seconds).sum::<f64>()
    }

    /// The nearest point of the line between two distances: how far away it is,
    /// and how far along.
    fn closest(&self, at: Coordinate, from: f64, to: f64) -> Option<(f64, f64)> {
        let first = self.along.partition_point(|along| *along < from).saturating_sub(1);
        let mut best: Option<(f64, f64)> = None;
        for (index, ends) in self.route.line.windows(2).enumerate().skip(first) {
            if self.along[index] > to {
                break;
            }
            let share = share_of(at, ends[0], ends[1]);
            let away = at.metres_to(ends[0].towards(ends[1], share));
            if best.is_none_or(|(least, _)| away < least) {
                let stretch = self.along[index + 1] - self.along[index];
                best = Some((away, self.along[index] + stretch * share));
            }
        }
        best
    }

    fn point(&self, along: f64) -> (Coordinate, f64) {
        let here = self.place(along);
        // Some way ahead, so that a bend turns the map little by little.
        let target = self.place((along + LOOK).min(self.length()));
        if here.metres_to(target) > 1.0 {
            return (here, here.heading_to(target));
        }
        let end = self.route.line.len() - 1;
        (here, self.place((self.length() - LOOK).max(0.0)).heading_to(self.route.line[end]))
    }

    fn place(&self, along: f64) -> Coordinate {
        let last = self.route.line.len() - 2;
        let index = self.along.partition_point(|start| *start <= along).saturating_sub(1).min(last);
        let stretch = self.along[index + 1] - self.along[index];
        let share = if stretch > 0.0 { (along - self.along[index]) / stretch } else { 0.0 };
        self.route.line[index].towards(self.route.line[index + 1], share)
    }

    /// Where to show someone. The map takes a second to get there, so who
    /// drives is shown where they will be by then.
    fn shown(&mut self, at: Coordinate, away: f64, reach: f64, speed: Option<f64>) -> (Coordinate, f64) {
        if self.mode != TravelMode::Walk {
            // Nothing at a walking pace, which phones report of someone who stands.
            let speed = speed.filter(|speed| speed.is_finite()).unwrap_or(0.0).min(40.0);
            let ahead = speed * ((speed - 2.0) / 3.0).clamp(0.0, 1.0);
            self.shown = (self.at + ahead).min(self.length());
            return self.point(self.shown);
        }
        self.shown = self.at;
        let (on_route, heading) = self.point(self.at);
        // Someone on foot may be in a yard or a park. The further from the
        // route, the more they are where the phone says.
        (on_route.towards(at, (away - NEAR) / (reach - NEAR)), heading)
    }
}

/// How far east and north `b` is of `a`, in degrees of latitude.
fn offset(a: Coordinate, b: Coordinate) -> (f64, f64) {
    let east = (b.longitude() - a.longitude() + 180.0).rem_euclid(360.0) - 180.0;
    (east * a.latitude().to_radians().cos(), b.latitude() - a.latitude())
}

fn share_of(at: Coordinate, a: Coordinate, b: Coordinate) -> f64 {
    let ((x, y), (px, py)) = (offset(a, b), offset(a, at));
    let square = x * x + y * y;
    if square > 0.0 { ((px * x + py * y) / square).clamp(0.0, 1.0) } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Turn;

    fn at(metres_east: f64, metres_north: f64) -> Coordinate {
        Coordinate::new(metres_north / 111_195.0, metres_east / 111_195.0).unwrap()
    }

    /// 1 km north, 50 m east, and 1 km north again.
    fn route() -> Route {
        let step = |turn, metres: f64| Step { turn, road: String::new(), metres, seconds: metres / 10.0 };
        Route {
            metres: 2050.0,
            seconds: 205.0,
            line: vec![at(0.0, 0.0), at(0.0, 1000.0), at(50.0, 1000.0), at(50.0, 2000.0)],
            steps: vec![
                step(Turn::Depart, 1000.0),
                step(Turn::Right, 50.0),
                step(Turn::Left, 1000.0),
                step(Turn::Arrive, 0.0),
            ],
        }
    }

    #[test]
    fn every_step_is_told_early_and_in_time_and_once() {
        let mut guide = Guide::new(route(), TravelMode::Drive).unwrap();
        let mut said = Vec::new();
        for north in (0..=1000).step_by(10) {
            said.extend(guide.update(at(3.0, north.into()), 5.0, Some(10.0)).say);
        }
        for east in (10..=50).step_by(10) {
            said.extend(guide.update(at(east.into(), 1000.0), 5.0, Some(10.0)).say);
        }
        for north in (1010..=2000).step_by(10) {
            said.extend(guide.update(at(48.0, north.into()), 5.0, Some(10.0)).say);
        }
        let short: Vec<_> = said
            .iter()
            .map(|say| match say {
                Say::Continue(metres) => format!("continue {metres:.0}"),
                Say::Ahead { metres, step } => format!("{step} in {metres:.0}"),
                Say::Now { step, then } => format!("{step} now, then {then:?}"),
                Say::Arrived => "arrived".into(),
            })
            .collect();
        assert_eq!(
            short,
            [
                "continue 1000",
                "1 in 240",
                "1 now, then Some(2)",
                "2 now, then None",
                "continue 1000",
                "3 in 240",
                "arrived"
            ]
        );
    }

    #[test]
    fn it_knows_what_is_left_and_where_the_road_leads() {
        let mut guide = Guide::new(route(), TravelMode::Drive).unwrap();
        let progress = guide.update(at(4.0, 500.0), 5.0, None);
        assert!((progress.metres_left - 1550.0).abs() < 2.0 && (progress.seconds_left - 155.0).abs() < 1.0);
        assert!((progress.metres_to_next - 500.0).abs() < 1.0 && progress.next == 1);
        assert!(progress.heading.abs() < 0.5 && progress.on_route.metres_to(at(0.0, 500.0)) < 1.0);
        let progress = guide.update(at(20.0, 1001.0), 5.0, None);
        assert!((progress.heading - 90.0).abs() < 0.5 && progress.next == 2);
    }

    #[test]
    fn one_bad_position_is_no_wrong_turn_but_three_are() {
        let mut guide = Guide::new(route(), TravelMode::Drive).unwrap();
        guide.update(at(0.0, 300.0), 5.0, None);
        assert!(!guide.update(at(200.0, 320.0), 5.0, None).strayed);
        assert!(!guide.update(at(0.0, 340.0), 5.0, None).strayed);
        let strayed: Vec<_> =
            (0..3).map(|step| guide.update(at(-200.0 - f64::from(step), 340.0), 5.0, None).strayed).collect();
        assert_eq!(strayed, [false, false, true]);
        // Back on it, far ahead.
        let progress = guide.update(at(50.0, 1900.0), 5.0, None);
        assert!(!progress.strayed && (progress.metres_left - 100.0).abs() < 2.0);
        // Rough positions reach further.
        assert_eq!(guide.update(at(130.0, 1900.0), 60.0, None).on_route, guide.point(guide.at).0);
    }

    #[test]
    fn a_small_step_back_is_none() {
        let mut guide = Guide::new(route(), TravelMode::Walk).unwrap();
        let mut left = |north: f64| guide.update(at(2.0, north), 5.0, Some(1.0)).metres_left;
        let first = left(500.0);
        assert_eq!(left(494.0), first);
        assert!((left(480.0) - first - 10.0).abs() < 0.5, "it follows who really goes back");
        assert!((left(510.0) - first + 10.0).abs() < 0.5);
    }

    #[test]
    fn who_walks_beside_the_route_is_shown_there_without_a_leap() {
        let mut guide = Guide::new(route(), TravelMode::Walk).unwrap();
        let mut last = guide.update(at(0.0, 500.0), 5.0, Some(1.0)).on_route;
        for east in 1..=40 {
            let real = at(f64::from(-east), 500.0);
            let shown = guide.update(real, 5.0, Some(1.0)).on_route;
            assert!(shown.metres_to(last) < 3.0, "{east}: {}", shown.metres_to(last));
            assert!(east != 5 || shown.metres_to(at(0.0, 500.0)) < 0.1);
            assert!(east < 30 || shown.metres_to(real) < 0.1);
            last = shown;
        }
    }

    #[test]
    fn who_drives_is_shown_where_they_will_be() {
        let mut guide = Guide::new(route(), TravelMode::Drive).unwrap();
        let mut shown = |north: f64, speed| guide.update(at(0.0, north), 5.0, Some(speed)).on_route;
        assert!(shown(100.0, 14.0).metres_to(at(0.0, 114.0)) < 0.5);
        assert!(shown(114.0, 0.0).metres_to(at(0.0, 114.0)) < 0.5);
        let mut guide = Guide::new(route(), TravelMode::Walk).unwrap();
        assert!(guide.update(at(0.0, 100.0), 5.0, Some(3.0)).on_route.metres_to(at(0.0, 100.0)) < 0.5);
    }

    #[test]
    fn the_way_behind_ends_where_they_are_shown() {
        let mut guide = Guide::new(route(), TravelMode::Drive).unwrap();
        assert!(guide.passed().is_empty());
        let shown = guide.update(at(3.0, 500.0), 5.0, Some(14.0)).on_route;
        assert_eq!(guide.passed(), [at(0.0, 0.0), shown]);
        let shown = guide.update(at(50.0, 1200.0), 5.0, None).on_route;
        assert_eq!(guide.passed(), [at(0.0, 0.0), at(0.0, 1000.0), at(50.0, 1000.0), shown]);
        // Away from the route it stays as it was.
        guide.update(at(900.0, 1200.0), 5.0, None);
        assert_eq!(guide.passed().last(), Some(&shown));
        guide.update(at(50.0, 2000.0), 5.0, None);
        assert_eq!(guide.passed(), route().line);
    }

    #[test]
    fn a_corner_turns_the_map_little_by_little() {
        let mut guide = Guide::new(route(), TravelMode::Cycle).unwrap();
        let headings: Vec<_> =
            (980..=1000).map(|north| guide.update(at(0.0, north.into()), 5.0, None).heading).collect();
        assert!(headings.windows(2).all(|two| two[1] - two[0] > -0.5 && two[1] - two[0] < 46.0), "{headings:?}");
        assert!(headings[0].abs() < 1.0 && (headings[20] - 90.0).abs() < 1.0);
    }

    #[test]
    fn a_route_without_steps_cant_guide() {
        assert!(Guide::new(Route { steps: Vec::new(), ..route() }, TravelMode::Walk).is_none());
        assert!(Guide::new(Route { line: vec![at(0.0, 0.0)], ..route() }, TravelMode::Walk).is_none());
    }
}
