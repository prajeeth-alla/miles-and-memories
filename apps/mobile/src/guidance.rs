//! Guides someone along a route: the map moves with them, and the phone says
//! what to do. Positions stay on the phone. Only when someone left the route
//! is the service asked for another, as it was for the first.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::time::{Duration, Instant};

use mm_domain::{Coordinate, Guide, Progress, Route, Say, Step, Turn};
use mm_geo_client::{GeoClientError, TravelMode as Mode};
use mm_map_core::{Follow, Location, Passed};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::app::{Controller, Failure, on, with_controller};
use crate::explore::{distance_text, drawn, time_text};
use crate::{App, Explore, Guiding, Panel, StepItem, Strings, TurnKind, VoiceItem};

// Of this phone only, so they are in no backup.
const VOICE: &str = "phone.voice";
const MUTED: &str = "phone.muted";
/// Between two questions for a new way.
const PATIENCE: Duration = Duration::from_secs(12);
/// Close enough to read the next crossing.
const STREET: f64 = 16.8;
const TILT: f64 = 50.0;

#[derive(Default)]
pub(crate) struct GuidanceState {
    guide: RefCell<Option<Guide>>,
    /// What was gone of the routes before this one.
    behind: RefCell<Vec<Vec<Coordinate>>>,
    mode: Cell<Mode>,
    to: Cell<Option<Coordinate>>,
    /// Someone pressed "Start", and it begins with the route from here.
    wanted: Cell<bool>,
    /// Where the arrow points.
    shown: Cell<Option<f64>>,
    /// The map has gone there since following began.
    close: Cell<bool>,
    north_up: Cell<bool>,
    asked: Cell<Option<Instant>>,
    asking: Cell<bool>,
    /// Counts the ways, so that an answer for one that is over is dropped.
    number: Cell<u64>,
    muted: Cell<bool>,
    voice: RefCell<String>,
    /// The map turns with the phone.
    compass: Cell<bool>,
    /// What is up on the map.
    bearing: Cell<f64>,
}

pub(crate) fn connect(ui: &App, controller: &std::rc::Rc<Controller>) {
    let guiding = ui.global::<Guiding>();
    guiding.on_start(on!(controller, c, || c.want_guidance()));
    guiding.on_start_there(on!(controller, c, || {
        c.guidance.wanted.set(true);
        c.directions();
        if c.last_known().is_none() {
            c.ask_where_i_am();
        }
    }));
    guiding.on_stop(on!(controller, c, || c.end_guidance()));
    guiding.on_set_muted(on!(controller, c, |muted| c.report(c.set_muted(muted))));
    guiding.on_open_voices(on!(controller, c, || {
        c.with_ui(|ui| ui.global::<Guiding>().set_choosing_voice(true));
        #[cfg(target_os = "android")]
        crate::android::load_voices();
    }));
    guiding.on_pick_voice(on!(controller, c, |name| c.report(c.pick_voice(name.as_str()))));
    guiding.on_open_voice_settings(|| {
        #[cfg(target_os = "android")]
        crate::android::open_voice_settings();
    });
    guiding.on_turn_map(on!(controller, c, || c.compass_pressed()));

    let state = &controller.guidance;
    let kept = |name| controller.storage.setting(name).ok().flatten().unwrap_or_default();
    state.muted.set(kept(MUTED) == "yes");
    state.voice.replace(kept(VOICE));
    guiding.set_muted(state.muted.get());
    guiding.set_voice(state.voice.borrow().as_str().into());
    guiding.set_has_voices(cfg!(target_os = "android"));
}

impl Controller {
    pub(crate) fn is_guiding(&self) -> bool {
        self.guidance.guide.borrow().is_some()
    }

    // MARK: Beginning and end

    /// From where the phone is, whatever the start was.
    fn want_guidance(&self) {
        self.guidance.wanted.set(true);
        self.start_from_here();
    }

    pub(crate) fn guidance_is_off(&self) {
        self.guidance.wanted.set(false);
    }

    /// A route is on the map. Begins if someone waits for it.
    pub(crate) fn route_is_there(&self, route: &Route, to: Coordinate, mode: Mode) {
        self.with_ui(|ui| {
            let strings = ui.global::<Strings>();
            let items: Vec<_> = route.steps.iter().map(|step| step_item(step, &strings)).collect();
            ui.global::<Guiding>().set_steps(ModelRc::new(VecModel::from(items)));
        });
        if self.guidance.wanted.replace(false) {
            self.begin(route.clone(), to, mode);
        }
    }

    fn begin(&self, route: Route, to: Coordinate, mode: Mode) {
        let Some(guide) = Guide::new(route, mode) else {
            self.with_ui(|ui| self.problem(&ui.global::<Strings>().invoke_no_steps()));
            return;
        };
        let state = &self.guidance;
        state.guide.replace(Some(guide));
        state.behind.take();
        state.mode.set(mode);
        state.to.set(Some(to));
        state.shown.set(None);
        state.north_up.set(false);
        state.asked.set(None);
        state.asking.set(false);
        state.number.set(state.number.get() + 1);
        self.leave_compass();
        #[cfg(target_os = "android")]
        crate::android::guide(true);
        self.with_ui(|ui| {
            let guiding = ui.global::<Guiding>();
            guiding.set_arrived(false);
            guiding.set_seeking(false);
            guiding.set_trouble(false);
            guiding.set_north_up(false);
            guiding.set_destination(ui.global::<Explore>().get_end());
        });
        self.follow_location();
        self.show_panel(Panel::Guide);
        if let Some(location) = self.last_known() {
            self.guide_to(location, None);
        }
    }

    /// Goes back to the route, which can be started again.
    pub(crate) fn end_guidance(&self) {
        self.guidance.guide.take();
        self.guidance.number.set(self.guidance.number.get() + 1);
        self.guidance.shown.set(None);
        #[cfg(target_os = "android")]
        {
            crate::android::hush();
            crate::android::guide(false);
        }
        self.stop_following();
        let arrived = self.ui.upgrade().is_some_and(|ui| ui.global::<Guiding>().get_arrived());
        if let Some(location) = self.last_known() {
            self.with_map(|map| map.show_location(Some(location)));
        }
        if arrived {
            // The way is behind, so there is none to show.
            self.close_all_finds();
            self.locate();
            self.with_map(|map| map.turn_to(0.0));
        } else {
            self.show_panel(Panel::Route);
            self.update_route();
        }
    }

    // MARK: On the way

    /// Takes a position while guiding, and shows it on the way.
    pub(crate) fn guide_to(&self, location: Location, speed: Option<f64>) {
        let update = self.guidance.guide.borrow_mut().as_mut().map(|guide| {
            let progress = guide.update(location.at, location.accuracy, speed);
            (words_of(guide, &progress), guide.passed(), progress)
        });
        let Some((words, passed, progress)) = update else { return };
        let before = self.guidance.shown.get();
        let heading =
            if progress.strayed { location.heading.or(before).unwrap_or(progress.heading) } else { progress.heading };
        self.guidance.shown.set(Some(heading));
        let shown = Location { at: progress.on_route, heading: Some(heading), ..location };
        // Who walks beside it, or left it, has no line to their feet.
        let on_route = passed.last().is_some_and(|end| end.metres_to(progress.on_route) < 2.0);
        let mut lines = self.guidance.behind.borrow().clone();
        lines.push(passed);
        self.with_map(|map| {
            map.show_passed(Passed { lines, on_route });
            map.show_location(Some(shown));
        });
        self.with_ui(|ui| {
            let strings = ui.global::<Strings>();
            let guiding = ui.global::<Guiding>();
            guiding.set_turn(turn_kind(words.next.turn));
            guiding.set_distance(distance_text(progress.metres_to_next, &strings));
            guiding.set_instruction(instruction(&words.next, &strings));
            guiding.set_has_then(words.then.is_some() && progress.metres_to_next < 1_000.0);
            guiding.set_then(words.then.as_ref().map_or(TurnKind::Straight, |then| turn_kind(then.turn)));
            guiding.set_distance_left(distance_text(progress.metres_left, &strings));
            guiding.set_time_left(time_text(progress.seconds_left, &strings));
            guiding.set_arrival(arrival(progress.seconds_left, &strings));
            guiding.set_lost(false);
            if let Some(text) = spoken(&words, &strings) {
                self.speak(&text);
            }
        });
        if progress.arrived {
            self.arrive();
        } else if progress.strayed {
            self.seek_another_way(location.at);
        }
    }

    /// The banner stays until someone has seen it. Nothing more is asked of
    /// the phone.
    fn arrive(&self) {
        self.guidance.guide.take();
        #[cfg(target_os = "android")]
        crate::android::guide(false);
        self.with_ui(|ui| ui.global::<Guiding>().set_arrived(true));
    }

    pub(crate) fn follow_guided(&self) {
        let Some(heading) = self.guidance.shown.get() else { return };
        let north_up = self.guidance.north_up.get();
        let first = !self.guidance.close.replace(true);
        self.with_map(|map| {
            map.follow(Follow {
                bearing: Some(if north_up { 0.0 } else { heading }),
                zoom: first.then_some(STREET),
                pitch: if north_up { 0.0 } else { TILT },
                looks_ahead: true,
            });
        });
    }

    /// The next move of the map goes close again.
    pub(crate) fn follow_from_afar(&self) {
        self.guidance.close.set(false);
    }

    pub(crate) fn guided_lost(&self) {
        self.with_ui(|ui| ui.global::<Guiding>().set_lost(true));
    }

    fn seek_another_way(&self, from: Coordinate) {
        let state = &self.guidance;
        let waits = state.asked.get().is_some_and(|asked| asked.elapsed() < PATIENCE);
        let Some(to) = state.to.get().filter(|_| !waits && !state.asking.get()) else { return };
        if self.ui.upgrade().is_some_and(|ui| ui.get_offline()) {
            self.with_ui(|ui| ui.global::<Guiding>().set_trouble(true));
            return;
        }
        state.asked.set(Some(Instant::now()));
        state.asking.set(true);
        self.with_ui(|ui| ui.global::<Guiding>().set_seeking(true));
        let (mode, number) = (state.mode.get(), state.number.get());
        let client = Arc::clone(self.geo_client());
        std::thread::spawn(move || {
            let answer = client.route(mode, from, to, true);
            let _ = slint::invoke_from_event_loop(move || {
                with_controller(|controller| {
                    if controller.guidance.number.get() == number {
                        controller.other_way(answer, (from, to));
                    }
                });
            });
        });
    }

    fn other_way(&self, answer: Result<Route, GeoClientError>, ends: (Coordinate, Coordinate)) {
        self.guidance.asking.set(false);
        let guide = match answer {
            Ok(route) => {
                self.with_map(|map| map.show_route(drawn(&route, ends)));
                Guide::new(route, self.guidance.mode.get())
            }
            Err(error) => {
                tracing::warn!(%error, "no other way");
                None
            }
        };
        self.with_ui(|ui| {
            ui.global::<Guiding>().set_seeking(false);
            ui.global::<Guiding>().set_trouble(guide.is_none());
        });
        // Without another way the old one still guides whoever comes back to it.
        if let Some(guide) = guide {
            let before = self.guidance.guide.replace(Some(guide));
            self.guidance.behind.borrow_mut().extend(before.map(|before| before.passed()));
            if let Some(location) = self.last_known() {
                self.guide_to(location, None);
            }
        }
    }

    // MARK: Voice

    fn speak(&self, text: &str) {
        if self.guidance.muted.get() {
            return;
        }
        #[cfg(target_os = "android")]
        crate::android::say(text, &self.guidance.voice.borrow());
        #[cfg(not(target_os = "android"))]
        tracing::info!(text, "would be said");
    }

    fn set_muted(&self, muted: bool) -> Result<(), Failure> {
        self.guidance.muted.set(muted);
        self.with_ui(|ui| ui.global::<Guiding>().set_muted(muted));
        #[cfg(target_os = "android")]
        if muted {
            crate::android::hush();
        }
        self.storage.set_setting(MUTED, if muted { "yes" } else { "no" })?;
        Ok(())
    }

    /// Keeps it, and lets it be heard, also while directions are muted.
    fn pick_voice(&self, name: &str) -> Result<(), Failure> {
        self.guidance.voice.replace(name.into());
        self.with_ui(|ui| {
            ui.global::<Guiding>().set_voice(name.into());
            #[cfg(target_os = "android")]
            crate::android::say(&ui.global::<Strings>().invoke_voice_sample(), name);
        });
        self.storage.set_setting(VOICE, name)?;
        Ok(())
    }

    /// A line for each voice, as Speaker.java writes them.
    #[cfg_attr(not(target_os = "android"), allow(dead_code, reason = "only Android has voices so far"))]
    pub(crate) fn voices_ready(&self, lines: &str) {
        self.with_ui(|ui| {
            let strings = ui.global::<Strings>();
            let items: Vec<_> = voices(lines)
                .into_iter()
                .map(|(name, country, number, online)| VoiceItem {
                    name: name.into(),
                    title: strings.invoke_voice_name(country.into(), number),
                    online,
                })
                .collect();
            ui.global::<Guiding>().set_voices(ModelRc::new(VecModel::from(items)));
            ui.global::<Guiding>().set_voices_loaded(true);
        });
    }

    // MARK: Compass

    pub(crate) fn bearing_changed(&self, bearing: f64) {
        self.guidance.bearing.set(bearing);
        self.with_ui(|ui| ui.global::<Guiding>().set_bearing(bearing as f32));
    }

    /// Guided, it changes between the direction of travel and north. Else it
    /// puts north up, and pressed again it turns the map with the phone.
    fn compass_pressed(&self) {
        if self.is_guiding() {
            let north_up = !self.guidance.north_up.get();
            self.guidance.north_up.set(north_up);
            self.with_ui(|ui| ui.global::<Guiding>().set_north_up(north_up));
            self.follow_location();
            self.follow_guided();
            return;
        }
        let bearing = self.guidance.bearing.get();
        let turned = bearing.min(360.0 - bearing) > 1.0;
        if self.guidance.compass.get() || turned {
            self.leave_compass();
            self.with_map(|map| map.turn_to(0.0));
        } else if self.read_compass(true) {
            self.guidance.compass.set(true);
            self.with_ui(|ui| ui.global::<Guiding>().set_compass(true));
        } else {
            self.with_ui(|ui| self.problem(&ui.global::<Strings>().invoke_no_compass()));
        }
    }

    pub(crate) fn leave_compass(&self) {
        if self.guidance.compass.replace(false) {
            self.read_compass(false);
            self.with_ui(|ui| ui.global::<Guiding>().set_compass(false));
            if let Some(location) = self.last_known() {
                self.with_map(|map| map.show_location(Some(location)));
            }
        }
    }

    /// The sensor rests while nobody sees the map.
    pub(crate) fn rest_compass(&self, seen: bool) {
        if self.guidance.compass.get() {
            self.read_compass(seen);
        }
    }

    fn read_compass(&self, on: bool) -> bool {
        #[cfg(target_os = "android")]
        return crate::android::follow_compass(on);
        #[cfg(not(target_os = "android"))]
        {
            let _ = on;
            false
        }
    }

    #[cfg_attr(not(target_os = "android"), allow(dead_code, reason = "only Android has a compass so far"))]
    pub(crate) fn points_to(&self, bearing: f64) {
        if !self.guidance.compass.get() {
            return;
        }
        let location = self.last_known();
        self.with_map(|map| {
            if let Some(location) = location {
                map.show_location(Some(Location { heading: Some(bearing), ..location }));
            }
            map.turn_to(bearing);
        });
    }
}

/// The steps that matter now.
struct Words {
    /// The road that someone is on.
    now: Step,
    next: Step,
    /// What follows right after the next one.
    then: Option<Step>,
    say: Option<Say>,
}

fn words_of(guide: &Guide, progress: &Progress) -> Words {
    let steps = guide.steps();
    let then = steps.get(progress.next + 1).filter(|_| steps[progress.next].metres < 150.0);
    Words {
        now: steps[progress.next - 1].clone(),
        next: steps[progress.next].clone(),
        then: then.cloned(),
        say: progress.say.clone(),
    }
}

fn spoken(words: &Words, strings: &Strings<'_>) -> Option<slint::SharedString> {
    let distance = |metres| match spoken_distance(metres) {
        Spoken::Metres(metres) => strings.invoke_say_metres(metres),
        Spoken::Kilometre => strings.invoke_say_one_kilometre(),
        Spoken::Kilometres(kilometres) => strings.invoke_say_kilometres(kilometres.into()),
    };
    Some(match words.say.as_ref()? {
        Say::Continue(metres) => strings.invoke_say_continue(distance(*metres), words.now.road.as_str().into()),
        Say::Ahead { metres, .. } => strings.invoke_say_ahead(distance(*metres), instruction(&words.next, strings)),
        Say::Now { then, .. } => {
            let now = instruction(&words.next, strings);
            match words.then.as_ref().filter(|_| then.is_some()) {
                Some(then) => strings.invoke_say_then(now, instruction(then, strings)),
                None => now,
            }
        }
        Say::Arrived => strings.invoke_say_arrived(),
    })
}

fn instruction(step: &Step, strings: &Strings<'_>) -> slint::SharedString {
    let exit = if let Turn::Roundabout(Some(exit)) = step.turn { exit.into() } else { 0 };
    strings.invoke_instruction(turn_kind(step.turn), exit, step.road.as_str().into())
}

fn step_item(step: &Step, strings: &Strings<'_>) -> StepItem {
    StepItem {
        turn: turn_kind(step.turn),
        text: instruction(step, strings),
        distance: if step.turn == Turn::Arrive { "".into() } else { distance_text(step.metres, strings) },
    }
}

fn turn_kind(turn: Turn) -> TurnKind {
    match turn {
        Turn::Depart => TurnKind::Depart,
        Turn::Straight => TurnKind::Straight,
        Turn::SlightLeft => TurnKind::SlightLeft,
        Turn::Left => TurnKind::Left,
        Turn::SharpLeft => TurnKind::SharpLeft,
        Turn::SlightRight => TurnKind::SlightRight,
        Turn::Right => TurnKind::Right,
        Turn::SharpRight => TurnKind::SharpRight,
        Turn::UTurn => TurnKind::UTurn,
        Turn::KeepLeft => TurnKind::KeepLeft,
        Turn::KeepRight => TurnKind::KeepRight,
        Turn::Merge => TurnKind::Merge,
        Turn::Roundabout(_) => TurnKind::Roundabout,
        Turn::Arrive => TurnKind::Arrive,
    }
}

/// The time on the clock then.
pub(crate) fn arrival(seconds: f64, strings: &Strings<'_>) -> slint::SharedString {
    let then = jiff::Zoned::now().saturating_add(jiff::SignedDuration::from_secs(seconds.clamp(0.0, 1e7) as i64));
    strings.invoke_time(then.hour().into(), then.minute().into())
}

#[derive(Debug, PartialEq)]
enum Spoken {
    Metres(i32),
    Kilometre,
    Kilometres(String),
}

/// As someone beside the driver would say it.
fn spoken_distance(metres: f64) -> Spoken {
    let round = |to: f64| ((metres / to).round() * to) as i32;
    if metres < 95.0 {
        Spoken::Metres(round(10.0).max(10))
    } else if metres < 975.0 {
        Spoken::Metres(round(50.0))
    } else if metres < 1050.0 {
        Spoken::Kilometre
    } else if metres < 9_950.0 {
        Spoken::Kilometres(format!("{:.1}", metres / 1000.0).trim_end_matches(".0").into())
    } else {
        Spoken::Kilometres(format!("{:.0}", metres / 1000.0))
    }
}

/// Name, country, a number within the country, and whether it needs the
/// internet.
#[cfg_attr(not(target_os = "android"), allow(dead_code, reason = "only Android has voices so far"))]
fn voices(lines: &str) -> Vec<(&str, &str, i32, bool)> {
    let mut found: Vec<(&str, &str, i32, bool)> = Vec::new();
    for line in lines.lines() {
        let mut parts = line.split('\t');
        if let (Some(name), Some(country), Some(online)) = (parts.next(), parts.next(), parts.next()) {
            let number = found.iter().filter(|voice| voice.1 == country).count() as i32 + 1;
            found.push((name, country, number, online == "true"));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_are_said_as_people_say_them() {
        let kilometres = |text: &str| Spoken::Kilometres(text.into());
        assert_eq!(spoken_distance(3.0), Spoken::Metres(10));
        assert_eq!(spoken_distance(83.0), Spoken::Metres(80));
        assert_eq!(spoken_distance(238.0), Spoken::Metres(250));
        assert_eq!(spoken_distance(980.0), Spoken::Kilometre);
        assert_eq!(spoken_distance(1_230.0), kilometres("1.2"));
        assert_eq!(spoken_distance(2_020.0), kilometres("2"));
        assert_eq!(spoken_distance(12_700.0), kilometres("13"));
    }

    #[test]
    fn voices_are_numbered_within_their_country() {
        let lines = "en-in-a\tIndia\tfalse\nen-in-b\tIndia\ttrue\nen-us-a\tUnited States\tfalse\nbroken\n";
        assert_eq!(
            voices(lines),
            [("en-in-a", "India", 1, false), ("en-in-b", "India", 2, true), ("en-us-a", "United States", 1, false)]
        );
        assert!(voices("").is_empty());
    }
}
