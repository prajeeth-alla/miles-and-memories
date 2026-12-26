//! The search, the card of a place, and the way between two. What is saved is
//! found on the phone. Only a search of the world and a route by road need the
//! network, and both start with a press of a button.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use mm_domain::{BoundingBox, Coordinate, PlaceId, SavedPlace};
use mm_geo_client::{FoundPlace, GeoClient, GeoClientError, Kind, Query, Route, TravelMode as Mode};
use mm_map_core::{DrawnRoute, Margins, Tap};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::app::{Controller, Failure, USER_AGENT, now_ms, on, position_text, with_controller};
use crate::{App, Explore, ExploreTrouble, Page, Panel, SearchFor, SpotItem, Strings, TravelMode};

/// Closer than this the view says what "near" means. Further out it is a whole
/// country, or the world.
const REGION: f64 = 6.0;
/// So many routes stay at hand, to change between ways of travel.
const ROUTES: usize = 12;

#[derive(Clone, Debug, PartialEq)]
struct Spot {
    name: String,
    detail: String,
    at: Coordinate,
    area: Option<BoundingBox>,
    saved: Option<PlaceId>,
    kind: SpotKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpotKind {
    Named,
    /// Pressed on the map. It gets a name when it is saved.
    Pin,
    /// Where the phone was when it was chosen.
    Here,
}

impl Spot {
    fn named(name: String, detail: String, at: Coordinate) -> Self {
        Self { name, detail, at, area: None, saved: None, kind: SpotKind::Named }
    }

    fn saved(place: SavedPlace, strings: &Strings<'_>) -> Self {
        let detail = strings.invoke_saved_place().into();
        Self { saved: Some(place.id), ..Self::named(place.name, detail, place.position) }
    }
}

impl From<FoundPlace> for Spot {
    fn from(place: FoundPlace) -> Self {
        Self { area: place.area, ..Self::named(place.name, place.address, place.at) }
    }
}

struct KnownRoute {
    mode: Mode,
    from: Coordinate,
    to: Coordinate,
    route: Route,
}

pub(crate) struct ExploreState {
    client: Arc<GeoClient>,
    results: RefCell<Vec<Spot>>,
    finds: RefCell<Vec<Spot>>,
    place: RefCell<Option<Spot>>,
    start: RefCell<Option<Spot>>,
    end: RefCell<Option<Spot>>,
    routes: RefCell<Vec<KnownRoute>>,
    /// Counts the questions, so that a late answer to an old one is dropped.
    search: Cell<u64>,
    route: Cell<u64>,
}

impl Default for ExploreState {
    fn default() -> Self {
        Self {
            client: Arc::new(GeoClient::new(env!("MM_SEARCH_URL"), env!("MM_ROUTE_URL"), USER_AGENT)),
            results: RefCell::default(),
            finds: RefCell::default(),
            place: RefCell::default(),
            start: RefCell::default(),
            end: RefCell::default(),
            routes: RefCell::default(),
            search: Cell::default(),
            route: Cell::default(),
        }
    }
}

pub(crate) fn connect(ui: &App, controller: &std::rc::Rc<Controller>) {
    let explore = ui.global::<Explore>();
    explore.on_open_search(on!(controller, c, |wanted| c.report(c.open_search(wanted))));
    explore.on_typed(on!(controller, c, || c.report(c.typed())));
    explore.on_submit(on!(controller, c, || c.search_world()));
    explore.on_choose(on!(controller, c, |index| c.choose(index)));
    explore.on_around(on!(controller, c, |index| c.around(index)));
    explore.on_choose_find(on!(controller, c, |index| c.choose_find(index)));
    explore.on_close(on!(controller, c, || c.close_panel()));
    explore.on_toggle_saved(on!(controller, c, || c.report(c.toggle_saved())));
    explore.on_directions(on!(controller, c, || c.directions()));
    explore.on_swap(on!(controller, c, || c.swap_ends()));
    explore.on_set_mode(on!(controller, c, |mode| c.set_mode(mode)));
    explore.on_open_link(|url| {
        #[cfg(target_os = "android")]
        crate::android::open_link(&url);
        #[cfg(not(target_os = "android"))]
        tracing::warn!(%url, "no browser");
    });
}

impl Controller {
    // MARK: Search

    fn open_search(&self, wanted: SearchFor) -> Result<(), Failure> {
        self.with_ui(|ui| {
            let explore = ui.global::<Explore>();
            explore.set_search_for(wanted);
            explore.set_query("".into());
            explore.set_searching(true);
        });
        self.typed()
    }

    /// What is on the phone answers at once.
    fn typed(&self) -> Result<(), Failure> {
        self.explore.search.set(self.explore.search.get() + 1);
        let places = self.storage.places()?;
        self.with_ui(|ui| {
            let explore = ui.global::<Explore>();
            let strings = ui.global::<Strings>();
            explore.set_busy(false);
            explore.set_trouble(ExploreTrouble::None);
            let query = explore.get_query();
            let mut results = Vec::new();
            if query.trim().is_empty() && explore.get_search_for() != SearchFor::Place {
                results.extend(self.here(&strings));
            }
            let matching = places.into_iter().filter(|place| matches(&place.name, &query));
            results.extend(matching.map(|place| Spot::saved(place, &strings)));
            self.show_results(ui, results);
        });
        Ok(())
    }

    fn here(&self, strings: &Strings<'_>) -> Option<Spot> {
        let at = self.last_location()?;
        let name = strings.invoke_your_location().into();
        Some(Spot { kind: SpotKind::Here, ..Spot::named(name, String::new(), at) })
    }

    fn search_world(&self) {
        let text = self.ui.upgrade().map(|ui| ui.global::<Explore>().get_query().trim().to_owned());
        let Some(text) = text.filter(|text| !text.is_empty()) else { return };
        let near = self.view().filter(|(_, zoom)| *zoom >= REGION).map(|(bounds, _)| bounds.center());
        self.ask(Query::Text { text, near }, Self::show_found);
    }

    fn show_found(&self, found: Vec<Spot>) {
        self.with_ui(|ui| {
            let mut results: Vec<_> =
                self.explore.results.borrow().iter().filter(|spot| spot.saved.is_some()).cloned().collect();
            results.extend(found);
            self.show_results(ui, results);
        });
    }

    fn around(&self, index: i32) {
        let kind = usize::try_from(index).ok().and_then(|index| Kind::ALL.get(index));
        let (Some(kind), Some((area, _))) = (kind, self.view()) else { return };
        self.stop_following();
        self.explore.place.take();
        self.show_finds(Vec::new());
        self.show_panel(Panel::Finds);
        self.ask(Query::Around { kind: *kind, area }, |controller, found| {
            controller.show_finds(found);
            controller.show_panel(Panel::Finds);
        });
    }

    /// Asks the search service. Its answer counts unless something newer was
    /// asked, or the question was given up.
    fn ask(&self, query: Query, then: fn(&Self, Vec<Spot>)) {
        let number = self.explore.search.get() + 1;
        self.explore.search.set(number);
        self.with_ui(|ui| {
            ui.global::<Explore>().set_busy(true);
            ui.global::<Explore>().set_trouble(ExploreTrouble::None);
        });
        let client = Arc::clone(&self.explore.client);
        std::thread::spawn(move || {
            let answer = client.search(&query);
            let _ = slint::invoke_from_event_loop(move || {
                with_controller(|controller| {
                    if controller.explore.search.get() != number {
                        return;
                    }
                    let (found, trouble) = match answer {
                        Ok(found) if found.is_empty() => (found, ExploreTrouble::Nothing),
                        Ok(found) => (found, ExploreTrouble::None),
                        Err(error) => {
                            tracing::warn!(%error, "search failed");
                            (Vec::new(), trouble_of(&error))
                        }
                    };
                    controller.with_ui(|ui| {
                        ui.global::<Explore>().set_busy(false);
                        ui.global::<Explore>().set_trouble(trouble);
                    });
                    then(controller, found.into_iter().map(Spot::from).collect());
                });
            });
        });
    }

    fn show_results(&self, ui: &App, results: Vec<Spot>) {
        ui.global::<Explore>().set_results(self.items(ui, &results));
        self.explore.results.replace(results);
    }

    fn show_finds(&self, finds: Vec<Spot>) {
        self.with_ui(|ui| ui.global::<Explore>().set_finds(self.items(ui, &finds)));
        self.with_map(|map| map.show_finds(finds.iter().map(|spot| spot.at).collect()));
        self.explore.finds.replace(finds);
    }

    fn items(&self, ui: &App, spots: &[Spot]) -> ModelRc<SpotItem> {
        let strings = ui.global::<Strings>();
        let items: Vec<_> = spots.iter().map(|spot| self.item(spot, &strings)).collect();
        ModelRc::new(VecModel::from(items))
    }

    fn item(&self, spot: &Spot, strings: &Strings<'_>) -> SpotItem {
        let here = spot.kind == SpotKind::Here;
        let distance = self.last_location().filter(|_| !here).map(|from| from.metres_to(spot.at));
        SpotItem {
            title: spot.name.as_str().into(),
            detail: spot.detail.as_str().into(),
            distance: distance.map_or_else(Default::default, |metres| distance_text(metres, strings)),
            saved: spot.saved.is_some(),
            here,
        }
    }

    fn choose(&self, index: i32) {
        let Some(spot) = nth(&self.explore.results, index) else { return };
        let Some(ui) = self.ui.upgrade() else { return };
        let explore = ui.global::<Explore>();
        explore.set_searching(false);
        self.explore.search.set(self.explore.search.get() + 1);
        match explore.get_search_for() {
            SearchFor::Place => {
                self.show_finds(Vec::new());
                self.open_spot(spot, true);
            }
            SearchFor::Start => {
                self.explore.start.replace(Some(spot));
                self.update_route();
            }
            SearchFor::End => {
                self.explore.end.replace(Some(spot));
                self.update_route();
            }
        }
    }

    fn choose_find(&self, index: i32) {
        if let Some(spot) = nth(&self.explore.finds, index) {
            self.open_spot(spot, true);
        }
    }

    // MARK: The card of a place

    fn open_spot(&self, spot: Spot, go_there: bool) {
        self.with_ui(|ui| ui.global::<Explore>().set_place(self.item(&spot, &ui.global::<Strings>())));
        if go_there {
            self.stop_following();
            let places = spot.area.map_or_else(|| vec![spot.at], |area| vec![area.south_west, area.north_east]);
            self.fit(places, 230.0);
        }
        self.explore.place.replace(Some(spot));
        self.show_panel(Panel::Place);
    }

    pub(crate) fn open_saved(&self, place: SavedPlace) {
        if let Some(ui) = self.ui.upgrade() {
            self.explore.start.take();
            self.explore.end.take();
            self.show_finds(Vec::new());
            self.open_spot(Spot::saved(place, &ui.global::<Strings>()), true);
        }
    }

    pub(crate) fn map_pressed(&self, at: Coordinate) {
        let Some(ui) = self.ui.upgrade() else { return };
        let name = ui.global::<Strings>().invoke_dropped_pin().into();
        let pin = Spot { kind: SpotKind::Pin, ..Spot::named(name, position_text(at), at) };
        if ui.global::<Explore>().get_panel() == Panel::Route {
            // It is the end that is still missing, if one is.
            let missing = [&self.explore.start, &self.explore.end].into_iter().find(|end| end.borrow().is_none());
            if let Some(missing) = missing {
                missing.replace(Some(pin));
                self.update_route();
            }
        } else {
            self.open_spot(pin, false);
        }
    }

    pub(crate) fn map_tapped(&self, tap: Tap) -> Result<(), Failure> {
        let Some(ui) = self.ui.upgrade() else { return Ok(()) };
        let panel = ui.global::<Explore>().get_panel();
        if panel == Panel::Route {
            return Ok(());
        }
        let strings = ui.global::<Strings>();
        let mut spots = self.explore.finds.borrow().clone();
        spots.extend(self.storage.places()?.into_iter().map(|place| Spot::saved(place, &strings)));
        let touched = spots
            .into_iter()
            .map(|spot| (tap.at.metres_to(spot.at), spot))
            .filter(|(metres, _)| *metres <= tap.metres)
            .min_by(|(a, _), (b, _)| a.total_cmp(b));
        if let Some((_, spot)) = touched {
            self.open_spot(spot, false);
        } else if let Some((name, at)) = tap.label {
            self.open_spot(Spot::named(name, position_text(at), at), false);
        } else if panel == Panel::Place {
            self.close_panel();
        }
        Ok(())
    }

    fn toggle_saved(&self) -> Result<(), Failure> {
        let Some(spot) = self.explore.place.borrow().clone() else { return Ok(()) };
        if let Some(id) = spot.saved {
            self.storage.delete_place(id)?;
            self.refresh_places()?;
            self.open_spot(Spot { saved: None, detail: position_text(spot.at), ..spot }, false);
        } else if spot.kind == SpotKind::Pin {
            self.name_place(spot.at);
        } else {
            let name: String = spot.name.chars().take(SavedPlace::MAX_NAME_CHARS).collect();
            let place = SavedPlace::new(&name, spot.at, now_ms())?;
            self.storage.save_place(&place)?;
            self.refresh_places()?;
            self.open_spot(Spot { saved: Some(place.id), ..spot }, false);
        }
        Ok(())
    }

    /// A pin got its name, or a place was deleted somewhere else.
    pub(crate) fn place_changed(&self, id: PlaceId, now: Option<&SavedPlace>) {
        let Some(spot) = self.explore.place.borrow().clone() else { return };
        match now {
            Some(place) if spot.at == place.position => {
                let named = Spot { name: place.name.clone(), saved: Some(id), kind: SpotKind::Named, ..spot };
                self.open_spot(named, false);
            }
            None if spot.saved == Some(id) => {
                self.explore.place.take();
                self.show_panel(Panel::None);
            }
            _ => {}
        }
    }

    fn show_panel(&self, panel: Panel) {
        self.with_ui(|ui| ui.global::<Explore>().set_panel(panel));
        let focus = self.explore.place.borrow().as_ref().filter(|_| panel == Panel::Place).map(|spot| spot.at);
        self.with_map(|map| {
            map.show_focus(focus);
            if panel != Panel::Route {
                map.show_route(None);
                map.show_finds(self.explore.finds.borrow().iter().map(|spot| spot.at).collect());
            }
        });
    }

    /// Goes back to what was open before.
    fn close_panel(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let has_finds = !self.explore.finds.borrow().is_empty();
        let next = match ui.global::<Explore>().get_panel() {
            Panel::Route => {
                self.explore.route.set(self.explore.route.get() + 1);
                self.explore.start.take();
                self.explore.end.take();
                if self.explore.place.borrow().is_some() { Panel::Place } else { Panel::None }
            }
            Panel::Place => {
                self.explore.place.take();
                if has_finds { Panel::Finds } else { Panel::None }
            }
            Panel::Finds | Panel::None => {
                self.explore.search.set(self.explore.search.get() + 1);
                ui.global::<Explore>().set_busy(false);
                self.show_finds(Vec::new());
                Panel::None
            }
        };
        self.show_panel(next);
    }

    // MARK: The way between two places

    fn directions(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        self.stop_following();
        self.explore.end.replace(self.explore.place.borrow().clone());
        self.explore.start.replace(self.here(&ui.global::<Strings>()));
        self.show_panel(Panel::Route);
        self.update_route();
    }

    fn swap_ends(&self) {
        self.explore.start.swap(&self.explore.end);
        self.update_route();
    }

    fn set_mode(&self, mode: TravelMode) {
        self.with_ui(|ui| ui.global::<Explore>().set_mode(mode));
        self.update_route();
    }

    fn update_route(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let explore = ui.global::<Explore>();
        let number = self.explore.route.get() + 1;
        self.explore.route.set(number);
        let name = |end: &RefCell<Option<Spot>>| end.borrow().as_ref().map(|spot| spot.name.as_str().into());
        explore.set_start(name(&self.explore.start).unwrap_or_default());
        explore.set_end(name(&self.explore.end).unwrap_or_default());
        explore.set_straight("".into());
        explore.set_distance("".into());
        explore.set_time("".into());
        explore.set_routing(false);
        explore.set_route_trouble(ExploreTrouble::None);
        let at = |end: &RefCell<Option<Spot>>| end.borrow().as_ref().map(|spot| spot.at);
        let ends = (at(&self.explore.start), at(&self.explore.end));
        self.with_map(|map| {
            map.show_finds(ends.0.into_iter().collect());
            map.show_focus(ends.1);
        });
        let (Some(from), Some(to)) = ends else {
            self.with_map(|map| map.show_route(None));
            return;
        };
        // The straight line is there at once, and stays if there is no other.
        explore.set_straight(distance_text(from.metres_to(to), &ui.global::<Strings>()));
        self.with_map(|map| map.show_route(Some(DrawnRoute { line: vec![from, to], on_roads: false })));
        self.fit(vec![from, to], 270.0);

        let mode = match explore.get_mode() {
            TravelMode::Drive => Mode::Drive,
            TravelMode::Cycle => Mode::Cycle,
            TravelMode::Walk => Mode::Walk,
        };
        let known = self.explore.routes.borrow().iter().find_map(|known| {
            (known.mode == mode && known.from == from && known.to == to).then(|| known.route.clone())
        });
        if let Some(route) = known {
            self.show_route(&route);
            return;
        }
        if ui.get_offline() {
            explore.set_route_trouble(ExploreTrouble::Unreachable);
            return;
        }
        explore.set_routing(true);
        let client = Arc::clone(&self.explore.client);
        std::thread::spawn(move || {
            let answer = client.route(mode, from, to);
            let _ = slint::invoke_from_event_loop(move || {
                with_controller(|controller| controller.route_found(number, mode, (from, to), answer));
            });
        });
    }

    fn route_found(
        &self,
        number: u64,
        mode: Mode,
        (from, to): (Coordinate, Coordinate),
        answer: Result<Route, GeoClientError>,
    ) {
        if let Ok(route) = &answer {
            let mut routes = self.explore.routes.borrow_mut();
            if routes.len() == ROUTES {
                routes.remove(0);
            }
            routes.push(KnownRoute { mode, from, to, route: route.clone() });
        }
        if self.explore.route.get() != number {
            return;
        }
        self.with_ui(|ui| ui.global::<Explore>().set_routing(false));
        match answer {
            Ok(route) => self.show_route(&route),
            Err(error) => {
                tracing::warn!(%error, "no route");
                self.with_ui(|ui| ui.global::<Explore>().set_route_trouble(trouble_of(&error)));
            }
        }
    }

    fn show_route(&self, route: &Route) {
        self.with_ui(|ui| {
            let strings = ui.global::<Strings>();
            ui.global::<Explore>().set_distance(distance_text(route.metres, &strings));
            ui.global::<Explore>().set_time(time_text(route.seconds, &strings));
        });
        self.with_map(|map| map.show_route(Some(DrawnRoute { line: route.line.clone(), on_roads: true })));
        self.fit(route.line.clone(), 270.0);
    }

    fn fit(&self, places: Vec<Coordinate>, bottom: f64) {
        self.with_map(|map| map.fit(places, Margins { top: 190.0, bottom, sides: 76.0 }));
    }

    pub(crate) fn go_to_map(&self) -> Result<(), Failure> {
        self.with_ui(|ui| {
            ui.global::<Explore>().set_searching(false);
            ui.set_page(Page::Map);
        });
        self.start_map()
    }
}

fn nth(spots: &RefCell<Vec<Spot>>, index: i32) -> Option<Spot> {
    usize::try_from(index).ok().and_then(|index| spots.borrow().get(index).cloned())
}

fn trouble_of(error: &GeoClientError) -> ExploreTrouble {
    match error {
        GeoClientError::NoRoute => ExploreTrouble::NoRoute,
        GeoClientError::Busy => ExploreTrouble::Busy,
        _ => ExploreTrouble::Unreachable,
    }
}

/// Every word of the query is somewhere in the name.
fn matches(name: &str, query: &str) -> bool {
    let name = name.to_lowercase();
    query.to_lowercase().split_whitespace().all(|word| name.contains(word))
}

fn distance_text(metres: f64, strings: &Strings<'_>) -> slint::SharedString {
    match distance(metres) {
        Distance::Metres(metres) => strings.invoke_metres(metres),
        Distance::Kilometres(kilometres) => strings.invoke_kilometres(kilometres.into()),
    }
}

#[derive(Debug, PartialEq)]
enum Distance {
    Metres(i32),
    Kilometres(String),
}

/// As exact as it helps: 40 m, 1.2 km, 340 km.
fn distance(metres: f64) -> Distance {
    let tens = (metres / 10.0).round() * 10.0;
    if tens < 1000.0 {
        Distance::Metres(tens as i32)
    } else if metres < 99_950.0 {
        Distance::Kilometres(format!("{:.1}", metres / 1000.0))
    } else {
        Distance::Kilometres(format!("{:.0}", metres / 1000.0))
    }
}

fn time_text(seconds: f64, strings: &Strings<'_>) -> slint::SharedString {
    let minutes = (seconds / 60.0).round().max(1.0) as i32;
    if minutes < 60 { strings.invoke_minutes(minutes) } else { strings.invoke_hours(minutes / 60, minutes % 60) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_are_as_exact_as_it_helps() {
        let kilometres = |text: &str| Distance::Kilometres(text.into());
        assert_eq!(distance(0.0), Distance::Metres(0));
        assert_eq!(distance(44.0), Distance::Metres(40));
        assert_eq!(distance(994.0), Distance::Metres(990));
        assert_eq!(distance(996.0), kilometres("1.0"));
        assert_eq!(distance(15_166.9), kilometres("15.2"));
        assert_eq!(distance(99_960.0), kilometres("100"));
        assert_eq!(distance(343_556.0), kilometres("344"));
    }

    #[test]
    fn every_word_has_to_be_in_the_name() {
        assert!(matches("Calangute Beach", ""));
        assert!(matches("Calangute Beach", "beach cal"));
        assert!(!matches("Calangute Beach", "beach baga"));
    }
}
