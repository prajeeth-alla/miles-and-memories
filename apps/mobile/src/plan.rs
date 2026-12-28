//! The plan of a trip: what is on its days, the way from one stop to the next,
//! and a day on the map. Ways are asked for with a button and kept on the
//! phone. The app suggests an order, and people decide.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use jiff::civil::Date;
use mm_domain::{
    Activity, ActivityId, Conflict, Coordinate, Currency, PlaceKind, Route, TravelMode as Mode, Trip, TripId,
    conflicts, in_time_order, minutes_of, shorter_order,
};
use mm_expense_engine::Minor;
use mm_geo_client::GeoClientError;
use mm_map_core::{DrawnRoute, Marker};
use slint::{ComponentHandle, SharedString};

use crate::app::{Controller, Failure, now_ms, on, position_text, with_controller};
use crate::explore::{Spot, distance_text, drawn, place_detail, time_text, trouble_of};
use crate::markers::{MOST_STOPS, kind_at, kind_index, marker, stop_image, stop_images};
use crate::trips::{
    Refusal, date, model, money, optional_amount, short_date, today, trip_item, ui_date, ui_time, weekday,
};
use crate::{
    ActivityForm, ActivityItem, App, DayItem, Explore, ExploreTrouble, Form, Panel, Problem, SearchFor, Strings,
    TravelMode, Trips,
};

const MODE: &str = "plan-mode";
/// What `Trips.day` says for the ideas and for all days.
const IDEAS: i32 = -2;
const ALL_DAYS: i32 = -1;

type Ends = (Coordinate, Coordinate);

#[derive(Default)]
pub(crate) struct PlanState {
    /// The place in the form.
    place: Cell<Option<Coordinate>>,
    /// The person chose the kind, so the title no longer does.
    kind_chosen: Cell<bool>,
    /// The form was opened over the map, and goes back there.
    from_map: Cell<bool>,
    /// A place that waits for its trip to be made.
    pub(crate) waiting: RefCell<Option<Spot>>,
    /// The day that the map shows.
    on_map: Cell<Option<(TripId, Date)>>,
    /// The order that a button changed.
    order_before: RefCell<Option<Vec<ActivityId>>>,
    /// Counts the searches for ways, so that a late answer to an old one is dropped.
    search: Cell<u64>,
}

pub(crate) fn connect(ui: &App, controller: &Rc<Controller>) {
    let trips = ui.global::<Trips>();
    trips.on_new_activity(on!(controller, c, |day| c.new_activity(date(&day), None)));
    trips.on_new_idea(on!(controller, c, || c.new_activity(None, None)));
    trips.on_edit_activity(on!(controller, c, |id| c.report(c.edit_activity(&id))));
    trips.on_save_activity(on!(controller, c, || c.submit(Controller::save_activity)));
    trips.on_cancel_activity(on!(controller, c, || c.cancel_activity()));
    trips.on_delete_activity(on!(controller, c, |id| c.report(c.delete_activity(&id))));
    trips.on_move_activity(on!(controller, c, |id, by| c.report(c.move_activity(&id, by))));
    trips.on_toggle_done(on!(controller, c, |id| c.report(c.toggle_done(&id))));
    trips.on_show_activity(on!(controller, c, |id| c.report(c.show_activity(&id))));
    trips.on_title_typed(on!(controller, c, || c.title_typed()));
    trips.on_pick_kind(on!(controller, c, |kind| {
        c.plan.kind_chosen.set(true);
        c.change_form(|form| form.kind = kind);
    }));
    trips.on_find_place(on!(controller, c, || c.report(c.open_search(SearchFor::Stop))));
    trips.on_clear_place(on!(controller, c, || {
        c.plan.place.set(None);
        c.change_form(|form| {
            form.has_place = false;
            form.place = SharedString::default();
            form.place_detail = SharedString::default();
        });
    }));

    trips.on_set_mode(on!(controller, c, |mode| c.report(c.set_plan_mode(mode))));
    trips.on_find_ways(on!(controller, c, |day| c.report(c.find_ways(day))));
    trips.on_sort_day(on!(controller, c, |day| c.report(c.reorder_day(day, in_time_order))));
    trips.on_shorten_day(on!(controller, c, |day| {
        c.report(c.reorder_day(day, |plan| shorter_order(plan).map(|shorter| shorter.order)))
    }));
    trips.on_undo_order(on!(controller, c, || c.report(c.undo_order())));

    trips.on_show_day(on!(controller, c, |day| c.report(c.show_day(day))));
    trips.on_turn_day(on!(controller, c, |by| c.report(c.turn_day(by))));
    trips.on_choose_stop(on!(controller, c, |number| c.report(c.choose_stop(number))));
    trips.on_open_map_day(on!(controller, c, || c.report(c.open_map_day())));
    trips.on_add_to_trip(on!(controller, c, |id| c.report(c.add_to_trip(&id))));
    ui.global::<Explore>().on_add_to_trip(on!(controller, c, || c.report(c.choose_trip())));

    let kept = controller.storage.setting(MODE).ok().flatten().unwrap_or_default();
    trips.set_mode(shown_mode(Mode::from_key(&kept)));
}

pub(crate) fn shown_mode(mode: Mode) -> TravelMode {
    match mode {
        Mode::Drive => TravelMode::Drive,
        Mode::Motorbike => TravelMode::Motorbike,
        Mode::Cycle => TravelMode::Cycle,
        Mode::Walk => TravelMode::Walk,
    }
}

pub(crate) fn mode_of(mode: TravelMode) -> Mode {
    match mode {
        TravelMode::Drive => Mode::Drive,
        TravelMode::Motorbike => Mode::Motorbike,
        TravelMode::Cycle => Mode::Cycle,
        TravelMode::Walk => Mode::Walk,
    }
}

impl Controller {
    // MARK: The form

    fn change_form(&self, change: impl FnOnce(&mut ActivityForm)) {
        self.with_ui(|ui| {
            let mut form = ui.global::<Trips>().get_activity_form();
            change(&mut form);
            ui.global::<Trips>().set_activity_form(form);
        });
    }

    /// Without a day it is an idea.
    fn new_activity(&self, day: Option<Date>, spot: Option<Spot>) {
        let trip = self.current_trip().ok().flatten();
        // What an idea's day starts from when it gets one.
        let first = trip.map_or_else(today, |trip| today().clamp(trip.start, trip.end));
        let form = ActivityForm {
            idea: day.is_none(),
            day: ui_date(day.unwrap_or(first)),
            start: ui_time(9, 0),
            end: ui_time(10, 0),
            kind: kind_index(PlaceKind::Other),
            ..ActivityForm::default()
        };
        self.plan.from_map.set(spot.is_some());
        self.plan.kind_chosen.set(false);
        self.plan.place.set(None);
        self.open_form(Form::Activity, |trips| trips.set_activity_form(form));
        if let Some(spot) = spot {
            self.stop_found(&spot);
        }
    }

    /// The search found the place for the form.
    pub(crate) fn stop_found(&self, spot: &Spot) {
        self.plan.place.set(Some(spot.at));
        self.change_form(|form| {
            form.has_place = true;
            form.place = spot.name.as_str().into();
            form.place_detail = place_detail("", &spot.address, spot.at).into();
            // A pin has no name of its own.
            if form.title.trim().is_empty() && !spot.is_pin() {
                form.title = spot.name.as_str().into();
            }
            if !self.plan.kind_chosen.get() && spot.kind != PlaceKind::Other {
                form.kind = kind_index(spot.kind);
            }
        });
    }

    fn title_typed(&self) {
        if !self.plan.kind_chosen.get() && self.plan.place.get().is_none() {
            self.change_form(|form| form.kind = kind_index(PlaceKind::from_name(&form.title)));
        }
    }

    fn cancel_activity(&self) {
        self.with_ui(|ui| ui.global::<Trips>().set_form(Form::None));
        if self.plan.from_map.take() {
            self.close_trip();
        }
    }

    fn activity(&self, id: &str) -> Result<Option<Activity>, Failure> {
        let (Some(trip), id) = (self.trip.get(), id.parse::<ActivityId>()?) else { return Ok(None) };
        Ok(self.storage.activities(trip)?.into_iter().find(|activity| activity.id == id))
    }

    fn edit_activity(&self, id: &str) -> Result<(), Failure> {
        let (Some(trip), Some(activity)) = (self.current_trip()?, self.activity(id)?) else { return Ok(()) };
        let time = |time: Option<jiff::civil::Time>, or| time.map_or(or, |t| ui_time(t.hour(), t.minute()));
        let (place, place_detail) = place_words(&activity);
        let form = ActivityForm {
            id: id.into(),
            title: activity.title.into(),
            notes: activity.notes.into(),
            kind: kind_index(activity.kind),
            idea: activity.day.is_none(),
            day: ui_date(activity.day.unwrap_or_else(|| today().clamp(trip.start, trip.end))),
            starts: activity.start.is_some(),
            start: time(activity.start, ui_time(9, 0)),
            ends: activity.end.is_some(),
            end: time(activity.end, ui_time(10, 0)),
            travel: activity.travel_minutes.map(|minutes| minutes.to_string()).unwrap_or_default().into(),
            cost: activity.estimated_cost.map(|cost| trip.currency.plain(cost)).unwrap_or_default().into(),
            has_place: activity.place.is_some(),
            place: place.into(),
            place_detail: place_detail.into(),
        };
        self.plan.from_map.set(false);
        // One from before stops had a kind can still get it from its place.
        self.plan.kind_chosen.set(activity.kind != PlaceKind::Other);
        self.plan.place.set(activity.place);
        self.open_form(Form::Activity, |trips| trips.set_activity_form(form));
        Ok(())
    }

    fn save_activity(&self, trips: &Trips<'_>) -> Result<(), Refusal> {
        let form = trips.get_activity_form();
        let trip = self.trip_of_form()?;
        let all = self.storage.activities(trip.id)?;
        let old = all.iter().find(|activity| activity.id.to_string() == form.id.as_str());
        let day = if form.idea { None } else { Some(date(&form.day).ok_or(Problem::OutsideTrip)?) };
        let time = |set: bool, time: &crate::Time| {
            if !set || form.idea {
                return Ok(None);
            }
            jiff::civil::Time::new(time.hour as i8, time.minute as i8, 0, 0).map(Some).map_err(|_| Problem::Times)
        };
        let travel = form.travel.trim();
        let place = self.plan.place.get();
        // An older plan has a position without a name, and shows that.
        let named = place.filter(|at| position_text(*at) != form.place.as_str());
        let address = named.filter(|at| position_text(*at) != form.place_detail.as_str());
        let activity = Activity {
            id: old.map_or_else(ActivityId::generate, |old| old.id),
            trip: trip.id,
            day,
            // At the end of its day, unless it is there already.
            position: match old {
                Some(old) if old.day == day => old.position,
                _ => all.iter().filter(|a| a.day == day).map(|a| a.position + 1).max().unwrap_or(0),
            },
            title: form.title.trim().into(),
            notes: form.notes.trim().into(),
            start: time(form.starts, &form.start)?,
            end: time(form.ends, &form.end)?,
            travel_minutes: if travel.is_empty() { None } else { Some(travel.parse().map_err(|_| Problem::Amount)?) },
            place,
            estimated_cost: optional_amount(trip.currency, &form.cost)?,
            kind: kind_at(form.kind),
            place_name: named.map(|_| form.place.to_string()).unwrap_or_default(),
            address: address.map(|_| form.place_detail.to_string()).unwrap_or_default(),
            done: old.is_some_and(|old| old.done),
        };
        activity.validate(&trip)?;
        self.storage.save_activity(&activity, &trip)?;
        self.plan.from_map.set(false);
        self.plan.order_before.take();
        // Where it is now.
        if form.id.is_empty() || old.is_some_and(|old| old.day != day) {
            trips.set_day(day.map_or(IDEAS, |day| index_of(&trip, day)));
        }
        Ok(())
    }

    fn delete_activity(&self, id: &str) -> Result<(), Failure> {
        self.storage.delete_activity(id.parse()?)?;
        self.plan.order_before.take();
        self.with_ui(|ui| ui.global::<Trips>().set_form(Form::None));
        self.refresh_trips()
    }

    fn toggle_done(&self, id: &str) -> Result<(), Failure> {
        if let (Some(trip), Some(activity)) = (self.current_trip()?, self.activity(id)?) {
            self.storage.save_activity(&Activity { done: !activity.done, ..activity }, &trip)?;
        }
        self.refresh_trips()
    }

    // MARK: Order

    fn move_activity(&self, id: &str, by: i32) -> Result<(), Failure> {
        let Some(moving) = self.activity(id)? else { return Ok(()) };
        let all = self.storage.activities(moving.trip)?;
        let mut day: Vec<_> = all.iter().filter(|a| a.day == moving.day).map(|a| a.id).collect();
        if let Some(from) = day.iter().position(|id| *id == moving.id) {
            let to = from.saturating_add_signed(by as isize).min(day.len() - 1);
            day.swap(from, to);
            self.storage.reorder_activities(&day)?;
        }
        self.plan.order_before.take();
        self.refresh_trips()
    }

    /// Someone pressed a button that says what it does.
    fn reorder_day(&self, day: i32, order: fn(&[Activity]) -> Option<Vec<ActivityId>>) -> Result<(), Failure> {
        let Some(trip) = self.current_trip()? else { return Ok(()) };
        let plan = self.plan_of(trip.id, day_at(&trip, day))?;
        if let Some(order) = order(&plan) {
            self.storage.reorder_activities(&order)?;
            self.plan.order_before.replace(Some(plan.iter().map(|activity| activity.id).collect()));
        }
        self.refresh_trips()
    }

    fn undo_order(&self) -> Result<(), Failure> {
        if let Some(order) = self.plan.order_before.take() {
            self.storage.reorder_activities(&order)?;
        }
        self.refresh_trips()
    }

    // MARK: Ways

    fn plan_of(&self, trip: TripId, day: Option<Date>) -> Result<Vec<Activity>, Failure> {
        Ok(self.storage.activities(trip)?.into_iter().filter(|activity| activity.day == day).collect())
    }

    fn plan_mode(&self) -> Mode {
        self.ui.upgrade().map_or(Mode::Drive, |ui| mode_of(ui.global::<Trips>().get_mode()))
    }

    fn set_plan_mode(&self, mode: TravelMode) -> Result<(), Failure> {
        self.storage.set_setting(MODE, mode_of(mode).key())?;
        self.with_ui(|ui| {
            ui.global::<Trips>().set_mode(mode);
            ui.global::<Trips>().set_way_trouble(ExploreTrouble::None);
        });
        self.stop_finding();
        self.refresh_trips()
    }

    fn stop_finding(&self) {
        self.plan.search.set(self.plan.search.get() + 1);
        self.with_ui(|ui| ui.global::<Trips>().set_finding(false));
    }

    /// Asks for the ways of a day that aren't on the phone yet, one after the
    /// other. -1 is the day on the map.
    fn find_ways(&self, day: i32) -> Result<(), Failure> {
        let plan = match (self.trip.get(), self.plan.on_map.get()) {
            (None, Some((trip, day))) => self.plan_of(trip, Some(day))?,
            _ => match self.current_trip()? {
                Some(trip) => self.plan_of(trip.id, day_at(&trip, day))?,
                None => return Ok(()),
            },
        };
        let mode = self.plan_mode();
        let mut missing = Vec::new();
        for ends in legs(&plan).into_iter().flatten() {
            if !missing.contains(&ends) && self.storage.route_size(mode, ends)?.is_none() {
                missing.push(ends);
            }
        }
        self.stop_finding();
        if missing.is_empty() {
            return Ok(());
        }
        let number = self.plan.search.get();
        let Some(ui) = self.ui.upgrade() else { return Ok(()) };
        let trips = ui.global::<Trips>();
        if ui.get_offline() {
            trips.set_way_trouble(ExploreTrouble::Unreachable);
            return Ok(());
        }
        trips.set_way_trouble(ExploreTrouble::None);
        trips.set_finding(true);
        let client = Arc::clone(self.geo_client());
        std::thread::spawn(move || {
            let last = missing.len().saturating_sub(1);
            for (index, ends) in missing.into_iter().enumerate() {
                let answer = client.route(mode, ends.0, ends.1, false);
                // Without a connection the others fail too, each after a wait.
                let ends_it =
                    index == last || matches!(&answer, Err(error) if !matches!(error, GeoClientError::NoRoute));
                let _ = slint::invoke_from_event_loop(move || {
                    with_controller(|controller| {
                        controller.report(controller.way_found(number, mode, ends, answer, ends_it));
                    });
                });
                if ends_it {
                    break;
                }
            }
        });
        Ok(())
    }

    fn way_found(
        &self,
        number: u64,
        mode: Mode,
        ends: Ends,
        answer: Result<Route, GeoClientError>,
        last: bool,
    ) -> Result<(), Failure> {
        let trouble = match &answer {
            Ok(route) => {
                self.storage.save_route(mode, ends, route, now_ms())?;
                None
            }
            Err(error) => {
                tracing::warn!(%error, "a way in the plan wasn't found");
                Some(trouble_of(error))
            }
        };
        if self.plan.search.get() == number {
            self.with_ui(|ui| {
                let trips = ui.global::<Trips>();
                if let Some(trouble) = trouble {
                    trips.set_way_trouble(trouble);
                }
                trips.set_finding(!last);
            });
        }
        self.refresh_trips()
    }

    // MARK: A day on the map

    fn show_day(&self, day: i32) -> Result<(), Failure> {
        let Some(trip) = self.current_trip()? else { return Ok(()) };
        let Some(day) = day_at(&trip, day) else { return Ok(()) };
        self.close_trip();
        self.go_to_map()?;
        self.show_day_of(trip.id, day)
    }

    fn show_day_of(&self, trip: TripId, day: Date) -> Result<(), Failure> {
        self.stop_following();
        self.close_all_finds();
        self.plan.on_map.set(Some((trip, day)));
        self.with_ui(|ui| {
            ui.global::<Trips>().set_map_stop(-1);
            ui.global::<Trips>().set_way_trouble(ExploreTrouble::None);
        });
        self.refresh_map_day()?;
        self.show_panel(Panel::Day);
        let places = self.plan_of(trip, Some(day))?.into_iter().filter_map(|activity| activity.place).collect();
        self.fit(places, 290.0);
        Ok(())
    }

    fn turn_day(&self, by: i32) -> Result<(), Failure> {
        let Some((id, day)) = self.plan.on_map.get() else { return Ok(()) };
        let Some(trip) = self.storage.trips()?.into_iter().find(|trip| trip.id == id) else { return Ok(()) };
        match day_at(&trip, index_of(&trip, day) + by) {
            Some(day) => self.show_day_of(id, day),
            None => Ok(()),
        }
    }

    fn choose_stop(&self, number: i32) -> Result<(), Failure> {
        let Some((trip, day)) = self.plan.on_map.get() else { return Ok(()) };
        let places: Vec<_> = self.plan_of(trip, Some(day))?.into_iter().filter_map(|activity| activity.place).collect();
        self.with_ui(|ui| ui.global::<Trips>().set_map_stop(number));
        if let Some(at) = usize::try_from(number - 1).ok().and_then(|index| places.get(index)) {
            self.stop_following();
            // Above the drawer, and close enough to see the streets.
            self.fit(vec![*at], 290.0);
        }
        Ok(())
    }

    /// The number of the stop that a finger touched.
    pub(crate) fn stop_at(&self, at: Coordinate, reach: f64) -> Result<Option<i32>, Failure> {
        let Some((trip, day)) = self.plan.on_map.get() else { return Ok(None) };
        let places = self.plan_of(trip, Some(day))?.into_iter().filter_map(|activity| activity.place);
        let nearest = (1..).zip(places).map(|(number, place)| (number, at.metres_to(place)));
        Ok(nearest.filter(|(_, metres)| *metres <= reach).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(number, _)| number))
    }

    pub(crate) fn has_map_day(&self) -> bool {
        self.plan.on_map.get().is_some()
    }

    pub(crate) fn leave_map_day(&self) {
        self.plan.on_map.take();
    }

    fn open_map_day(&self) -> Result<(), Failure> {
        let Some((id, day)) = self.plan.on_map.take() else { return Ok(()) };
        self.show_panel(Panel::None);
        let Some(trip) = self.storage.trips()?.into_iter().find(|trip| trip.id == id) else { return Ok(()) };
        self.trip.set(Some(id));
        self.with_ui(|ui| ui.global::<Trips>().set_day(index_of(&trip, day)));
        self.refresh_trips()
    }

    /// Fills the drawer, and draws the stops and the ways between them.
    pub(crate) fn refresh_map_day(&self) -> Result<(), Failure> {
        let Some((id, day)) = self.plan.on_map.get() else { return Ok(()) };
        let trip = self.storage.trips()?.into_iter().find(|trip| trip.id == id);
        let Some(trip) = trip.filter(|trip| (trip.start..=trip.end).contains(&day)) else {
            self.leave_map_day();
            self.show_panel(Panel::None);
            return Ok(());
        };
        let plan = self.plan_of(id, Some(day))?;
        let Some(ui) = self.ui.upgrade() else { return Ok(()) };
        let (trips, strings) = (ui.global::<Trips>(), ui.global::<Strings>());
        trips.set_map_day(self.day_item(&trip, day, &plan, &strings)?);
        trips.set_map_first(day == trip.start);
        trips.set_map_last(day == trip.end);
        self.draw_map_day()
    }

    pub(crate) fn draw_map_day(&self) -> Result<(), Failure> {
        let Some((trip, day)) = self.plan.on_map.get() else { return Ok(()) };
        let plan = self.plan_of(trip, Some(day))?;
        let stops: Vec<_> = plan.iter().filter_map(|activity| Some((activity, activity.place?))).collect();
        self.with_ui(|ui| self.with_map(|map| map.set_marker_images(stop_images(ui, stops.len()))));
        let markers: Vec<_> = stops
            .iter()
            .enumerate()
            .map(|(index, (activity, at))| {
                let number = index + 1;
                // The first is on top where they are close together.
                if number <= MOST_STOPS {
                    Marker { at: *at, image: stop_image(number, activity.done) }
                } else {
                    marker(activity.kind, *at)
                }
            })
            .rev()
            .collect();
        let mode = self.plan_mode();
        let mut ways = Vec::new();
        for (from, to) in legs(&plan).into_iter().flatten() {
            match self.storage.route(mode, (from, to))? {
                Some(route) => ways.extend(drawn(&route, (from, to))),
                None => ways.push(DrawnRoute { line: vec![from, to], on_roads: false }),
            }
        }
        self.with_map(|map| {
            map.show_finds(markers);
            map.show_route(ways);
        });
        Ok(())
    }

    fn show_activity(&self, id: &str) -> Result<(), Failure> {
        let Some(activity) = self.activity(id)? else { return Ok(()) };
        let Some(at) = activity.place else { return Ok(()) };
        self.with_ui(|ui| ui.global::<Trips>().set_form(Form::None));
        self.close_trip();
        self.go_to_map()?;
        let name = if activity.place_name.is_empty() { activity.title } else { activity.place_name };
        self.open_stop(Spot::of_stop(name, activity.address, activity.kind, at));
        Ok(())
    }

    // MARK: From the map to a trip

    fn choose_trip(&self) -> Result<(), Failure> {
        let Some(spot) = self.shown_place() else { return Ok(()) };
        // A day is on the map already, so it is for that one.
        if let Some((trip, day)) = self.plan.on_map.get() {
            self.trip.set(Some(trip));
            self.refresh_trips()?;
            self.new_activity(Some(day), Some(spot));
            return Ok(());
        }
        let now = today();
        let mut trips = self.storage.trips()?;
        trips.retain(|trip| !trip.archived && trip.end >= now);
        self.with_ui(|ui| {
            let strings = ui.global::<Strings>();
            ui.global::<Trips>().set_choices(model(trips.iter().map(|trip| trip_item(trip, now, &strings))));
            ui.global::<Trips>().set_choosing(true);
        });
        Ok(())
    }

    fn add_to_trip(&self, id: &str) -> Result<(), Failure> {
        self.with_ui(|ui| ui.global::<Trips>().set_choosing(false));
        let Some(spot) = self.shown_place() else { return Ok(()) };
        if id.is_empty() {
            self.new_trip()?;
            self.plan.waiting.replace(Some(spot));
            return Ok(());
        }
        self.open_trip(id)?;
        let trip = self.current_trip()?;
        // During the trip it is most likely for today.
        let day = trip.map(|trip| (today(), trip.start..=trip.end)).filter(|(now, days)| days.contains(now));
        self.new_activity(day.map(|(now, _)| now), Some(spot));
        Ok(())
    }

    /// The trip that a place waited for is there.
    pub(crate) fn trip_was_made(&self) {
        if self.trip.get().is_some()
            && let Some(spot) = self.plan.waiting.take()
        {
            self.new_activity(None, Some(spot));
            // The trip stays open, whatever becomes of the form.
            self.plan.from_map.set(false);
        }
    }

    /// Where a search for a stop looks first: around the other stops.
    pub(crate) fn around_the_plan(&self) -> Option<Coordinate> {
        let plan = self.storage.activities(self.trip.get()?).ok()?;
        let day = self.ui.upgrade().and_then(|ui| date(&ui.global::<Trips>().get_activity_form().day));
        let of_the_day = plan.iter().filter(|activity| activity.day == day && day.is_some());
        of_the_day.chain(plan.iter()).find_map(|activity| activity.place)
    }

    // MARK: Showing

    /// What the plan opens with: today, or an overview.
    pub(crate) fn first_day(&self) -> i32 {
        match self.current_trip() {
            Ok(Some(trip)) if (trip.start..=trip.end).contains(&today()) => index_of(&trip, today()),
            Ok(Some(trip)) if trip.days() == 1 => 0,
            _ => ALL_DAYS,
        }
    }

    pub(crate) fn show_plan(
        &self,
        trip: &Trip,
        activities: &[Activity],
        trips: &Trips<'_>,
        strings: &Strings<'_>,
    ) -> Result<(), Failure> {
        let mut days = Vec::new();
        for day in trip.dates() {
            let plan: Vec<_> = activities.iter().filter(|activity| activity.day == Some(day)).cloned().collect();
            days.push(self.day_item(trip, day, &plan, strings)?);
        }
        let ideas: Vec<_> = activities.iter().filter(|activity| activity.day.is_none()).cloned().collect();
        trips.set_ideas(model(self.activity_items(&ideas, trip.currency, strings, false)?));
        if trips.get_day() >= days.len() as i32 {
            trips.set_day(ALL_DAYS);
        }
        trips.set_days(model(days));

        // An idea costs nothing before it has a day.
        let cost = cost_of(activities.iter().filter(|activity| activity.day.is_some()));
        let planned = (cost > 0).then(|| strings.invoke_planned(money(trip.currency, cost)));
        trips.set_planned(planned.unwrap_or_default());
        let planned = activities.iter().filter(|activity| activity.day.is_some());
        let done = planned.clone().filter(|activity| activity.done).count();
        let progress = (done > 0).then(|| strings.invoke_done(done as i32, planned.count() as i32));
        trips.set_progress(progress.unwrap_or_default());
        let order = self.plan.order_before.borrow();
        let changed = activities.iter().find(|a| order.as_ref().is_some_and(|order| order.contains(&a.id)));
        trips.set_undo_day(changed.and_then(|activity| activity.day).map_or(-1, |day| index_of(trip, day)));
        Ok(())
    }

    fn day_item(&self, trip: &Trip, day: Date, plan: &[Activity], strings: &Strings<'_>) -> Result<DayItem, Failure> {
        let mode = self.plan_mode();
        let (mut known, mut missing) = (0.0, false);
        for ends in legs(plan).into_iter().flatten() {
            match self.storage.route_size(mode, ends)? {
                Some((_, seconds)) => known += seconds,
                None => missing = true,
            }
        }
        let cost = cost_of(plan);
        let summary = if plan.is_empty() {
            strings.invoke_nothing_planned().into()
        } else {
            let parts = [
                Some(strings.invoke_stops(plan.len() as i32)),
                (known > 0.0 && !missing).then(|| strings.invoke_on_the_way(time_text(known, strings))),
                (cost > 0).then(|| strings.invoke_estimated(money(trip.currency, cost))),
            ];
            joined(parts.into_iter().flatten())
        };
        let shorter = shorter_order(plan).map(|shorter| distance_text(shorter.metres_saved, strings));
        Ok(DayItem {
            title: strings.invoke_day_title(index_of(trip, day) + 1, weekday(day), short_date(day, strings)),
            weekday: slint::Model::row_data(&strings.get_weekdays_short(), weekday(day) as usize).unwrap_or_default(),
            number: day.day().into(),
            month: slint::Model::row_data(&strings.get_months(), (day.month() - 1) as usize).unwrap_or_default(),
            day: ui_date(day),
            today: day == today(),
            summary: summary.into(),
            names: plan.iter().map(|activity| activity.title.as_str()).collect::<Vec<_>>().join(", ").into(),
            stops: plan.iter().filter(|activity| activity.place.is_some()).count() as i32,
            missing_ways: missing,
            has_times: plan.iter().any(|activity| activity.start.is_some()),
            can_sort: in_time_order(plan).is_some(),
            shorter: shorter.map(|distance| strings.invoke_shorter(distance)).unwrap_or_default(),
            activities: model(self.activity_items(plan, trip.currency, strings, true)?),
        })
    }

    fn activity_items(
        &self,
        plan: &[Activity],
        currency: Currency,
        strings: &Strings<'_>,
        ways: bool,
    ) -> Result<Vec<ActivityItem>, Failure> {
        let mode = self.plan_mode();
        let size = |from: Option<Coordinate>, to: Option<Coordinate>| {
            self.storage.route_size(mode, (from?, to?)).unwrap_or_else(|error| {
                tracing::warn!(%error, "a way can't be read");
                None
            })
        };
        let minutes = |(metres, seconds)| minutes_of(&Route { metres, seconds, line: Vec::new(), steps: Vec::new() });
        let warnings = warnings(plan, |from, to| size(from.place, to.place).map(minutes), strings);
        let time = |time: jiff::civil::Time| strings.invoke_time(time.hour().into(), time.minute().into());
        let minutes_text = |minutes: u32| time_text(f64::from(minutes) * 60.0, strings);
        let mut number = 0;
        let item = |((index, activity), leg): ((usize, &Activity), Option<Ends>)| {
            number += i32::from(activity.place.is_some());
            let known = leg.and_then(|(from, to)| size(Some(from), Some(to)));
            // What people entered counts more than what a service found.
            let way = match (activity.travel_minutes, known, leg) {
                _ if !ways => SharedString::default(),
                (Some(minutes), _, _) => strings.invoke_on_the_way(minutes_text(minutes)),
                (_, Some((metres, seconds)), _) => {
                    strings.invoke_way(time_text(seconds, strings), distance_text(metres, strings))
                }
                (_, _, Some((from, to))) => strings.invoke_straight(distance_text(from.metres_to(to), strings)),
                _ => SharedString::default(),
            };
            let (name, address) = place_words(activity);
            let place = match (name.as_str(), address.as_str()) {
                // The title says it already.
                (name, address) if name == activity.title => address.to_owned(),
                (name, "") => name.to_owned(),
                (name, address) => format!("{name} · {address}"),
            };
            ActivityItem {
                id: activity.id.to_string().into(),
                title: activity.title.as_str().into(),
                start: activity.start.map(time).unwrap_or_default(),
                end: activity.end.map(time).unwrap_or_default(),
                place: place.into(),
                detail: activity
                    .estimated_cost
                    .map(|cost| strings.invoke_estimated(money(currency, cost)))
                    .unwrap_or_default(),
                notes: activity.notes.as_str().into(),
                warning: warnings.get(&activity.id).cloned().unwrap_or_default(),
                kind: kind_index(activity.kind),
                done: activity.done,
                number: if activity.place.is_some() { number } else { 0 },
                way,
                way_known: activity.travel_minutes.is_some() || known.is_some(),
                first: index == 0,
                last: index + 1 == plan.len(),
            }
        };
        Ok(plan.iter().enumerate().zip(legs(plan)).map(item).collect())
    }
}

/// For each stop the way from the last one before it that has a place.
fn legs(plan: &[Activity]) -> Vec<Option<Ends>> {
    let mut last = None;
    plan.iter()
        .map(|activity| {
            let to = activity.place?;
            last.replace(to).filter(|from| *from != to).map(|from| (from, to))
        })
        .collect()
}

fn warnings(
    plan: &[Activity],
    way: impl Fn(&Activity, &Activity) -> Option<u32>,
    strings: &Strings<'_>,
) -> BTreeMap<ActivityId, SharedString> {
    let title = |id: ActivityId| plan.iter().find(|a| a.id == id).map(|a| a.title.as_str()).unwrap_or_default().into();
    conflicts(plan, way)
        .into_iter()
        .map(|conflict| match conflict {
            Conflict::Overlap(first, second) => (second, strings.invoke_overlaps(title(first))),
            Conflict::TooFar { from, to, minutes_short } => {
                (to, strings.invoke_too_far(title(from), i32::try_from(minutes_short).unwrap_or(i32::MAX)))
            }
        })
        .collect()
}

/// The name of a stop's place and its address, as far as they are known.
fn place_words(activity: &Activity) -> (String, String) {
    match activity.place {
        Some(at) if activity.place_name.is_empty() => (position_text(at), String::new()),
        Some(at) => (activity.place_name.clone(), place_detail("", &activity.address, at)),
        None => Default::default(),
    }
}

fn cost_of<'a>(plan: impl IntoIterator<Item = &'a Activity>) -> Minor {
    plan.into_iter().filter_map(|activity| activity.estimated_cost).sum()
}

fn joined(parts: impl Iterator<Item = SharedString>) -> String {
    parts.map(String::from).collect::<Vec<_>>().join(" · ")
}

fn index_of(trip: &Trip, day: Date) -> i32 {
    (trip.start.duration_until(day).as_hours() / 24) as i32
}

fn day_at(trip: &Trip, index: i32) -> Option<Date> {
    usize::try_from(index).ok().and_then(|index| trip.dates().nth(index))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop(place: Option<Coordinate>) -> Activity {
        Activity {
            id: ActivityId::generate(),
            trip: TripId::generate(),
            day: None,
            position: 0,
            title: "Fort".into(),
            notes: String::new(),
            start: None,
            end: None,
            travel_minutes: None,
            place,
            estimated_cost: None,
            kind: PlaceKind::Other,
            place_name: String::new(),
            address: String::new(),
            done: false,
        }
    }

    #[test]
    fn a_way_skips_what_has_no_place() {
        let at = |longitude| Coordinate::new(15.5, longitude).unwrap();
        let plan = [None, Some(at(73.7)), None, Some(at(73.8)), Some(at(73.8)), Some(at(73.9))].map(stop);
        let ways = [None, None, None, Some((at(73.7), at(73.8))), None, Some((at(73.8), at(73.9)))];
        assert_eq!(legs(&plan), ways);
    }

    #[test]
    fn days_have_a_number_and_back() {
        let trip = Trip {
            id: TripId::generate(),
            name: "Goa".into(),
            description: String::new(),
            start: jiff::civil::date(2027, 2, 27),
            end: jiff::civil::date(2027, 3, 2),
            currency: "INR".parse().unwrap(),
            budget: None,
            archived: false,
            created_at_ms: 0,
        };
        for (index, day) in (0..).zip(trip.dates()) {
            assert_eq!((index_of(&trip, day), day_at(&trip, index)), (index, Some(day)));
        }
        assert_eq!((day_at(&trip, 4), day_at(&trip, IDEAS), day_at(&trip, ALL_DAYS)), (None, None, None));
    }

    #[test]
    fn a_place_without_a_name_is_its_position() {
        let at = Coordinate::new(15.5, 73.8).unwrap();
        assert_eq!(place_words(&stop(Some(at))), ("15.5000° N, 73.8000° E".into(), String::new()));
        assert_eq!(place_words(&stop(None)), Default::default());
        let named = Activity { place_name: "Aguada".into(), address: "Candolim".into(), ..stop(Some(at)) };
        assert_eq!(place_words(&named), ("Aguada".into(), "Candolim".into()));
    }
}
