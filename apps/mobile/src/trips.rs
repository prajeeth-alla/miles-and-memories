//! What the trips' pages show, and what their buttons and forms do.

use std::collections::BTreeMap;
use std::rc::Rc;

use jiff::civil::Date;
use mm_domain::{
    Activity, ActivityId, Category, Conflict, Currency, Expense, ExpenseError, ExpenseId, Member, MemberId, Payment,
    PaymentId, Phase, Role, Trip, TripError, TripId, conflicts, ledger, spent,
};
use mm_expense_engine::{Minor, Split, SplitError, settle};
use mm_offline_storage::{ExpenseChange, StorageError};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::app::{Controller, Failure, now_ms, on, position_text};
use crate::{
    ActivityForm, ActivityItem, App, BalanceItem, BudgetItem, DayItem, ExpenseForm, ExpenseItem, Form, MemberItem,
    PaymentForm, PaymentItem, PersonRow, Problem, SplitKind, Strings, TransferItem, TripForm, TripItem, Trips,
};

const YOUR_NAME: &str = "your-name";
const CURRENCY: &str = "currency";
/// The history shows the latest changes. All of them stay in the database.
const HISTORY_LINES: usize = 50;

type UiDate = crate::Date;
type UiTime = crate::Time;

/// What stopped a form, in the terms of the UI.
struct Refusal(Problem);

impl From<Problem> for Refusal {
    fn from(problem: Problem) -> Self {
        Self(problem)
    }
}

impl From<TripError> for Refusal {
    fn from(error: TripError) -> Self {
        Self(match error {
            TripError::EmptyName => Problem::Name,
            TripError::TooLong => Problem::TooLong,
            TripError::Dates => Problem::Dates,
            TripError::Amount => Problem::Amount,
            TripError::Times => Problem::Times,
            TripError::OutsideTrip => Problem::OutsideTrip,
        })
    }
}

impl From<ExpenseError> for Refusal {
    fn from(error: ExpenseError) -> Self {
        match error {
            ExpenseError::Text(error) => error.into(),
            ExpenseError::Payment => Self(Problem::Amount),
            ExpenseError::Shares => Self(Problem::Shares),
            ExpenseError::Split(error) => Self(match error {
                SplitError::NoAmount | SplitError::Negative | SplitError::TooLarge => Problem::Amount,
                SplitError::NoParticipants | SplitError::Duplicate => Problem::Nobody,
                SplitError::SharesDiffer { .. } => Problem::Shares,
                SplitError::PercentagesDiffer { .. } => Problem::Percent,
                SplitError::PaymentsDiffer { .. } => Problem::Payers,
            }),
        }
    }
}

impl From<StorageError> for Refusal {
    fn from(error: StorageError) -> Self {
        tracing::error!(%error, "a form wasn't saved");
        Self(Problem::Failed)
    }
}

pub(crate) fn connect(ui: &App, controller: &Rc<Controller>) {
    let trips = ui.global::<Trips>();
    trips.on_show(on!(controller, c, |id| c.report(c.open_trip(&id))));
    trips.on_close(on!(controller, c, || c.close_trip()));
    trips.on_new_trip(on!(controller, c, || c.report(c.new_trip())));
    trips.on_edit_trip(on!(controller, c, || c.report(c.edit_trip(false))));
    trips.on_copy_trip(on!(controller, c, || c.report(c.edit_trip(true))));
    trips.on_archive_trip(on!(controller, c, |archived| c.report(c.archive_trip(archived))));
    trips.on_delete_trip(on!(controller, c, || c.report(c.delete_trip())));
    trips.on_save_trip(on!(controller, c, || c.submit(Controller::save_trip)));
    trips.on_start_moved(on!(controller, c, |before| c.move_end(&before)));

    trips.on_new_activity(on!(controller, c, |day| c.new_activity(day)));
    trips.on_edit_activity(on!(controller, c, |id| c.report(c.edit_activity(&id))));
    trips.on_save_activity(on!(controller, c, || c.submit(Controller::save_activity)));
    trips.on_delete_activity(on!(controller, c, |id| c.report(c.delete_activity(&id))));
    trips.on_move_activity(on!(controller, c, |id, by| c.report(c.move_activity(&id, by))));
    trips.on_show_activity(on!(controller, c, |id| c.report(c.show_activity(&id))));

    trips.on_new_expense(on!(controller, c, || c.report(c.new_expense())));
    trips.on_edit_expense(on!(controller, c, |id| c.report(c.edit_expense(&id))));
    trips.on_save_expense(on!(controller, c, || c.submit(Controller::save_expense)));
    trips.on_delete_expense(on!(controller, c, |id| c.report(c.delete_expense(&id))));

    trips.on_save_member(on!(controller, c, || c.submit(Controller::save_member)));
    trips.on_remove_member(on!(controller, c, |id| c.report(c.remove_member(&id))));
    trips.on_return_member(on!(controller, c, |id| c.report(c.return_member(&id))));

    trips.on_new_payment(on!(controller, c, |from, to, currency, amount| {
        c.report(c.new_payment(&from, &to, currency, amount))
    }));
    trips.on_save_payment(on!(controller, c, || c.submit(Controller::save_payment)));
    trips.on_delete_payment(on!(controller, c, |id| c.report(c.delete_payment(&id))));
}

impl Controller {
    /// Saves a form: closes it, or says in it why not.
    fn submit(&self, save: impl FnOnce(&Self, &Trips<'_>) -> Result<(), Refusal>) {
        self.with_ui(|ui| {
            let trips = ui.global::<Trips>();
            match save(self, &trips) {
                Ok(()) => {
                    trips.set_form(Form::None);
                    self.report(self.refresh_trips());
                }
                Err(Refusal(problem)) => trips.set_problem(problem),
            }
        });
    }

    fn open_form(&self, form: Form, fill: impl FnOnce(&Trips<'_>)) {
        self.with_ui(|ui| {
            let trips = ui.global::<Trips>();
            fill(&trips);
            trips.set_problem(Problem::None);
            trips.set_form(form);
        });
    }

    fn current_trip(&self) -> Result<Option<Trip>, StorageError> {
        let Some(id) = self.trip.get() else { return Ok(None) };
        Ok(self.storage.trips()?.into_iter().find(|trip| trip.id == id))
    }

    /// The open trip, for a form that can only be there while one is open.
    fn trip_of_form(&self) -> Result<Trip, Refusal> {
        self.current_trip()?.ok_or(Refusal(Problem::Failed))
    }

    // MARK: Trips

    fn open_trip(&self, id: &str) -> Result<(), Failure> {
        self.trip.set(Some(id.parse()?));
        self.refresh_trips()
    }

    fn close_trip(&self) {
        self.trip.set(None);
        self.with_ui(|ui| ui.global::<Trips>().set_open(false));
    }

    fn new_trip(&self) -> Result<(), Failure> {
        let today = today();
        let form = TripForm {
            start: ui_date(today),
            end: ui_date(today),
            currency: self.storage.setting(CURRENCY)?.unwrap_or_default().into(),
            your_name: self.storage.setting(YOUR_NAME)?.unwrap_or_default().into(),
            ..TripForm::default()
        };
        self.open_form(Form::Trip, |trips| trips.set_trip_form(form));
        Ok(())
    }

    fn edit_trip(&self, copy: bool) -> Result<(), Failure> {
        let Some(trip) = self.current_trip()? else { return Ok(()) };
        let id = SharedString::from(trip.id.to_string());
        self.with_ui(|ui| {
            let name = SharedString::from(&trip.name);
            let form = TripForm {
                name: if copy { ui.global::<Strings>().invoke_copy_name(name) } else { name },
                id: if copy { SharedString::default() } else { id.clone() },
                copy_of: if copy { id } else { SharedString::default() },
                description: trip.description.into(),
                start: ui_date(trip.start),
                end: ui_date(trip.end),
                currency: trip.currency.code().into(),
                budget: trip.budget.map(|budget| trip.currency.plain(budget)).unwrap_or_default().into(),
                your_name: SharedString::default(),
            };
            self.open_form(Form::Trip, |trips| trips.set_trip_form(form));
        });
        Ok(())
    }

    /// Keeps the form's trip as long as it was when its first day moves.
    fn move_end(&self, before: &UiDate) {
        self.with_ui(|ui| {
            let trips = ui.global::<Trips>();
            let mut form = trips.get_trip_form();
            let (Some(before), Some(start), Some(end)) = (date(before), date(&form.start), date(&form.end)) else {
                return;
            };
            if let Ok(end) = start.checked_add(before.duration_until(end).max(jiff::SignedDuration::ZERO)) {
                form.end = ui_date(end);
                trips.set_trip_form(form);
            }
        });
    }

    fn save_trip(&self, trips: &Trips<'_>) -> Result<(), Refusal> {
        let form = trips.get_trip_form();
        let currency: Currency = form.currency.trim().parse().map_err(|_| Problem::Currency)?;
        let old = if form.id.is_empty() && form.copy_of.is_empty() { None } else { Some(self.trip_of_form()?) };
        let editing = !form.id.is_empty();
        let trip = Trip {
            id: old.as_ref().filter(|_| editing).map_or_else(TripId::generate, |trip| trip.id),
            name: form.name.trim().into(),
            description: form.description.trim().into(),
            start: date(&form.start).ok_or(Problem::Dates)?,
            end: date(&form.end).ok_or(Problem::Dates)?,
            currency,
            budget: optional_amount(currency, &form.budget)?,
            archived: editing && old.as_ref().is_some_and(|trip| trip.archived),
            created_at_ms: old.as_ref().filter(|_| editing).map_or_else(now_ms, |trip| trip.created_at_ms),
        };
        trip.validate()?;

        let mut plan = old.as_ref().map_or_else(|| Ok(Vec::new()), |old| self.storage.activities(old.id))?;
        if let Some(old) = &old {
            if old.currency != currency && plan.iter().any(|activity| activity.estimated_cost.is_some()) {
                return Err(Problem::Estimates.into());
            }
            if !editing {
                // A copy's plan starts on its own first day.
                let days = old.start.duration_until(trip.start);
                for activity in &mut plan {
                    activity.id = ActivityId::generate();
                    activity.trip = trip.id;
                    activity.day = activity.day.checked_add(days).map_err(|_| Problem::Dates)?;
                }
            }
        }
        if plan.iter().any(|activity| !(trip.start..=trip.end).contains(&activity.day)) {
            return Err(Problem::PlansOutside.into());
        }

        if editing {
            self.storage.save_trip(&trip)?;
        } else {
            let members = match &old {
                // Who left the old trip isn't on the new one.
                Some(old) => self.storage.members(old.id)?.into_iter().filter(|member| !member.left).collect(),
                None => {
                    let name = mm_domain::name(&form.your_name).map_err(|_| Problem::YourName)?;
                    self.storage.set_setting(YOUR_NAME, &name)?;
                    vec![Member { id: MemberId::generate(), trip: trip.id, name, role: Role::Owner, left: false }]
                }
            };
            let members: Vec<_> =
                members.into_iter().map(|m| Member { id: MemberId::generate(), trip: trip.id, ..m }).collect();
            self.storage.create_trip(&trip, &members, &plan)?;
        }
        self.storage.set_setting(CURRENCY, currency.code())?;
        self.trip.set(Some(trip.id));
        Ok(())
    }

    fn archive_trip(&self, archived: bool) -> Result<(), Failure> {
        if let Some(trip) = self.current_trip()? {
            self.storage.save_trip(&Trip { archived, ..trip })?;
        }
        self.refresh_trips()
    }

    fn delete_trip(&self) -> Result<(), Failure> {
        if let Some(id) = self.trip.get() {
            self.storage.delete_trip(id)?;
        }
        self.close_trip();
        self.refresh_trips()
    }

    // MARK: Plan

    fn new_activity(&self, day: UiDate) {
        let form = ActivityForm { day, start: ui_time(9, 0), end: ui_time(10, 0), ..ActivityForm::default() };
        self.open_form(Form::Activity, |trips| trips.set_activity_form(form));
    }

    fn activity(&self, id: &str) -> Result<Option<Activity>, Failure> {
        let (Some(trip), id) = (self.trip.get(), id.parse::<ActivityId>()?) else { return Ok(None) };
        Ok(self.storage.activities(trip)?.into_iter().find(|activity| activity.id == id))
    }

    fn edit_activity(&self, id: &str) -> Result<(), Failure> {
        let (Some(trip), Some(activity)) = (self.current_trip()?, self.activity(id)?) else { return Ok(()) };
        let time = |time: Option<jiff::civil::Time>, or| time.map_or(or, |t| ui_time(t.hour(), t.minute()));
        let form = ActivityForm {
            id: id.into(),
            title: activity.title.into(),
            notes: activity.notes.into(),
            day: ui_date(activity.day),
            starts: activity.start.is_some(),
            start: time(activity.start, ui_time(9, 0)),
            ends: activity.end.is_some(),
            end: time(activity.end, ui_time(10, 0)),
            travel: activity.travel_minutes.map(|minutes| minutes.to_string()).unwrap_or_default().into(),
            cost: activity.estimated_cost.map(|cost| trip.currency.plain(cost)).unwrap_or_default().into(),
            place: activity.place.map(position_text).unwrap_or_default().into(),
        };
        self.open_form(Form::Activity, |trips| trips.set_activity_form(form));
        Ok(())
    }

    fn save_activity(&self, trips: &Trips<'_>) -> Result<(), Refusal> {
        let form = trips.get_activity_form();
        let trip = self.trip_of_form()?;
        let all = self.storage.activities(trip.id)?;
        let old = all.iter().find(|activity| activity.id.to_string() == form.id.as_str());
        let day = date(&form.day).ok_or(Problem::OutsideTrip)?;
        let time = |set: bool, time: &UiTime| {
            if !set {
                return Ok(None);
            }
            jiff::civil::Time::new(time.hour as i8, time.minute as i8, 0, 0).map(Some).map_err(|_| Problem::Times)
        };
        let travel = form.travel.trim();
        let place = if form.place.is_empty() {
            None
        } else {
            let known = old.and_then(|old| old.place).filter(|at| position_text(*at) == form.place.as_str());
            let saved = || self.storage.places().map(|places| places.into_iter().map(|place| place.position));
            match known {
                Some(at) => Some(at),
                None => saved()?.find(|at| position_text(*at) == form.place.as_str()),
            }
        };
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
        };
        activity.validate(&trip)?;
        Ok(self.storage.save_activity(&activity, &trip)?)
    }

    fn delete_activity(&self, id: &str) -> Result<(), Failure> {
        self.storage.delete_activity(id.parse()?)?;
        self.with_ui(|ui| ui.global::<Trips>().set_form(Form::None));
        self.refresh_trips()
    }

    fn move_activity(&self, id: &str, by: i32) -> Result<(), Failure> {
        let Some(moving) = self.activity(id)? else { return Ok(()) };
        let all = self.storage.activities(moving.trip)?;
        let mut day: Vec<_> = all.iter().filter(|a| a.day == moving.day).map(|a| a.id).collect();
        if let Some(from) = day.iter().position(|id| *id == moving.id) {
            let to = from.saturating_add_signed(by as isize).min(day.len() - 1);
            day.swap(from, to);
            self.storage.reorder_activities(&day)?;
        }
        self.refresh_trips()
    }

    fn show_activity(&self, id: &str) -> Result<(), Failure> {
        if let Some(place) = self.activity(id)?.and_then(|activity| activity.place) {
            self.close_trip();
            self.show_on_map(place)?;
        }
        Ok(())
    }

    // MARK: Expenses

    fn expense(&self, id: &str) -> Result<Option<Expense>, Failure> {
        let (Some(trip), id) = (self.trip.get(), id.parse::<ExpenseId>()?) else { return Ok(None) };
        Ok(self.storage.expenses(trip)?.into_iter().find(|expense| expense.id == id))
    }

    fn new_expense(&self) -> Result<(), Failure> {
        let Some(trip) = self.current_trip()? else { return Ok(()) };
        let form = ExpenseForm {
            category: 2,
            day: ui_date(today().clamp(trip.start, trip.end)),
            currency: trip.currency.code().into(),
            ..ExpenseForm::default()
        };
        let members = self.storage.members(trip.id)?;
        let people = members.iter().filter(|member| !member.left).enumerate().map(|(index, member)| PersonRow {
            id: member.id.to_string().into(),
            name: member.name.as_str().into(),
            takes_part: true,
            pays: index == 0,
            ..PersonRow::default()
        });
        let people = model(people);
        self.open_form(Form::Expense, |trips| {
            trips.set_payers(people.iter().filter(|person| person.pays).count() as i32);
            trips.set_people(people);
            trips.set_expense_form(form);
        });
        Ok(())
    }

    fn edit_expense(&self, id: &str) -> Result<(), Failure> {
        let (Some(trip), Some(expense)) = (self.trip.get(), self.expense(id)?) else { return Ok(()) };
        let currency = expense.currency;
        let optional = |amount: Minor| if amount == 0 { String::new() } else { currency.plain(amount) };
        let (split, parts): (_, BTreeMap<MemberId, String>) = match &expense.split {
            Split::Equal(people) => (SplitKind::Equal, people.iter().map(|id| (*id, String::new())).collect()),
            Split::Amounts(parts) => {
                (SplitKind::Amounts, parts.iter().map(|(id, a)| (*id, currency.plain(*a))).collect())
            }
            Split::Percent(parts) => {
                (SplitKind::Percent, parts.iter().map(|(id, p)| (*id, percent_text(*p))).collect())
            }
            Split::Ratio(parts) => (SplitKind::Ratio, parts.iter().map(|(id, p)| (*id, p.to_string())).collect()),
            // No form makes one yet. Its amounts say the same.
            Split::Items(_) => return Ok(()),
        };
        let members = self.storage.members(trip)?;
        let people = members.iter().filter_map(|member| {
            let paid = expense.payers.iter().find(|(id, _)| *id == member.id).map(|(_, amount)| *amount);
            let part = parts.get(&member.id);
            // Who left still belongs to the expenses that name them.
            (!member.left || paid.is_some() || part.is_some()).then(|| PersonRow {
                id: member.id.to_string().into(),
                name: member.name.as_str().into(),
                takes_part: part.is_some(),
                part: part.cloned().unwrap_or_default().into(),
                pays: paid.is_some(),
                paid: paid.filter(|_| expense.payers.len() > 1).map(|a| currency.plain(a)).unwrap_or_default().into(),
            })
        });
        let form = ExpenseForm {
            id: id.into(),
            title: expense.title.as_str().into(),
            category: Category::ALL.iter().position(|category| *category == expense.category).unwrap_or(0) as i32,
            day: ui_date(expense.day),
            currency: currency.code().into(),
            price: currency.plain(expense.price).into(),
            tax: optional(expense.tax).into(),
            tip: optional(expense.tip).into(),
            split,
        };
        let people = model(people);
        self.open_form(Form::Expense, |trips| {
            trips.set_payers(people.iter().filter(|person| person.pays).count() as i32);
            trips.set_people(people);
            trips.set_expense_form(form);
        });
        Ok(())
    }

    fn save_expense(&self, trips: &Trips<'_>) -> Result<(), Refusal> {
        let form = trips.get_expense_form();
        let people: Vec<PersonRow> = trips.get_people().iter().collect();
        let trip = self.trip_of_form()?;
        let old = match form.id.as_str() {
            "" => None,
            id => Some(self.expense(id).ok().flatten().ok_or(Problem::Failed)?),
        };
        let expense = expense_from(&form, &people, trip.id, old.as_ref())?;
        if old.as_ref() == Some(&expense) {
            // Nothing changed, so the history has nothing to tell.
            return Ok(());
        }
        Ok(self.storage.save_expense(&expense, now_ms())?)
    }

    fn delete_expense(&self, id: &str) -> Result<(), Failure> {
        if let Some(expense) = self.expense(id)? {
            self.storage.delete_expense(&expense, now_ms())?;
        }
        self.with_ui(|ui| ui.global::<Trips>().set_form(Form::None));
        self.refresh_trips()
    }

    // MARK: People and payments

    fn save_member(&self, trips: &Trips<'_>) -> Result<(), Refusal> {
        let trip = self.trip_of_form()?;
        let name = mm_domain::name(&trips.get_member_name())?;
        let id = trips.get_member_id();
        let old = self.storage.members(trip.id)?.into_iter().find(|member| member.id.to_string() == id.as_str());
        let new =
            || Member { id: MemberId::generate(), trip: trip.id, name: String::new(), role: Role::Guest, left: false };
        Ok(self.storage.save_member(&Member { name, ..old.unwrap_or_else(new) })?)
    }

    fn remove_member(&self, id: &str) -> Result<(), Failure> {
        self.storage.remove_member(id.parse()?)?;
        self.refresh_trips()
    }

    fn return_member(&self, id: &str) -> Result<(), Failure> {
        let id: MemberId = id.parse()?;
        let Some(trip) = self.trip.get() else { return Ok(()) };
        if let Some(member) = self.storage.members(trip)?.into_iter().find(|member| member.id == id) {
            self.storage.save_member(&Member { left: false, ..member })?;
        }
        self.refresh_trips()
    }

    fn new_payment(&self, from: &str, to: &str, currency: SharedString, amount: SharedString) -> Result<(), Failure> {
        let Some(trip) = self.trip.get() else { return Ok(()) };
        let members = self.storage.members(trip)?;
        let index = |id: &str| members.iter().position(|member| member.id.to_string() == id).unwrap_or(0) as i32;
        let form = PaymentForm { from: index(from), to: index(to), currency, amount, day: ui_date(today()) };
        self.open_form(Form::Payment, |trips| trips.set_payment_form(form));
        Ok(())
    }

    fn save_payment(&self, trips: &Trips<'_>) -> Result<(), Refusal> {
        let form = trips.get_payment_form();
        let trip = self.trip_of_form()?;
        let members = self.storage.members(trip.id)?;
        let member = |index: i32| usize::try_from(index).ok().and_then(|i| members.get(i)).map(|member| member.id);
        let currency: Currency = form.currency.trim().parse().map_err(|_| Problem::Currency)?;
        let payment = Payment {
            id: PaymentId::generate(),
            trip: trip.id,
            from: member(form.from).ok_or(Problem::Nobody)?,
            to: member(form.to).ok_or(Problem::Nobody)?,
            currency,
            amount: currency.parse_amount(&form.amount).map_err(|_| Problem::Amount)?,
            day: date(&form.day).ok_or(Problem::Dates)?,
            created_at_ms: now_ms(),
        };
        if payment.from == payment.to {
            return Err(Problem::SamePerson.into());
        }
        payment.validate()?;
        Ok(self.storage.save_payment(&payment)?)
    }

    fn delete_payment(&self, id: &str) -> Result<(), Failure> {
        self.storage.delete_payment(id.parse()?)?;
        self.refresh_trips()
    }

    // MARK: Showing

    /// Shows what the database holds: the list, and the trip that is open.
    pub(crate) fn refresh_trips(&self) -> Result<(), Failure> {
        let all = self.storage.trips()?;
        let today = today();
        let Some(ui) = self.ui.upgrade() else { return Ok(()) };
        let (strings, trips) = (ui.global::<Strings>(), ui.global::<Trips>());

        let mut items: Vec<_> = all.iter().map(|trip| (trip, trip.phase(today))).collect();
        // What is on or comes next is first, and what ended longest ago last.
        items.sort_by_key(|(trip, phase)| {
            let days = today.duration_until(trip.start).as_hours();
            (trip.archived, *phase == Phase::Past, if *phase == Phase::Past { -days } else { days })
        });
        trips.set_trips(model(items.iter().map(|(trip, _)| trip_item(trip, today, &strings))));

        match all.iter().find(|trip| Some(trip.id) == self.trip.get()) {
            Some(trip) => {
                self.show_trip(trip, &trips, &strings)?;
                trips.set_trip(trip_item(trip, today, &strings));
                trips.set_open(true);
            }
            None => trips.set_open(false),
        }
        Ok(())
    }

    fn show_trip(&self, trip: &Trip, trips: &Trips<'_>, strings: &Strings<'_>) -> Result<(), Failure> {
        let activities = self.storage.activities(trip.id)?;
        let members = self.storage.members(trip.id)?;
        let expenses = self.storage.expenses(trip.id)?;
        let payments = self.storage.payments(trip.id)?;
        let name = |id: MemberId| members.iter().find(|m| m.id == id).map(|m| m.name.as_str()).unwrap_or_default();

        trips.set_days(model((1..).zip(trip.dates()).map(|(number, day)| {
            let plan: Vec<_> = activities.iter().filter(|activity| activity.day == day).cloned().collect();
            DayItem {
                title: strings.invoke_day_title(number, weekday(day), short_date(day, strings)),
                day: ui_date(day),
                activities: model(activity_items(&plan, trip.currency, strings)),
            }
        })));
        let planned: Minor = activities.iter().filter_map(|activity| activity.estimated_cost).sum();
        let planned = (planned > 0).then(|| strings.invoke_planned(money(trip.currency, planned)));
        trips.set_planned(planned.unwrap_or_default());

        trips.set_expenses(model(expenses.iter().map(|expense| expense_item(expense, &name, strings))));
        trips.set_budget(model(budget_items(trip, &expenses, strings)));
        trips.set_history(model(self.storage.expense_history(trip.id)?.iter().take(HISTORY_LINES).map(|entry| {
            let day = jiff::Timestamp::from_millisecond(entry.at_ms).unwrap_or_default();
            let day = day.to_zoned(jiff::tz::TimeZone::system()).date();
            let kind = match entry.change {
                ExpenseChange::Created => 0,
                ExpenseChange::Edited => 1,
                ExpenseChange::Deleted => 2,
            };
            let amount = money(entry.expense.currency, entry.expense.total());
            strings.invoke_change(kind, entry.expense.title.as_str().into(), amount, short_date(day, strings))
        })));

        trips.set_members(model(members.iter().map(|member| MemberItem {
            id: member.id.to_string().into(),
            name: member.name.as_str().into(),
            role: if member.left {
                strings.invoke_left_the_trip()
            } else {
                strings.get_roles().row_data(member.role as usize).unwrap_or_default()
            },
            left: member.left,
            owner: member.role == Role::Owner,
        })));
        trips.set_member_names(model(members.iter().map(|member| SharedString::from(&member.name))));

        let ledger = ledger(&expenses, &payments);
        let open =
            ledger.balances().iter().flat_map(|(currency, of)| of.iter().map(move |(id, b)| (*currency, *id, *b)));
        trips.set_balances(model(open.filter(|(_, _, balance)| *balance != 0).map(|(currency, id, balance)| {
            BalanceItem {
                name: name(id).into(),
                text: if balance < 0 { strings.invoke_owes() } else { strings.invoke_gets_back() },
                amount: money(currency, balance.abs()),
                owes: balance < 0,
            }
        })));
        let transfers =
            ledger.balances().iter().flat_map(|(currency, of)| settle(of).into_iter().map(move |t| (*currency, t)));
        trips.set_transfers(model(transfers.map(|(currency, transfer)| TransferItem {
            from: transfer.from.to_string().into(),
            to: transfer.to.to_string().into(),
            names: strings.invoke_pays(name(transfer.from).into(), name(transfer.to).into()),
            currency: currency.code().into(),
            amount: money(currency, transfer.amount),
            plain: currency.plain(transfer.amount).into(),
        })));
        trips.set_payments(model(payments.iter().map(|payment| PaymentItem {
            id: payment.id.to_string().into(),
            names: strings.invoke_paid(name(payment.from).into(), name(payment.to).into()),
            detail: long_date(payment.day, strings),
            amount: money(payment.currency, payment.amount),
        })));
        Ok(())
    }
}

/// Reads the expense that a form describes, and divides it.
fn expense_from(
    form: &ExpenseForm,
    people: &[PersonRow],
    trip: TripId,
    old: Option<&Expense>,
) -> Result<Expense, Refusal> {
    let currency: Currency = form.currency.trim().parse().map_err(|_| Problem::Currency)?;
    let amount = |text: &str| currency.parse_amount(text).map_err(|_| Refusal(Problem::Amount));
    let optional = |text: &str| optional_amount(currency, text).map(Option::unwrap_or_default);
    let id = |person: &PersonRow| person.id.parse::<MemberId>().map_err(|_| Refusal(Problem::Failed));

    let (price, tax, tip) = (amount(&form.price)?, optional(&form.tax)?, optional(&form.tip)?);
    let sharing = || people.iter().filter(|person| person.takes_part);
    let split = match form.split {
        SplitKind::Equal => Split::Equal(sharing().map(id).collect::<Result<_, _>>()?),
        SplitKind::Amounts => {
            Split::Amounts(sharing().map(|p| Ok((id(p)?, optional(&p.part)?))).collect::<Result<_, Refusal>>()?)
        }
        SplitKind::Percent => {
            Split::Percent(sharing().map(|p| Ok((id(p)?, percent(&p.part)?))).collect::<Result<_, Refusal>>()?)
        }
        SplitKind::Ratio => {
            let part = |text: &str| text.trim().parse().map_err(|_| Refusal(Problem::Amount));
            Split::Ratio(sharing().map(|p| Ok((id(p)?, part(&p.part)?))).collect::<Result<_, Refusal>>()?)
        }
    };

    // Whoever leaves the amount empty paid what the others didn't. A single
    // payer has no field for it, and paid everything.
    let paying: Vec<_> = people.iter().filter(|person| person.pays).collect();
    let single = paying.len() == 1;
    let typed = |person: &PersonRow| if single { SharedString::default() } else { person.paid.clone() };
    if paying.iter().filter(|person| typed(person).trim().is_empty()).count() > 1 {
        return Err(Problem::Payers.into());
    }
    let mut left = [tax, tip].iter().try_fold(price, |sum, more| sum.checked_add(*more)).ok_or(Problem::Amount)?;
    for person in &paying {
        left = left.checked_sub(optional(&typed(person))?).ok_or(Problem::Payers)?;
    }
    let mut payers = Vec::with_capacity(paying.len());
    for person in paying {
        let paid = typed(person);
        let paid = if paid.trim().is_empty() { std::mem::take(&mut left) } else { amount(&paid)? };
        payers.push((id(person)?, paid));
    }
    payers.sort_unstable();

    let mut expense = Expense {
        id: old.map_or_else(ExpenseId::generate, |old| old.id),
        trip,
        title: mm_domain::name(&form.title)?,
        category: usize::try_from(form.category)
            .ok()
            .and_then(|i| Category::ALL.get(i))
            .copied()
            .unwrap_or(Category::Other),
        day: date(&form.day).ok_or(Problem::Dates)?,
        currency,
        price,
        tax,
        tip,
        payers,
        split,
        shares: BTreeMap::new(),
        created_at_ms: old.map_or_else(now_ms, |old| old.created_at_ms),
    };
    expense.divide()?;
    Ok(expense)
}

fn trip_item(trip: &Trip, today: Date, strings: &Strings<'_>) -> TripItem {
    let phase = trip.phase(today);
    let days = |from: Date, to: Date| (from.duration_until(to).as_hours() / 24) as i32;
    TripItem {
        id: trip.id.to_string().into(),
        name: trip.name.as_str().into(),
        dates: if trip.start == trip.end {
            long_date(trip.start, strings)
        } else {
            strings.invoke_range(short_date(trip.start, strings), long_date(trip.end, strings))
        },
        when: match phase {
            _ if trip.archived => strings.invoke_trip_archived(),
            Phase::Upcoming => strings.invoke_starts_in(days(today, trip.start)),
            Phase::Ongoing => strings.invoke_day_of(days(trip.start, today) + 1, trip.days()),
            Phase::Past => strings.invoke_trip_over(),
        },
        description: trip.description.as_str().into(),
        archived: trip.archived,
        past: phase == Phase::Past,
    }
}

fn activity_items(plan: &[Activity], currency: Currency, strings: &Strings<'_>) -> Vec<ActivityItem> {
    let title = |id: ActivityId| plan.iter().find(|a| a.id == id).map(|a| a.title.as_str()).unwrap_or_default().into();
    let warnings: BTreeMap<_, _> = conflicts(plan)
        .into_iter()
        .map(|conflict| match conflict {
            Conflict::Overlap(first, second) => (second, strings.invoke_overlaps(title(first))),
            Conflict::TooFar { from, to, minutes_short } => {
                (to, strings.invoke_too_far(title(from), i32::try_from(minutes_short).unwrap_or(i32::MAX)))
            }
        })
        .collect();
    let time = |time: jiff::civil::Time| strings.invoke_time(time.hour().into(), time.minute().into());
    let item = |(index, activity): (usize, &Activity)| {
        let details = [
            activity.travel_minutes.map(|minutes| strings.invoke_travel(i32::try_from(minutes).unwrap_or(i32::MAX))),
            activity.estimated_cost.map(|cost| strings.invoke_estimated(money(currency, cost))),
        ];
        ActivityItem {
            id: activity.id.to_string().into(),
            title: activity.title.as_str().into(),
            time: match (activity.start, activity.end) {
                (Some(start), Some(end)) => strings.invoke_range(time(start), time(end)),
                (Some(start), None) => time(start),
                _ => SharedString::default(),
            },
            detail: details.into_iter().flatten().map(String::from).collect::<Vec<_>>().join(" · ").into(),
            notes: activity.notes.as_str().into(),
            warning: warnings.get(&activity.id).cloned().unwrap_or_default(),
            on_map: activity.place.is_some(),
            first: index == 0,
            last: index + 1 == plan.len(),
        }
    };
    plan.iter().enumerate().map(item).collect()
}

fn expense_item<'a>(expense: &Expense, name: &impl Fn(MemberId) -> &'a str, strings: &Strings<'_>) -> ExpenseItem {
    let category = strings.get_categories().row_data(expense.category as usize).unwrap_or_default();
    let date = short_date(expense.day, strings);
    ExpenseItem {
        id: expense.id.to_string().into(),
        title: expense.title.as_str().into(),
        detail: match expense.payers.as_slice() {
            [(payer, _)] if expense.is_personal() => strings.invoke_personal(category, name(*payer).into(), date),
            [(payer, _)] => strings.invoke_paid_by(category, name(*payer).into(), date),
            payers => strings.invoke_paid_by_several(category, payers.len() as i32, date),
        },
        amount: money(expense.currency, expense.total()),
    }
}

/// The total in each currency, with its categories. Only the trip's own
/// currency can be compared with the budget.
fn budget_items(trip: &Trip, expenses: &[Expense], strings: &Strings<'_>) -> Vec<BudgetItem> {
    let part = |amount: Minor, of: Minor| if of > 0 { (amount as f64 / of as f64) as f32 } else { 0.0 };
    let mut items = Vec::new();
    for (currency, categories) in spent(expenses) {
        let total: Minor = categories.values().sum();
        let budget = trip.budget.filter(|budget| *budget > 0 && currency == trip.currency);
        items.push(BudgetItem {
            name: budget.map_or_else(
                || strings.invoke_total(),
                |budget| strings.invoke_total_of_budget(money(currency, budget)),
            ),
            amount: money(currency, total),
            part: part(total, budget.unwrap_or(total)),
        });
        items.extend(categories.into_iter().map(|(category, amount)| BudgetItem {
            name: strings.get_categories().row_data(category as usize).unwrap_or_default(),
            amount: money(currency, amount),
            part: part(amount, total),
        }));
    }
    items
}

fn model<T: Clone + 'static>(items: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(items.into_iter().collect::<VecModel<T>>())
}

fn money(currency: Currency, amount: Minor) -> SharedString {
    slint::format!("{currency} {}", currency.plain(amount))
}

fn optional_amount(currency: Currency, text: &str) -> Result<Option<Minor>, Refusal> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    currency.parse_amount(text).map(Some).map_err(|_| Refusal(Problem::Amount))
}

/// Reads `33.33` as 3333 basis points. They have two decimals, as most money.
fn percent(text: &str) -> Result<u32, Refusal> {
    let text = text.trim().trim_end_matches('%').trim().replace(',', ".");
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let digits = format!("{whole}{fraction:0<2}");
    if fraction.len() > 2 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Refusal(Problem::Amount));
    }
    digits.parse().map_err(|_| Refusal(Problem::Amount))
}

fn percent_text(points: u32) -> String {
    if points.is_multiple_of(100) {
        (points / 100).to_string()
    } else {
        format!("{}.{:02}", points / 100, points % 100)
    }
}

fn today() -> Date {
    jiff::Zoned::now().date()
}

/// From Monday, as the UI's list of weekdays.
fn weekday(day: Date) -> i32 {
    day.weekday().to_monday_zero_offset().into()
}

fn short_date(day: Date, strings: &Strings<'_>) -> SharedString {
    strings.invoke_short_date(day.day().into(), day.month().into())
}

fn long_date(day: Date, strings: &Strings<'_>) -> SharedString {
    strings.invoke_date(day.day().into(), day.month().into(), day.year().into())
}

fn ui_date(day: Date) -> UiDate {
    UiDate { year: day.year().into(), month: day.month().into(), day: day.day().into() }
}

fn date(day: &UiDate) -> Option<Date> {
    Date::new(day.year.try_into().ok()?, day.month.try_into().ok()?, day.day.try_into().ok()?).ok()
}

fn ui_time(hour: i8, minute: i8) -> UiTime {
    UiTime { hour: hour.into(), minute: minute.into(), second: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(takes_part: bool, part: &str, pays: bool, paid: &str) -> PersonRow {
        PersonRow {
            id: MemberId::generate().to_string().into(),
            name: "Asha".into(),
            takes_part,
            part: part.into(),
            pays,
            paid: paid.into(),
        }
    }

    fn form(price: &str, split: SplitKind) -> ExpenseForm {
        ExpenseForm {
            title: "Dinner".into(),
            day: ui_date(jiff::civil::date(2027, 2, 27)),
            currency: "inr".into(),
            price: price.into(),
            split,
            ..ExpenseForm::default()
        }
    }

    fn read(form: &ExpenseForm, people: &[PersonRow]) -> Result<Expense, Problem> {
        expense_from(form, people, TripId::generate(), None).map_err(|Refusal(problem)| problem)
    }

    #[test]
    fn a_payer_without_an_amount_paid_the_rest() {
        let people = [person(true, "", true, "300"), person(true, "", true, ""), person(false, "", false, "")];
        let expense = read(&ExpenseForm { tip: "100".into(), ..form("900", SplitKind::Equal) }, &people).unwrap();
        assert_eq!(expense.payers.iter().map(|(_, paid)| *paid).collect::<Vec<_>>(), [30_000, 70_000]);
        assert_eq!(expense.shares.values().copied().collect::<Vec<_>>(), [50_000, 50_000]);
        let short = [person(true, "", true, "300"), person(true, "", true, "500")];
        assert_eq!(read(&form("900", SplitKind::Equal), &short).unwrap_err(), Problem::Payers);
        let vague = [person(true, "", true, ""), person(true, "", true, "")];
        assert_eq!(read(&form("900", SplitKind::Equal), &vague).unwrap_err(), Problem::Payers);
        // The amount is left from when two were chosen.
        let alone = [person(true, "", true, "300"), person(true, "", false, "600")];
        assert_eq!(read(&form("900", SplitKind::Equal), &alone).unwrap().payers[0].1, 90_000);
    }

    #[test]
    fn percentages_and_parts_are_read_as_typed() {
        let thirds =
            [person(true, "33.33", true, ""), person(true, "33,33", false, ""), person(true, "33.34 %", false, "")];
        assert_eq!(read(&form("100", SplitKind::Percent), &thirds).unwrap().total(), 10_000);
        assert_eq!(read(&form("100", SplitKind::Percent), &thirds[..2]).unwrap_err(), Problem::Percent);
        let parts = [person(true, "2", true, ""), person(true, "1", false, "")];
        let shares = read(&form("90", SplitKind::Ratio), &parts).unwrap().shares;
        assert_eq!(shares.values().copied().collect::<Vec<_>>(), [6_000, 3_000]);
    }

    #[test]
    fn a_form_says_what_is_wrong() {
        let one = [person(true, "", true, "")];
        let nobody = [person(false, "", true, "")];
        assert_eq!(read(&form("", SplitKind::Equal), &one).unwrap_err(), Problem::Amount);
        assert_eq!(read(&form("0", SplitKind::Equal), &one).unwrap_err(), Problem::Amount);
        assert_eq!(read(&form("5", SplitKind::Equal), &nobody).unwrap_err(), Problem::Nobody);
        assert_eq!(read(&form("5", SplitKind::Amounts), &one).unwrap_err(), Problem::Shares);
        assert_eq!(read(&form("5", SplitKind::Equal), &[person(true, "", false, "")]).unwrap_err(), Problem::Payers);
        let unnamed = ExpenseForm { title: " ".into(), ..form("5", SplitKind::Equal) };
        assert_eq!(read(&unnamed, &one).unwrap_err(), Problem::Name);
    }
}
