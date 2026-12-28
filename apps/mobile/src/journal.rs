//! The travel journal: memories with photos, the places someone has been to,
//! and a trip in numbers. All of it comes from what people entered.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;

use jiff::civil::Date;
use mm_domain::{
    Coordinate, FileId, Memory, MemoryId, MemoryPlace, PlaceKind, Trip, Visit, places_visited, spent, straight_way,
};
use slint::{ComponentHandle, SharedString};

use crate::app::{Controller, Failure, now_ms, on};
use crate::explore::{Spot, distance_text};
use crate::keepsakes::{Taken, system};
use crate::trips::{Refusal, date, long_date, model, money, today, ui_date};
use crate::{
    App, FactItem, FileTrouble, Form, Journal, MemoryForm, MemoryItem, Page, Problem, SearchFor, Strings, Trips,
    VisitItem,
};

/// Each has a photo in memory, so a long journal opens in parts.
const PART: usize = 12;
/// What `Journal.album` says for the highlights.
const HIGHLIGHTS: i32 = -2;

#[derive(Default)]
pub(crate) struct JournalState {
    /// How many more parts are shown.
    parts: Cell<usize>,
    viewed: Cell<Option<MemoryId>>,
    places: RefCell<Vec<Visit>>,
    /// The picker is open for the form.
    picking: Cell<bool>,
    /// Those of the form, and what of them isn't saved yet.
    photos: RefCell<Vec<FileId>>,
    added: RefCell<Vec<FileId>>,
    place: Cell<Option<Coordinate>>,
}

pub(crate) fn connect(ui: &App, controller: &Rc<Controller>) {
    let journal = ui.global::<Journal>();
    journal.on_show(on!(controller, c, || {
        c.forget_filters();
        c.report(c.refresh_journal());
        c.with_ui(|ui| ui.global::<Journal>().set_open(true));
    }));
    journal.on_leave(on!(controller, c, || c.leave_journal()));
    journal.on_changed_filter(on!(controller, c, || {
        c.journal.parts.set(0);
        c.report(c.refresh_journal());
    }));
    journal.on_show_more(on!(controller, c, || {
        c.journal.parts.set(c.journal.parts.get() + 1);
        c.report(c.refresh_journal());
    }));
    journal.on_new(on!(controller, c, || c.report(c.new_memory())));
    journal.on_view_memory(on!(controller, c, |id| c.report(c.view_memory(&id))));
    journal.on_edit(on!(controller, c, || c.report(c.edit_memory())));
    journal.on_save(on!(controller, c, || c.submit(Controller::save_memory)));
    journal.on_cancel(on!(controller, c, || c.cancel_memory()));
    journal.on_delete(on!(controller, c, || c.report(c.delete_memory())));
    journal.on_set_highlight(on!(controller, c, |highlight| c.report(c.set_highlight(highlight))));
    journal.on_take_photos(on!(controller, c, || c.take_photos()));
    journal.on_remove_photo(on!(controller, c, |id| c.report(c.remove_photo(&id))));
    journal.on_first_photo(on!(controller, c, |id| c.report(c.put_first(&id))));
    journal.on_find_place(on!(controller, c, || c.report(c.open_search(SearchFor::Memory))));
    journal.on_clear_place(on!(controller, c, || {
        c.journal.place.set(None);
        c.change_memory_form(|form| {
            form.has_place = false;
            form.place = SharedString::default();
        });
    }));
    journal.on_open_photo(on!(controller, c, |at| c.report(c.open_photo(at))));
    journal.on_show_memory(on!(controller, c, || c.report(c.show_memory_on_map())));
    journal.on_show_visit(on!(controller, c, |at| c.report(c.show_visit(at))));
}

impl Controller {
    // MARK: Showing

    pub(crate) fn forget_journal_filters(&self) {
        self.journal.parts.set(0);
        self.with_ui(|ui| {
            let journal = ui.global::<Journal>();
            journal.set_query(SharedString::default());
            journal.set_album(-1);
            journal.set_view(crate::JournalView::Memories);
        });
    }

    pub(crate) fn refresh_journal(&self) -> Result<(), Failure> {
        let Some(ui) = self.ui.upgrade() else { return Ok(()) };
        let (strings, journal) = (ui.global::<Strings>(), ui.global::<Journal>());
        let here = self.trip.get();
        let mut trips = self.storage.trips()?;
        let mut all = self.storage.memories()?;
        let viewed = all.iter().find(|memory| Some(memory.id) == self.journal.viewed.get()).cloned();
        if let Some(here) = here {
            all.retain(|memory| memory.trip == Some(here));
            trips.retain(|trip| trip.id == here);
        }
        journal.set_total(all.len() as i32);

        let albums: BTreeSet<_> =
            all.iter().map(|memory| memory.album.as_str()).filter(|name| !name.is_empty()).collect();
        let albums: Vec<_> = albums.into_iter().map(SharedString::from).collect();
        journal.set_has_highlights(all.iter().any(|memory| memory.highlight));
        let (query, album) = (journal.get_query(), journal.get_album());
        let wanted = usize::try_from(album).ok().and_then(|at| albums.get(at)).cloned();
        journal.set_albums(model(albums));

        let item = |memory: &Memory| {
            let cover = memory.photos.first().copied();
            let trip = trips.iter().find(|trip| here.is_none() && Some(trip.id) == memory.trip);
            MemoryItem {
                id: memory.id.to_string().into(),
                title: memory.title.as_str().into(),
                text: memory.text.as_str().into(),
                day: long_date(memory.day, &strings),
                leads: false,
                place: memory.place.as_ref().map(|place| place.name.as_str().into()).unwrap_or_default(),
                trip: trip.map(|trip| trip.name.as_str().into()).unwrap_or_default(),
                album: memory.album.as_str().into(),
                highlight: memory.highlight,
                photos: memory.photos.len() as i32,
                cover_id: cover.map(|id| id.to_string().into()).unwrap_or_default(),
                cover: cover.map(|id| self.small_photo(id)).unwrap_or_default(),
            }
        };
        let listed: Vec<_> = all
            .iter()
            .filter(|memory| match &wanted {
                Some(album) => memory.album == album.as_str(),
                None => album != HIGHLIGHTS || memory.highlight,
            })
            .filter(|memory| memory.matches(&query))
            .collect();
        let shown = PART * (self.journal.parts.get() + 1);
        journal.set_more(listed.len() > shown);
        let listed = &listed[..listed.len().min(shown)];
        journal.set_memories(model(
            listed
                .iter()
                .enumerate()
                .map(|(at, memory)| MemoryItem { leads: at == 0 || listed[at - 1].day != memory.day, ..item(memory) }),
        ));
        // A story is told from its beginning.
        let best: Vec<_> = all.iter().rev().filter(|memory| memory.highlight).take(PART).collect();
        journal.set_highlights(model(best.iter().map(|memory| item(memory))));

        let places = places_visited(self.visits(&trips, &all)?);
        journal.set_places(model(places.iter().map(|place| VisitItem {
            name: place.name.as_str().into(),
            detail: place.day.map(|day| long_date(day, &strings)).unwrap_or_default(),
        })));
        journal.set_facts(model(self.facts(&trips, &all, &places, &strings)?));
        self.journal.places.replace(places);

        if let Some(memory) = &viewed {
            journal.set_memory(item(memory));
            journal.set_photos(model(memory.photos.iter().map(|id| self.photo_item(*id))));
        }

        let mut photos: HashSet<FileId> =
            listed.iter().chain(&best).filter_map(|memory| memory.photos.first().copied()).collect();
        photos.extend(viewed.iter().flat_map(|memory| &memory.photos));
        photos.extend(self.journal.photos.borrow().iter());
        self.load_small(&photos);
        Ok(())
    }

    /// Where memories were, and the stops that someone marked as done.
    fn visits(&self, trips: &[Trip], memories: &[Memory]) -> Result<Vec<Visit>, Failure> {
        let mut visits: Vec<_> = memories
            .iter()
            .filter_map(|memory| {
                let place = memory.place.clone()?;
                Some(Visit { name: place.name, position: place.position, day: Some(memory.day) })
            })
            .collect();
        for trip in trips {
            visits.extend(self.storage.activities(trip.id)?.into_iter().filter(|stop| stop.done).filter_map(|stop| {
                let name = if stop.place_name.is_empty() { stop.title } else { stop.place_name };
                Some(Visit { name, position: stop.place?, day: stop.day })
            }));
        }
        Ok(visits)
    }

    fn facts(
        &self,
        trips: &[Trip],
        memories: &[Memory],
        places: &[Visit],
        strings: &Strings<'_>,
    ) -> Result<Vec<FactItem>, Failure> {
        let one = self.trip.get().is_some();
        let names = strings.get_facts();
        let name = |at: usize| slint::Model::row_data(&names, at).unwrap_or_default();
        let count = |at: usize, count: usize| FactItem { name: name(at), value: count.to_string().into() };
        let begun = trips.iter().filter(|trip| trip.start <= today()).count();
        let mut facts = Vec::new();
        if !one {
            facts.push(count(0, begun));
        }
        facts.push(count(1, days_away(trips, today())));
        facts.push(count(2, places.len()));
        facts.push(count(3, memories.len()));
        facts.push(count(4, memories.iter().map(|memory| memory.photos.len()).sum()));
        if one {
            if places.len() > 1 {
                facts.push(FactItem { name: name(5), value: distance_text(straight_way(places), strings) });
            }
            for trip in trips {
                for (currency, categories) in spent(&self.storage.expenses(trip.id)?) {
                    facts.push(FactItem { name: name(6), value: money(currency, categories.values().sum()) });
                }
            }
        }
        Ok(facts)
    }

    fn viewed_memory(&self) -> Result<Option<Memory>, Failure> {
        let id = self.journal.viewed.get();
        Ok(self.storage.memories()?.into_iter().find(|memory| Some(memory.id) == id))
    }

    fn view_memory(&self, id: &str) -> Result<(), Failure> {
        self.journal.viewed.set(Some(id.parse()?));
        self.refresh_journal()?;
        self.with_ui(|ui| ui.global::<Journal>().set_viewing(true));
        Ok(())
    }

    fn open_photo(&self, at: i32) -> Result<(), Failure> {
        if let Some(memory) = self.viewed_memory()? {
            self.view_photos(memory.photos, at);
        }
        Ok(())
    }

    fn set_highlight(&self, highlight: bool) -> Result<(), Failure> {
        if let Some(memory) = self.viewed_memory()? {
            self.storage.save_memory(&Memory { highlight, ..memory })?;
        }
        self.refresh_journal()
    }

    fn leave_journal(&self) {
        self.journal.viewed.set(None);
        self.with_ui(|ui| {
            let journal = ui.global::<Journal>();
            journal.set_viewing(false);
            journal.set_open(false);
        });
    }

    fn show_memory_on_map(&self) -> Result<(), Failure> {
        let place = self.viewed_memory()?.and_then(|memory| memory.place);
        place.map_or(Ok(()), |place| self.show_on_map(place.name, place.position))
    }

    fn show_visit(&self, at: i32) -> Result<(), Failure> {
        let place = usize::try_from(at).ok().and_then(|at| self.journal.places.borrow().get(at).cloned());
        place.map_or(Ok(()), |place| self.show_on_map(place.name, place.position))
    }

    fn show_on_map(&self, name: String, at: Coordinate) -> Result<(), Failure> {
        self.leave_journal();
        self.close_trip();
        self.go_to_map()?;
        self.open_stop(Spot::of_stop(name, String::new(), PlaceKind::Other, at));
        Ok(())
    }

    // MARK: The form

    fn change_memory_form(&self, change: impl FnOnce(&mut MemoryForm)) {
        self.with_ui(|ui| {
            let journal = ui.global::<Journal>();
            let mut form = journal.get_form();
            change(&mut form);
            journal.set_form(form);
        });
    }

    fn open_memory_form(&self, form: MemoryForm, photos: Vec<FileId>, place: Option<Coordinate>) {
        self.journal.photos.replace(photos);
        self.journal.added.take();
        self.journal.place.set(place);
        self.show_form_photos(FileTrouble::None);
        self.with_ui(|ui| ui.global::<Journal>().set_form(form));
        self.open_form(Form::Memory, |_| {});
    }

    fn new_memory(&self) -> Result<(), Failure> {
        // Outside a trip it is most likely about the one that is on.
        let trip = match self.current_trip()? {
            Some(trip) => Some(trip),
            None => trip_on(&self.storage.trips()?, today()),
        };
        let day = trip.as_ref().map_or_else(today, |trip| today().clamp(trip.start, trip.end));
        let form = MemoryForm {
            day: ui_date(day),
            trip: self.offer_trips(trip.map(|trip| trip.id))?,
            ..MemoryForm::default()
        };
        self.open_memory_form(form, Vec::new(), None);
        Ok(())
    }

    fn edit_memory(&self) -> Result<(), Failure> {
        let Some(memory) = self.viewed_memory()? else { return Ok(()) };
        let form = MemoryForm {
            id: memory.id.to_string().into(),
            title: memory.title.into(),
            text: memory.text.into(),
            day: ui_date(memory.day),
            has_place: memory.place.is_some(),
            place: memory.place.as_ref().map(|place| place.name.as_str().into()).unwrap_or_default(),
            album: memory.album.into(),
            highlight: memory.highlight,
            trip: self.offer_trips(memory.trip)?,
        };
        self.open_memory_form(form, memory.photos, memory.place.map(|place| place.position));
        Ok(())
    }

    fn show_form_photos(&self, trouble: FileTrouble) {
        let photos = self.journal.photos.borrow().clone();
        self.with_ui(|ui| {
            let journal = ui.global::<Journal>();
            journal.set_form_photos(model(photos.iter().map(|id| self.photo_item(*id))));
            journal.set_taking(self.journal.picking.get());
            journal.set_trouble(trouble);
        });
    }

    fn take_photos(&self) {
        self.journal.picking.set(true);
        self.show_form_photos(FileTrouble::None);
        if let Err(error) = system::take_files(true) {
            tracing::warn!(%error, "photos");
            self.journal.picking.set(false);
            self.show_form_photos(FileTrouble::Failed);
        }
    }

    pub(crate) fn photos_taken(&self, taken: Vec<Taken>, trouble: FileTrouble) {
        let asked = self.journal.picking.replace(false);
        let has_form = self.ui.upgrade().is_some_and(|ui| ui.global::<Trips>().get_form() == Form::Memory);
        if !has_form {
            if asked || taken.is_empty() {
                // The form was closed in the meantime.
                taken.iter().for_each(|taken| drop(self.files.delete_photo(taken.file.id)));
                return;
            }
            // Android ended the app behind the picker, and the form with it.
            self.with_ui(|ui| {
                ui.set_page(Page::Trips);
                ui.global::<Journal>().set_open(true);
            });
            self.report(self.new_memory());
        }
        let first = self.journal.photos.borrow().is_empty();
        if let Some(day) = taken.iter().filter_map(|taken| taken.day).min().filter(|_| first) {
            self.report(self.photo_tells_day(day));
        }
        self.journal.added.borrow_mut().extend(taken.iter().map(|taken| taken.file.id));
        self.journal.photos.borrow_mut().extend(taken.iter().map(|taken| taken.file.id));
        self.show_form_photos(trouble);
        self.report(self.refresh_journal());
    }

    /// A new memory is of the day when its first photo was taken, and of the
    /// trip that was on.
    fn photo_tells_day(&self, day: Date) -> Result<(), Failure> {
        let trips = self.storage.trips()?;
        self.change_memory_form(|form| {
            if form.id.is_empty() {
                form.day = ui_date(day);
                if self.trip.get().is_none() {
                    form.trip = trip_on(&trips, day).map_or(0, |trip| self.place_of_offered(trip.id));
                }
            }
        });
        Ok(())
    }

    fn remove_photo(&self, id: &str) -> Result<(), Failure> {
        let id: FileId = id.parse()?;
        self.journal.photos.borrow_mut().retain(|photo| *photo != id);
        // One that is saved goes with the form, and comes back without it.
        if self.journal.added.borrow().contains(&id) {
            self.journal.added.borrow_mut().retain(|added| *added != id);
            self.files.delete_photo(id)?;
        }
        self.show_form_photos(FileTrouble::None);
        Ok(())
    }

    fn put_first(&self, id: &str) -> Result<(), Failure> {
        let id: FileId = id.parse()?;
        self.journal.photos.borrow_mut().sort_by_key(|photo| *photo != id);
        self.show_form_photos(FileTrouble::None);
        Ok(())
    }

    /// Where the trip of the form is, to look for a place there first.
    pub(crate) fn around_the_memory(&self) -> Option<Coordinate> {
        let form = self.ui.upgrade()?.global::<Journal>().get_form();
        let trip = self.offered_trip(form.trip)?;
        let day = date(&form.day);
        let plan = self.storage.activities(trip).ok()?;
        let of_the_day = plan.iter().filter(|activity| activity.day == day);
        of_the_day.chain(&plan).find_map(|activity| activity.place)
    }

    pub(crate) fn memory_place_found(&self, spot: &Spot) {
        self.journal.place.set(Some(spot.at));
        self.change_memory_form(|form| {
            form.has_place = true;
            form.place = spot.name.as_str().into();
        });
    }

    fn cancel_memory(&self) {
        for id in self.journal.added.take() {
            self.report(self.files.delete_photo(id).map_err(Failure::from));
        }
        self.journal.photos.take();
        self.with_ui(|ui| ui.global::<Trips>().set_form(Form::None));
    }

    fn save_memory(&self, _trips: &Trips<'_>) -> Result<(), Refusal> {
        if self.journal.picking.get() {
            return Err(Problem::Waiting.into());
        }
        let ui = self.ui.upgrade().ok_or(Problem::Failed)?;
        let form = ui.global::<Journal>().get_form();
        let old = match form.id.as_str() {
            "" => None,
            id => self.storage.memories()?.into_iter().find(|memory| memory.id.to_string() == id),
        };
        let place = self.journal.place.get().filter(|_| form.has_place);
        let memory = Memory {
            id: old.as_ref().map_or_else(MemoryId::generate, |old| old.id),
            trip: self.offered_trip(form.trip),
            day: date(&form.day).ok_or(Problem::Dates)?,
            title: form.title.trim().into(),
            text: form.text.trim().into(),
            place: place.map(|position| MemoryPlace { name: form.place.chars().take(120).collect(), position }),
            highlight: form.highlight,
            album: form.album.trim().into(),
            created_at_ms: old.as_ref().map_or_else(now_ms, |old| old.created_at_ms),
            photos: self.journal.photos.borrow().clone(),
        };
        memory.validate()?;
        self.storage.save_memory(&memory)?;
        for id in old.iter().flat_map(|old| &old.photos).filter(|old| !memory.photos.contains(old)) {
            self.report(self.files.delete_photo(*id).map_err(Failure::from));
        }
        self.journal.added.take();
        self.journal.photos.take();
        Ok(())
    }

    fn delete_memory(&self) -> Result<(), Failure> {
        if let Some(memory) = self.viewed_memory()? {
            self.storage.delete_memory(memory.id)?;
            memory.photos.iter().try_for_each(|id| self.files.delete_photo(*id))?;
        }
        self.journal.viewed.set(None);
        self.with_ui(|ui| {
            let journal = ui.global::<Journal>();
            journal.set_deleting(false);
            journal.set_viewing(false);
        });
        self.refresh_journal()
    }
}

/// The trip that this day is part of. Of several, the one that began last.
fn trip_on(trips: &[Trip], day: Date) -> Option<Trip> {
    trips
        .iter()
        .filter(|trip| !trip.archived && (trip.start..=trip.end).contains(&day))
        .max_by_key(|t| t.start)
        .cloned()
}

/// The days on trips until today. One that two trips share counts once.
fn days_away(trips: &[Trip], today: Date) -> usize {
    trips.iter().flat_map(Trip::dates).filter(|day| *day <= today).collect::<BTreeSet<_>>().len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use mm_domain::TripId;

    fn trip(name: &str, start: Date, end: Date) -> Trip {
        Trip {
            id: TripId::generate(),
            name: name.into(),
            description: String::new(),
            start,
            end,
            currency: "INR".parse().unwrap(),
            budget: None,
            archived: false,
            created_at_ms: 0,
        }
    }

    #[test]
    fn a_shared_day_counts_once_and_days_to_come_dont() {
        let trips = [
            trip("Goa", date(2027, 2, 27), date(2027, 3, 2)),
            trip("Hampi", date(2027, 3, 2), date(2027, 3, 6)),
            trip("Delhi", date(2027, 5, 1), date(2027, 5, 9)),
        ];
        assert_eq!(days_away(&trips, date(2027, 3, 4)), 6);
        assert_eq!(days_away(&trips, date(2027, 1, 1)), 0);
        assert_eq!(trip_on(&trips, date(2027, 3, 2)).unwrap().name, "Hampi");
        assert_eq!(trip_on(&trips, date(2027, 4, 2)), None);
    }
}
