//! The search, the card of a place, and the way between two. What is saved is
//! found on the phone. Only a search of the world and a route by road need the
//! network, and both start with a press of a button.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use mm_domain::{BoundingBox, Coordinate, PlaceId, PlaceKind, SavedPlace};
use mm_geo_client::{FoundPlace, GeoClient, GeoClientError, Query, Route, TravelMode as Mode};
use mm_map_core::{DrawnRoute, Margins, Marker, Tap};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::app::{Controller, Failure, USER_AGENT, now_ms, on, position_text, with_controller};
use crate::markers::{found_marker, kind_at, kind_index, marker};
use crate::{App, Explore, ExploreTrouble, Page, Panel, Scope, SearchFor, SpotItem, Strings, TravelMode};

/// Closer than this the view says what "near" means. Further out it is a whole
/// country, or the world.
const REGION: f64 = 6.0;
/// So many routes stay at hand, to change between ways of travel.
const ROUTES: usize = 12;
/// What the filter "Within 5 km" means.
const NEAR_ME: f64 = 5_000.0;
/// Closer than this, two places with one name are the same.
const SAME: f64 = 60.0;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spot {
    pub(crate) name: String,
    /// Empty if it isn't known.
    pub(crate) address: String,
    list: String,
    pub(crate) at: Coordinate,
    pub(crate) kind: PlaceKind,
    area: Option<BoundingBox>,
    saved: Option<PlaceId>,
    origin: Origin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    Named,
    /// Pressed on the map. It gets a name when it is saved.
    Pin,
    /// Where the phone was when it was chosen.
    Here,
}

impl Spot {
    fn named(name: String, at: Coordinate) -> Self {
        Self {
            name,
            address: String::new(),
            list: String::new(),
            at,
            kind: PlaceKind::Other,
            area: None,
            saved: None,
            origin: Origin::Named,
        }
    }

    fn detail(&self) -> String {
        if self.origin == Origin::Here { String::new() } else { place_detail(&self.list, &self.address, self.at) }
    }

    fn marker(&self) -> Option<Marker> {
        // The blue dot is there already.
        (self.origin != Origin::Here).then(|| marker(self.kind, self.at))
    }
}

impl From<SavedPlace> for Spot {
    fn from(place: SavedPlace) -> Self {
        Self {
            saved: Some(place.id),
            kind: place.kind,
            address: place.address,
            list: place.list,
            ..Self::named(place.name, place.position)
        }
    }
}

impl From<FoundPlace> for Spot {
    fn from(place: FoundPlace) -> Self {
        Self { area: place.area, kind: place.kind, address: place.address, ..Self::named(place.name, place.at) }
    }
}

/// The list that a place is on and its address, or its position.
pub(crate) fn place_detail(list: &str, address: &str, at: Coordinate) -> String {
    match (list, address) {
        ("", "") => position_text(at),
        ("", one) | (one, "") => one.into(),
        (list, address) => format!("{list} · {address}"),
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
    /// What was looked for around, and where.
    around: Cell<Option<(PlaceKind, BoundingBox)>>,
    /// The words that were last sent, so that a filter asks again for them.
    sent: RefCell<Option<String>>,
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
            around: Cell::default(),
            sent: RefCell::default(),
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
    explore.on_filters_changed(on!(controller, c, || c.report(c.filters_changed())));
    explore.on_around(on!(controller, c, |kind| c.around(kind_at(kind))));
    explore.on_around_again(on!(controller, c, || {
        if let Some((kind, _)) = c.explore.around.get() {
            c.around(kind);
        }
    }));
    explore.on_close_finds(on!(controller, c, || c.close_finds()));
    explore.on_choose_find(on!(controller, c, |index| c.choose_find(index)));
    explore.on_close(on!(controller, c, || c.close_panel()));
    explore.on_keep(on!(controller, c, || c.report(c.keep())));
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
            explore.set_filter(-1);
            explore.set_knows_location(self.last_location().is_some());
            // A limit from last time would hide what is looked for now.
            explore.set_scope(Scope::Anywhere);
            explore.set_searching(true);
        });
        self.explore.sent.take();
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
            let kind = self.wanted_kind();
            if query.trim().is_empty() && kind.is_none() && explore.get_search_for() != SearchFor::Place {
                results.extend(self.here(&strings));
            }
            let area = self.wanted_area();
            let fits = |place: &SavedPlace| {
                kind.is_none_or(|kind| kind == place.kind)
                    && area.is_none_or(|area| area.contains(place.position))
                    && matches(&format!("{} {} {}", place.name, place.address, place.list), &query)
            };
            results.extend(places.into_iter().filter(fits).map(Spot::from));
            self.show_results(ui, results);
        });
        Ok(())
    }

    fn wanted_kind(&self) -> Option<PlaceKind> {
        let filter = self.ui.upgrade()?.global::<Explore>().get_filter();
        (filter >= 0).then(|| kind_at(filter))
    }

    fn wanted_area(&self) -> Option<BoundingBox> {
        match self.ui.upgrade()?.global::<Explore>().get_scope() {
            Scope::Anywhere => None,
            Scope::Map => self.view().map(|(bounds, _)| bounds),
            Scope::NearMe => self.last_location().map(|at| BoundingBox::around(at, NEAR_ME)),
        }
    }

    /// Asks the service again only for what was asked for with a button: these
    /// words before, or a kind now.
    fn filters_changed(&self) -> Result<(), Failure> {
        self.typed()?;
        let query = self.ui.upgrade().map(|ui| ui.global::<Explore>().get_query().trim().to_owned());
        let query = query.unwrap_or_default();
        let again = self.explore.sent.borrow().as_deref() == Some(query.as_str());
        if (query.is_empty() && self.wanted_kind().is_some()) || (again && !query.is_empty()) {
            self.search_world();
        }
        Ok(())
    }

    fn here(&self, strings: &Strings<'_>) -> Option<Spot> {
        let at = self.last_location()?;
        Some(Spot { origin: Origin::Here, ..Spot::named(strings.invoke_your_location().into(), at) })
    }

    fn search_world(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let text = ui.global::<Explore>().get_query().trim().to_owned();
        let kind = self.wanted_kind();
        if text.is_empty() && kind.is_none() {
            return;
        }
        let near = match self.view().filter(|(_, zoom)| *zoom >= REGION) {
            Some((bounds, _)) => Some(bounds.center()),
            None => self.last_location(),
        };
        self.explore.sent.replace(Some(text.clone()));
        self.ask(Query { text, kind, area: self.wanted_area(), near }, Self::show_found);
    }

    fn show_found(&self, found: Vec<Spot>) {
        self.with_ui(|ui| {
            let mut results: Vec<_> =
                self.explore.results.borrow().iter().filter(|spot| spot.saved.is_some()).cloned().collect();
            let new: Vec<_> = found.into_iter().filter(|spot| !results.contains(spot)).collect();
            results.extend(new);
            self.show_results(ui, results);
        });
    }

    fn around(&self, kind: PlaceKind) {
        let Some((area, _)) = self.view() else { return };
        self.stop_following();
        self.explore.place.take();
        self.explore.around.set(Some((kind, area)));
        self.with_ui(|ui| {
            ui.global::<Explore>().set_around_kind(kind_index(kind));
            ui.global::<Explore>().set_moved(false);
        });
        self.show_finds(Vec::new());
        self.show_panel(Panel::Finds);
        self.ask(Query { kind: Some(kind), area: Some(area), ..Query::default() }, |controller, mut found| {
            controller.nearest_first(&mut found);
            controller.show_finds(found);
        });
    }

    /// By the distance that the list shows. Where the phone is unknown it shows
    /// none, and the middle of the map counts.
    fn nearest_first(&self, spots: &mut [Spot]) {
        if let Some(from) = self.last_location().or_else(|| self.view().map(|(bounds, _)| bounds.center())) {
            spots.sort_by(|a, b| from.metres_to(a.at).total_cmp(&from.metres_to(b.at)));
        }
    }

    pub(crate) fn view_moved(&self, bounds: BoundingBox) {
        let Some((_, area)) = self.explore.around.get() else { return };
        let reach = |area: BoundingBox| area.center().metres_to(area.north_east);
        let (before, now) = (reach(area), reach(bounds));
        let moved =
            area.center().metres_to(bounds.center()) > before * 0.35 || now > before * 1.6 || now < before / 1.6;
        self.with_ui(|ui| ui.global::<Explore>().set_moved(moved));
    }

    fn close_finds(&self) {
        self.explore.place.take();
        self.explore.around.take();
        self.explore.search.set(self.explore.search.get() + 1);
        self.with_ui(|ui| {
            let explore = ui.global::<Explore>();
            explore.set_busy(false);
            explore.set_moved(false);
            explore.set_around_kind(-1);
        });
        self.show_finds(Vec::new());
        self.show_panel(Panel::None);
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
                    then(controller, controller.recognise(found));
                });
            });
        });
    }

    /// What was found, and in place of what is saved already the saved one.
    fn recognise(&self, found: Vec<FoundPlace>) -> Vec<Spot> {
        let saved = self.storage.places().unwrap_or_default();
        let known = |spot: &Spot| {
            saved.iter().find(|place| place.name == spot.name && place.position.metres_to(spot.at) < SAME).cloned()
        };
        found.into_iter().map(Spot::from).map(|spot| known(&spot).map_or(spot, Spot::from)).collect()
    }

    fn show_results(&self, ui: &App, mut results: Vec<Spot>) {
        if ui.global::<Explore>().get_nearest() {
            self.nearest_first(&mut results);
        }
        ui.global::<Explore>().set_results(self.items(ui, &results));
        self.explore.results.replace(results);
    }

    fn show_finds(&self, finds: Vec<Spot>) {
        self.with_ui(|ui| ui.global::<Explore>().set_finds(self.items(ui, &finds)));
        self.with_map(|map| map.show_finds(found_markers(&finds)));
        self.explore.finds.replace(finds);
    }

    fn items(&self, ui: &App, spots: &[Spot]) -> ModelRc<SpotItem> {
        let strings = ui.global::<Strings>();
        let items: Vec<_> = spots.iter().map(|spot| self.item(spot, &strings)).collect();
        ModelRc::new(VecModel::from(items))
    }

    fn item(&self, spot: &Spot, strings: &Strings<'_>) -> SpotItem {
        let here = spot.origin == Origin::Here;
        let distance = self.last_location().filter(|_| !here).map(|from| from.metres_to(spot.at));
        SpotItem {
            title: spot.name.as_str().into(),
            detail: spot.detail().into(),
            kind: kind_index(spot.kind),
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
        self.explore.start.take();
        self.explore.end.take();
        self.close_finds();
        self.open_spot(place.into(), true);
    }

    pub(crate) fn map_pressed(&self, at: Coordinate) {
        let Some(ui) = self.ui.upgrade() else { return };
        let name = ui.global::<Strings>().invoke_dropped_pin().into();
        let pin = Spot { origin: Origin::Pin, ..Spot::named(name, at) };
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
        let mut spots = self.explore.finds.borrow().clone();
        spots.extend(self.storage.places()?.into_iter().map(Spot::from));
        let touched = spots
            .into_iter()
            .map(|spot| (tap.at.metres_to(spot.at), spot))
            .filter(|(metres, _)| *metres <= tap.metres)
            .min_by(|(a, _), (b, _)| a.total_cmp(b));
        if let Some((_, spot)) = touched {
            self.open_spot(spot, false);
        } else if let Some(label) = tap.label {
            self.open_spot(Spot { kind: label.kind, ..Spot::named(label.name, label.at) }, false);
        } else if panel == Panel::Place {
            self.close_panel();
        }
        Ok(())
    }

    /// Saves what has a name at once, with the icon of its kind. A pin gets its
    /// name first, and what is saved can be changed.
    fn keep(&self) -> Result<(), Failure> {
        let Some(spot) = self.explore.place.borrow().clone() else { return Ok(()) };
        if let Some(id) = spot.saved {
            self.edit_place(&id.to_string())
        } else if spot.origin == Origin::Pin {
            self.name_pin(&spot);
            Ok(())
        } else {
            let name: String = spot.name.chars().take(SavedPlace::MAX_NAME_CHARS).collect();
            let place =
                SavedPlace { kind: spot.kind, address: spot.address, ..SavedPlace::new(&name, spot.at, now_ms())? };
            self.storage.save_place(&place)?;
            self.refresh_places()?;
            self.place_changed(place.id, Some(place));
            Ok(())
        }
    }

    /// A place was saved, changed or deleted, maybe the one on the card.
    pub(crate) fn place_changed(&self, id: PlaceId, now: Option<SavedPlace>) {
        let Some(spot) = self.explore.place.borrow().clone() else { return };
        match now {
            Some(place) if spot.saved == Some(id) || spot.at == place.position => {
                self.open_spot(Spot { area: spot.area, ..place.into() }, false);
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
        let focus = self.explore.place.borrow().as_ref().filter(|_| panel == Panel::Place).and_then(Spot::marker);
        self.with_map(|map| {
            map.show_focus(focus);
            if panel != Panel::Route {
                map.show_route(None);
                map.show_finds(found_markers(&self.explore.finds.borrow()));
            }
        });
    }

    /// Goes back to what was open before.
    fn close_panel(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let has_finds = self.explore.around.get().is_some();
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
            Panel::Finds | Panel::None => return self.close_finds(),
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
        let mark = |end: &RefCell<Option<Spot>>| end.borrow().as_ref().and_then(Spot::marker);
        let ends = (at(&self.explore.start), at(&self.explore.end));
        self.with_map(|map| {
            map.show_finds(mark(&self.explore.start).into_iter().collect());
            map.show_focus(mark(&self.explore.end));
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

fn found_markers(spots: &[Spot]) -> Vec<Marker> {
    spots.iter().map(|spot| found_marker(spot.kind, spot.at)).collect()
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

/// Every word of the query is somewhere in the text.
pub(crate) fn matches(name: &str, query: &str) -> bool {
    let name = name.to_lowercase();
    query.to_lowercase().split_whitespace().all(|word| name.contains(word))
}

pub(crate) fn distance_text(metres: f64, strings: &Strings<'_>) -> slint::SharedString {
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
