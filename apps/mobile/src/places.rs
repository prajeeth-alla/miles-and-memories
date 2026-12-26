//! The saved places: sorted for the page that lists them, and the form that
//! names one, gives it a kind, and puts it on a list.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use mm_domain::{Coordinate, PlaceError, PlaceId, PlaceKind, SavedPlace};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::app::{Controller, Failure, now_ms, on, position_text};
use crate::explore::{Spot, distance_text, matches, place_detail};
use crate::markers::{images, kind_at, kind_index, marker};
use crate::{App, Grouping, KindCount, PlaceForm, PlaceGroup, PlaceItem, Places, Problem, Strings};

const GROUPING: &str = "places-grouping";

#[derive(Default)]
pub(crate) struct PlacesState {
    /// What the form is about. A new one isn't stored yet.
    editing: RefCell<Option<SavedPlace>>,
    /// The person chose the kind, so the name no longer does.
    kind_chosen: Cell<bool>,
}

pub(crate) fn connect(ui: &App, controller: &std::rc::Rc<Controller>) {
    let places = ui.global::<Places>();
    places.on_refresh(on!(controller, c, || c.report(c.list_places())));
    places.on_group(on!(controller, c, |grouping| c.report(c.group_places(grouping))));
    places.on_show(on!(controller, c, |id| c.report(c.show_place(&id))));
    places.on_edit(on!(controller, c, |id| c.report(c.edit_place(&id))));
    places.on_toggle_favourite(on!(controller, c, |id| c.report(c.toggle_favourite(&id))));
    places.on_name_typed(on!(controller, c, || c.name_typed()));
    places.on_pick_kind(on!(controller, c, |kind| c.pick_kind(kind)));
    places.on_save(on!(controller, c, || c.save_place()));
    places.on_delete(on!(controller, c, || c.report(c.delete_place())));
    let kept = controller.storage.setting(GROUPING).ok().flatten();
    places.set_grouping(match kept.as_deref() {
        Some("list") => Grouping::List,
        Some("near") => Grouping::Near,
        Some("new") => Grouping::New,
        _ => Grouping::Kind,
    });
}

impl Controller {
    pub(crate) fn refresh_places(&self) -> Result<(), Failure> {
        let places = self.storage.places()?;
        self.with_ui(|ui| {
            ui.set_storage(ui.global::<Strings>().invoke_place_count(places.len() as i32));
            let items: Vec<_> = places.iter().map(|place| self.place_item(place, &ui.global::<Strings>())).collect();
            ui.set_places(ModelRc::new(VecModel::from(items)));
        });
        self.with_map(|map| map.show_places(places.iter().map(|place| marker(place.kind, place.position)).collect()));
        self.list_places()
    }

    pub(crate) fn dress_map(&self) -> Result<(), Failure> {
        let places = self.storage.places()?;
        self.with_ui(|ui| self.with_map(|map| map.set_marker_images(images(ui))));
        self.with_map(|map| map.show_places(places.iter().map(|place| marker(place.kind, place.position)).collect()));
        Ok(())
    }

    fn place_item(&self, place: &SavedPlace, strings: &Strings<'_>) -> PlaceItem {
        let distance = self.last_location().map(|from| distance_text(from.metres_to(place.position), strings));
        PlaceItem {
            id: place.id.to_string().into(),
            name: place.name.as_str().into(),
            position: position_text(place.position).into(),
            kind: kind_index(place.kind),
            detail: place_detail(&place.list, &place.address, place.position).into(),
            distance: distance.unwrap_or_default(),
            favourite: place.favourite,
        }
    }

    /// Fills the page, as it is sorted and filtered.
    pub(crate) fn list_places(&self) -> Result<(), Failure> {
        let all = self.storage.places()?;
        self.with_ui(|ui| {
            let (page, strings) = (ui.global::<Places>(), ui.global::<Strings>());
            page.set_total(all.len() as i32);
            page.set_knows_location(self.last_location().is_some());
            page.set_lists(ModelRc::new(VecModel::from(lists(&all))));

            let query = page.get_query();
            let mut places = all;
            places.retain(|place| matches(&format!("{} {} {}", place.name, place.address, place.list), &query));
            let counts: Vec<_> = PlaceKind::ALL
                .into_iter()
                .map(|kind| (kind, places.iter().filter(|place| place.kind == kind).count()))
                .filter(|(_, count)| *count > 0)
                .map(|(kind, count)| KindCount { kind: kind_index(kind), count: count as i32 })
                .collect();
            if page.get_filter() >= 0 {
                let kind = kind_at(page.get_filter());
                if counts.iter().any(|count| count.kind == kind_index(kind)) {
                    places.retain(|place| place.kind == kind);
                } else {
                    // The last one of it is gone, and with it the way to turn the filter off.
                    page.set_filter(-1);
                }
            }
            page.set_counts(ModelRc::new(VecModel::from(counts)));

            let from = self.last_location().or_else(|| self.view().map(|(bounds, _)| bounds.center()));
            let groups: Vec<_> = grouped(places, page.get_grouping(), from)
                .into_iter()
                .map(|(title, places)| {
                    let items: Vec<_> = places.iter().map(|place| self.place_item(place, &strings)).collect();
                    let title = match title {
                        Group::Favourites => strings.invoke_favourites(),
                        Group::Kind(kind) => kind_name(ui, kind),
                        Group::List(list) => list.into(),
                        Group::NoList => strings.invoke_no_list(),
                        Group::All => SharedString::default(),
                    };
                    PlaceGroup { title, places: ModelRc::new(VecModel::from(items)) }
                })
                .collect();
            page.set_groups(ModelRc::new(VecModel::from(groups)));
        });
        Ok(())
    }

    fn group_places(&self, grouping: Grouping) -> Result<(), Failure> {
        let kept = match grouping {
            Grouping::Kind => "kind",
            Grouping::List => "list",
            Grouping::Near => "near",
            Grouping::New => "new",
        };
        self.with_ui(|ui| ui.global::<Places>().set_grouping(grouping));
        self.storage.set_setting(GROUPING, kept)?;
        self.list_places()
    }

    fn place(&self, id: &str) -> Result<Option<SavedPlace>, Failure> {
        let id: PlaceId = id.parse()?;
        Ok(self.storage.places()?.into_iter().find(|place| place.id == id))
    }

    fn show_place(&self, id: &str) -> Result<(), Failure> {
        if let Some(place) = self.place(id)? {
            self.go_to_map()?;
            self.open_saved(place);
        }
        Ok(())
    }

    fn toggle_favourite(&self, id: &str) -> Result<(), Failure> {
        if let Some(place) = self.place(id)? {
            self.storage.save_place(&SavedPlace { favourite: !place.favourite, ..place })?;
            self.refresh_places()?;
        }
        Ok(())
    }

    // MARK: The form

    pub(crate) fn name_pin(&self, spot: &Spot) {
        // The name is checked when it is saved.
        let place = SavedPlace {
            id: PlaceId::generate(),
            name: String::new(),
            position: spot.at,
            created_at_ms: now_ms(),
            kind: spot.kind,
            favourite: false,
            list: String::new(),
            address: spot.address.clone(),
        };
        self.places.kind_chosen.set(false);
        self.open_place_form(place, true);
    }

    pub(crate) fn edit_place(&self, id: &str) -> Result<(), Failure> {
        if let Some(place) = self.place(id)? {
            self.places.kind_chosen.set(true);
            self.open_place_form(place, false);
        }
        Ok(())
    }

    fn open_place_form(&self, place: SavedPlace, new: bool) {
        self.with_ui(|ui| {
            let places = ui.global::<Places>();
            places.set_form(PlaceForm {
                id: if new { SharedString::default() } else { place.id.to_string().into() },
                name: place.name.as_str().into(),
                detail: place_detail("", &place.address, place.position).into(),
                kind: kind_index(place.kind),
                list: place.list.as_str().into(),
                favourite: place.favourite,
            });
            places.set_problem(Problem::None);
            places.set_deleting(false);
            places.set_form_open(true);
        });
        self.places.editing.replace(Some(place));
    }

    fn name_typed(&self) {
        if self.places.kind_chosen.get() {
            return;
        }
        self.with_ui(|ui| {
            let mut form = ui.global::<Places>().get_form();
            form.kind = kind_index(PlaceKind::from_name(&form.name));
            ui.global::<Places>().set_form(form);
        });
    }

    fn pick_kind(&self, kind: i32) {
        self.places.kind_chosen.set(true);
        self.with_ui(|ui| {
            let mut form = ui.global::<Places>().get_form();
            form.kind = kind;
            ui.global::<Places>().set_form(form);
        });
    }

    fn save_place(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let Some(old) = self.places.editing.borrow().clone() else { return };
        let places = ui.global::<Places>();
        let form = places.get_form();
        let name = match SavedPlace::checked_name(&form.name) {
            Ok(name) => name,
            Err(PlaceError::EmptyName) => return places.set_problem(Problem::Name),
            Err(PlaceError::NameTooLong) => return places.set_problem(Problem::TooLong),
        };
        let Ok(list) = SavedPlace::checked_list(&form.list) else { return places.set_problem(Problem::TooLong) };
        let place = SavedPlace { name, kind: kind_at(form.kind), list, favourite: form.favourite, ..old };
        if let Err(error) = self.storage.save_place(&place) {
            tracing::warn!(%error, "a place wasn't saved");
            return places.set_problem(Problem::Failed);
        }
        places.set_form_open(false);
        self.report(self.refresh_places());
        self.place_changed(place.id, Some(place));
    }

    fn delete_place(&self) -> Result<(), Failure> {
        let Some(place) = self.places.editing.take() else { return Ok(()) };
        self.storage.delete_place(place.id)?;
        self.with_ui(|ui| ui.global::<Places>().set_form_open(false));
        self.refresh_places()?;
        self.place_changed(place.id, None);
        Ok(())
    }
}

fn kind_name(ui: &App, kind: PlaceKind) -> SharedString {
    use slint::Model;
    ui.global::<crate::Kinds>().get_all().row_data(kind_index(kind) as usize).map(|look| look.many).unwrap_or_default()
}

/// The person's lists, by name.
fn lists(places: &[SavedPlace]) -> Vec<SharedString> {
    let names: std::collections::BTreeSet<_> =
        places.iter().map(|place| place.list.as_str()).filter(|list| !list.is_empty()).collect();
    names.into_iter().map(SharedString::from).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Group {
    Favourites,
    Kind(PlaceKind),
    List(String),
    NoList,
    All,
}

/// Each place is in one group. `places` come newest first.
fn grouped(mut places: Vec<SavedPlace>, grouping: Grouping, from: Option<Coordinate>) -> Vec<(Group, Vec<SavedPlace>)> {
    let mut groups = Vec::new();
    match grouping {
        Grouping::Kind => {
            places.sort_by_cached_key(|place| place.name.to_lowercase());
            let (favourites, rest): (Vec<_>, Vec<_>) = places.into_iter().partition(|place| place.favourite);
            groups.push((Group::Favourites, favourites));
            for kind in PlaceKind::ALL {
                groups.push((Group::Kind(kind), rest.iter().filter(|place| place.kind == kind).cloned().collect()));
            }
        }
        Grouping::List => {
            places.sort_by_cached_key(|place| (!place.favourite, place.name.to_lowercase()));
            let mut lists: BTreeMap<String, Vec<SavedPlace>> = BTreeMap::new();
            for place in places {
                lists.entry(place.list.clone()).or_default().push(place);
            }
            let without = lists.remove("").unwrap_or_default();
            groups.extend(lists.into_iter().map(|(list, places)| (Group::List(list), places)));
            groups.push((Group::NoList, without));
        }
        Grouping::Near => {
            if let Some(from) = from {
                places.sort_by(|a, b| from.metres_to(a.position).total_cmp(&from.metres_to(b.position)));
            }
            groups.push((Group::All, places));
        }
        Grouping::New => groups.push((Group::All, places)),
    }
    groups.retain(|(_, places)| !places.is_empty());
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_place_is_in_one_group() {
        let place = |name: &str, longitude, kind, favourite, list: &str| SavedPlace {
            kind,
            favourite,
            list: list.into(),
            ..SavedPlace::new(name, Coordinate::new(15.0, longitude).unwrap(), 0).unwrap()
        };
        let places = vec![
            place("Zuri", 73.1, PlaceKind::Stay, false, "Goa"),
            place("Fort", 73.3, PlaceKind::Sight, true, ""),
            place("annapurna", 73.2, PlaceKind::Food, false, "Goa"),
            place("Vinayak", 73.4, PlaceKind::Food, true, "Date"),
        ];
        let names = |grouping, from| -> Vec<(Group, Vec<String>)> {
            let groups = grouped(places.clone(), grouping, from);
            groups.into_iter().map(|(group, places)| (group, places.into_iter().map(|p| p.name).collect())).collect()
        };
        let texts = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            names(Grouping::Kind, None),
            [
                (Group::Favourites, texts(&["Fort", "Vinayak"])),
                (Group::Kind(PlaceKind::Stay), texts(&["Zuri"])),
                (Group::Kind(PlaceKind::Food), texts(&["annapurna"])),
            ]
        );
        assert_eq!(
            names(Grouping::List, None),
            [
                (Group::List("Date".into()), texts(&["Vinayak"])),
                (Group::List("Goa".into()), texts(&["annapurna", "Zuri"])),
                (Group::NoList, texts(&["Fort"])),
            ]
        );
        let near = names(Grouping::Near, Some(Coordinate::new(15.0, 73.35).unwrap()));
        assert_eq!(near[0].1[2..], texts(&["annapurna", "Zuri"]));
        assert_eq!(names(Grouping::New, None)[0].1[0], "Zuri");
    }
}
