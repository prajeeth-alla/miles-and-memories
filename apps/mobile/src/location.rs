//! Where the phone is, on the map. It is asked for on the map, followed only
//! while the map is on screen, and goes nowhere else: not to the server, not
//! to the database.

use std::cell::Cell;
use std::time::{Duration, Instant};

use mm_domain::{Coordinate, Fix, Track};
use mm_map_core::{Follow, Location, MapEngine, PointerAction};

use crate::LocationTrouble;
use crate::app::{Controller, with_controller};

/// Close enough to see the streets around.
const STREETS: f64 = 15.0;
/// Older than this, a position says little about now.
const STALE: Duration = Duration::from_secs(60);
/// A finger that moves less than this, in logical pixels, only touched. In a
/// holder on a bike, none lies still.
const SLOP: f32 = 16.0;
/// Someone who looked around while being guided is driving on by then.
const LOOK_AROUND: Duration = Duration::from_secs(8);
/// Positions this good, in metres, are all taken, because the track weighs them.
const GOOD: f64 = 30.0;

#[derive(Default)]
pub(crate) struct LocationState {
    /// The map stays on the phone's position until someone moves it.
    following: Cell<bool>,
    /// It has gone there since following began.
    arrived: Cell<bool>,
    /// Someone pressed the button, and wants to know why nothing happens.
    pressed: Cell<bool>,
    last: Cell<Option<(Location, Instant)>>,
    /// Where a finger came down.
    touched: Cell<Option<(f32, f32)>>,
    /// When someone last moved the map themselves.
    moved: Cell<Option<Instant>>,
    track: Cell<Track>,
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(target_os = "android"), allow(dead_code, reason = "only Android tells the location so far"))]
pub(crate) enum LocationNews {
    /// With the speed in metres a second, if it is known.
    At(Location, Option<f64>),
    Searching,
    /// Nobody was asked.
    NotAllowed,
    Denied,
    /// Turned off for the whole phone.
    Off,
}

#[cfg_attr(not(target_os = "android"), allow(dead_code, reason = "only Android tells the location so far"))]
pub(crate) fn arrived(news: LocationNews) {
    let _ = slint::invoke_from_event_loop(move || with_controller(|controller| controller.location_news(news)));
}

impl Controller {
    /// The button: ask if need be, and take the map there.
    pub(crate) fn locate(&self) {
        self.location.pressed.set(true);
        self.follow_location();
        self.ask_for_location(true);
        if let Some((location, _)) = self.location.last.get() {
            self.move_map_to(location);
        }
    }

    /// Asks if need be, and leaves the map where it is.
    pub(crate) fn ask_where_i_am(&self) {
        self.location.pressed.set(true);
        self.ask_for_location(true);
    }

    pub(crate) fn follow_location(&self) {
        self.location.following.set(true);
        self.location.arrived.set(false);
        self.follow_from_afar();
        self.with_ui(|ui| ui.set_following(true));
    }

    /// Whether the map moves with this finger. Following ends only when it does.
    pub(crate) fn finger(&self, action: PointerAction, x: f32, y: f32) -> bool {
        let state = &self.location;
        if action == PointerAction::Down {
            state.touched.set(Some((x, y)));
        }
        if action != PointerAction::Move {
            return true;
        }
        if state.following.get() {
            if state.touched.get().is_some_and(|(from_x, from_y)| (x - from_x).hypot(y - from_y) < SLOP) {
                return false;
            }
            self.stop_following();
        }
        state.moved.set(Some(Instant::now()));
        true
    }

    /// Two fingers zoom around the position while the map follows it.
    pub(crate) fn fingers(&self) {
        if !self.location.following.get() {
            self.location.moved.set(Some(Instant::now()));
        }
    }

    pub(crate) fn stop_following(&self) {
        if self.location.following.replace(false) {
            self.with_ui(|ui| ui.set_following(false));
            self.with_map(MapEngine::stop_following);
        }
    }

    /// Whether the map's first opening asks. After that only the button does.
    /// The mark is a file, because a backup must not take it to a new phone.
    pub(crate) fn first_question(&self) -> bool {
        let mark = self.data_directory.join("location-asked");
        cfg!(target_os = "android") && !mark.exists() && std::fs::write(mark, []).is_ok()
    }

    pub(crate) fn ask_for_location(&self, ask: bool) {
        #[cfg(target_os = "android")]
        crate::android::follow_location(ask);
        #[cfg(not(target_os = "android"))]
        let _ = ask;
    }

    pub(crate) fn rest_location(&self) {
        #[cfg(target_os = "android")]
        crate::android::stop_location();
        self.with_ui(|ui| ui.set_locating(false));
    }

    pub(crate) fn open_location_settings(&self) {
        self.with_ui(|ui| {
            #[cfg(target_os = "android")]
            crate::android::open_location_settings(ui.get_location_trouble() == LocationTrouble::Denied);
            ui.set_location_trouble(LocationTrouble::None);
        });
    }

    fn location_news(&self, news: LocationNews) {
        match news {
            LocationNews::At(new, speed) => {
                let now = Instant::now();
                let last = self.location.last.get().map(|(last, at)| (last, now.saturating_duration_since(at)));
                if !is_better(new, last) {
                    return;
                }
                let seconds = last.map_or(f64::MAX, |(_, age)| age.as_secs_f64());
                let mut track = self.location.track.get();
                let fix = Fix { at: new.at, accuracy: new.accuracy, speed, heading: new.heading };
                let (at, heading) = track.update(fix, seconds);
                self.location.track.set(track);
                let new = Location { at, heading, ..new };
                self.location.last.set(Some((new, now)));
                self.location.pressed.set(false);
                self.with_ui(|ui| ui.set_locating(false));
                if self.is_guiding() {
                    self.guide_to(new, speed);
                } else {
                    self.with_map(|map| map.show_location(Some(new)));
                }
                self.here_is_known();
                let looks_around = self.location.moved.get().is_some_and(|at| at.elapsed() < LOOK_AROUND);
                if self.is_guiding() && !self.location.following.get() && !looks_around {
                    self.follow_location();
                }
                if self.location.following.get() {
                    self.move_map_to(new);
                }
            }
            LocationNews::Searching => {
                if self.location.last.get().is_some_and(|(_, at)| at.elapsed() > STALE) {
                    self.lose_location();
                }
                let known = self.location.last.get().is_some();
                self.with_ui(|ui| ui.set_locating(!known));
            }
            LocationNews::NotAllowed | LocationNews::Denied | LocationNews::Off => {
                self.lose_location();
                self.stop_following();
                let trouble = match news {
                    LocationNews::Denied => LocationTrouble::Denied,
                    LocationNews::Off => LocationTrouble::Off,
                    _ => return,
                };
                if self.location.pressed.replace(false) {
                    self.with_ui(|ui| ui.set_location_trouble(trouble));
                }
            }
        }
    }

    pub(crate) fn last_known(&self) -> Option<Location> {
        self.location.last.get().map(|(location, _)| location)
    }

    pub(crate) fn last_location(&self) -> Option<Coordinate> {
        self.location.last.get().map(|(location, _)| location.at)
    }

    fn lose_location(&self) {
        self.location.last.set(None);
        self.guided_lost();
        self.with_ui(|ui| ui.set_locating(false));
        self.with_map(|map| map.show_location(None));
    }

    fn move_map_to(&self, location: Location) {
        if self.is_guiding() {
            return self.follow_guided();
        }
        let near = self.view().is_some_and(|(_, zoom)| zoom >= STREETS - 1.0);
        let first = !self.location.arrived.replace(true);
        self.with_map(|map| {
            if first && !near {
                map.fly_to(location.at, STREETS);
            } else {
                map.follow(Follow { bearing: None, zoom: None, pitch: 0.0, looks_ahead: false });
            }
        });
    }
}

/// GPS and the network both report. A rough position doesn't replace a good
/// one, unless the good one is old.
fn is_better(new: Location, last: Option<(Location, Duration)>) -> bool {
    let reach = |location: Location| if location.accuracy > 0.0 { location.accuracy } else { f64::MAX };
    last.is_none_or(|(last, age)| age > Duration::from_secs(10) || reach(new) <= (reach(last) * 1.5).max(GOOD))
}

/// What the system reports, if it is a position on Earth.
#[cfg_attr(not(target_os = "android"), allow(dead_code, reason = "only Android tells the location so far"))]
pub(crate) fn location(latitude: f64, longitude: f64, accuracy: f32, direction: f32) -> Option<Location> {
    let at = Coordinate::new(latitude, longitude).ok()?;
    let heading = direction.is_finite().then(|| f64::from(direction));
    Some(Location { at, accuracy: if accuracy.is_finite() { accuracy.max(0.0).into() } else { 0.0 }, heading })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rough_position_waits_until_the_good_one_is_old() {
        let (gps, network) =
            (location(15.5, 73.8, 5.0, f32::NAN).unwrap(), location(15.51, 73.81, 900.0, f32::NAN).unwrap());
        let unknown = location(15.5, 73.8, 0.0, f32::NAN).unwrap();
        assert!(is_better(network, None));
        assert!(is_better(gps, Some((network, Duration::ZERO))));
        assert!(!is_better(network, Some((gps, Duration::from_secs(2)))));
        assert!(!is_better(unknown, Some((gps, Duration::from_secs(2)))));
        assert!(is_better(network, Some((gps, Duration::from_secs(11)))));
        // Between houses the GPS gets worse, and is still the GPS.
        let worse = location(15.5, 73.8, 22.0, f32::NAN).unwrap();
        assert!(is_better(worse, Some((gps, Duration::from_secs(1)))));
        assert!(is_better(location(15.5, 73.8, 7.0, f32::NAN).unwrap(), Some((gps, Duration::from_secs(2)))));
    }

    #[test]
    fn nonsense_is_no_position() {
        assert_eq!(location(f64::NAN, 0.0, 5.0, f32::NAN), None);
        assert_eq!(location(91.0, 0.0, 5.0, f32::NAN), None);
        assert_eq!(location(1.0, 1.0, f32::NAN, f32::NAN).unwrap().accuracy, 0.0);
    }
}
