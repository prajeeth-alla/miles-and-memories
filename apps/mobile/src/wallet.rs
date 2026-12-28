//! The travel wallet: documents behind the phone's own lock.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use jiff::ToSpan;
use mm_domain::{Attachment, Document, DocumentId, DocumentKind, FileId, FileKind, Trip, Validity};
use slint::{ComponentHandle, SharedString};

use crate::app::{Controller, Failure, now_ms, on};
use crate::keepsakes::{Taken, system};
use crate::trips::{Refusal, date, long_date, model, today, ui_date};
use crate::{
    App, DocumentForm, DocumentItem, FileItem, FileTrouble, Form, Page, Problem, Strings, Trips, Viewer, Wallet,
};

/// Whether this phone's documents ask for its lock. It is no one else's, so no
/// backup has it.
const ASKS: &str = "phone.documents-lock";
/// Who only looks something up in another app isn't asked again.
const GRACE_MS: i64 = 60_000;
/// Finding a file in the picker takes longer.
const PICKING_GRACE_MS: i64 = 10 * 60_000;

#[derive(Default)]
pub(crate) struct WalletState {
    unlocked: Cell<bool>,
    /// Documents are on the screen, or behind the lock on it.
    seen: Cell<bool>,
    left_at_ms: Cell<Option<i64>>,
    /// The picker is open for the form.
    picking: Cell<bool>,
    viewed: Cell<Option<DocumentId>>,
    /// Those of the form.
    files: RefCell<Vec<Attachment>>,
    /// Of those, what isn't saved yet.
    added: RefCell<Vec<FileId>>,
}

pub(crate) fn connect(ui: &App, controller: &Rc<Controller>) {
    let wallet = ui.global::<Wallet>();
    wallet.on_show(on!(controller, c, || {
        c.forget_filters();
        c.report(c.refresh_wallet());
        c.with_ui(|ui| ui.global::<Wallet>().set_open(true));
    }));
    wallet.on_leave(on!(controller, c, || c.leave_wallet()));
    wallet.on_seen(on!(controller, c, |seen| c.wallet_seen(seen)));
    wallet.on_unlock(on!(controller, c, || c.ask_to_unlock()));
    wallet.on_set_asks(on!(controller, c, |asks| c.report(c.set_wallet_asks(asks))));
    wallet.on_changed_filter(on!(controller, c, || c.report(c.refresh_wallet())));
    wallet.on_new(on!(controller, c, || c.report(c.new_document())));
    wallet.on_view(on!(controller, c, |id| c.report(c.view_document(&id))));
    wallet.on_edit(on!(controller, c, || c.report(c.edit_document())));
    wallet.on_save(on!(controller, c, || c.submit(Controller::save_document)));
    wallet.on_cancel(on!(controller, c, || c.cancel_document()));
    wallet.on_delete(on!(controller, c, || c.report(c.delete_document())));
    wallet.on_take_files(on!(controller, c, || c.take_document_files()));
    wallet.on_remove_file(on!(controller, c, |id| c.report(c.remove_document_file(&id))));
    wallet.on_open_file(on!(controller, c, |at| c.report(c.open_document_file(at))));
    wallet.on_remind(on!(controller, c, || c.report(c.remind_of_document())));
}

impl Controller {
    // MARK: The lock

    pub(crate) fn start_wallet(&self) -> Result<(), Failure> {
        let asks = self.storage.setting(ASKS)?.as_deref() != Some("off");
        self.with_ui(|ui| {
            let wallet = ui.global::<Wallet>();
            wallet.set_has_files(cfg!(target_os = "android"));
            wallet.set_asks(asks);
        });
        self.update_lock();
        Ok(())
    }

    fn is_locked(&self) -> bool {
        self.ui.upgrade().is_some_and(|ui| ui.global::<Wallet>().get_locked())
    }

    /// The phone can get or lose its screen lock at any time.
    fn update_lock(&self) {
        let lockable = system::has_screen_lock();
        self.with_ui(|ui| {
            let wallet = ui.global::<Wallet>();
            wallet.set_lockable(lockable);
            wallet.set_locked(lockable && wallet.get_asks() && !self.wallet.unlocked.get());
        });
    }

    fn ask_to_unlock(&self) {
        self.with_ui(|ui| system::ask_for_screen_lock(&ui.global::<Strings>().invoke_open_documents()));
    }

    #[cfg_attr(not(target_os = "android"), allow(dead_code, reason = "only Android has the lock so far"))]
    pub(crate) fn unlocked(&self, yes: bool) {
        if yes {
            self.wallet.unlocked.set(true);
            // The question itself was in front of the app.
            self.wallet.left_at_ms.set(None);
        }
        self.update_lock();
        self.report(self.refresh_wallet());
    }

    fn set_wallet_asks(&self, asks: bool) -> Result<(), Failure> {
        // Only someone who is in can turn it off.
        if self.is_locked() {
            return Ok(());
        }
        self.storage.set_setting(ASKS, if asks { "on" } else { "off" })?;
        self.wallet.unlocked.set(true);
        self.with_ui(|ui| ui.global::<Wallet>().set_asks(asks));
        self.update_lock();
        self.wallet_seen(true);
        Ok(())
    }

    /// Documents came on the screen, or left it.
    fn wallet_seen(&self, seen: bool) {
        self.wallet.seen.set(seen);
        self.update_lock();
        let asks = self.ui.upgrade().is_some_and(|ui| {
            let wallet = ui.global::<Wallet>();
            wallet.get_lockable() && wallet.get_asks()
        });
        system::hide_in_recents(seen && asks);
        if seen && self.is_locked() {
            self.ask_to_unlock();
        }
    }

    /// The app came to the front, or left it.
    pub(crate) fn wallet_in_front(&self, front: bool) {
        if !front {
            // Pause and stop both come. The first is when it left.
            if self.wallet.left_at_ms.get().is_none() {
                self.wallet.left_at_ms.set(Some(now_ms()));
            }
            return;
        }
        let grace = if self.wallet.picking.get() { PICKING_GRACE_MS } else { GRACE_MS };
        // Someone can turn the clock back, which makes it a long time too.
        let long = self.wallet.left_at_ms.take().is_some_and(|left| !(0..=grace).contains(&(now_ms() - left)));
        if long {
            self.wallet.unlocked.set(false);
        }
        let was_locked = self.is_locked();
        self.update_lock();
        if self.is_locked() && !was_locked {
            self.report(self.refresh_wallet());
            if self.wallet.seen.get() {
                self.ask_to_unlock();
            }
        }
    }

    /// Closes all that is open of the documents.
    fn leave_wallet(&self) {
        let (form, viewing) = self.ui.upgrade().map_or((false, false), |ui| {
            let viewer = ui.global::<Viewer>();
            (ui.global::<Trips>().get_form() == Form::Document, viewer.get_open() && viewer.get_of_documents())
        });
        if form {
            self.cancel_document();
        }
        if viewing {
            self.close_viewer();
        }
        self.wallet.viewed.set(None);
        self.with_ui(|ui| {
            let wallet = ui.global::<Wallet>();
            wallet.set_deleting(false);
            wallet.set_viewing(false);
            wallet.set_open(false);
        });
    }

    // MARK: Showing

    /// A list that is opened anew shows all it has.
    pub(crate) fn forget_filters(&self) {
        self.with_ui(|ui| {
            let wallet = ui.global::<Wallet>();
            wallet.set_query(SharedString::default());
            wallet.set_kind(-1);
        });
        self.forget_journal_filters();
    }

    pub(crate) fn refresh_wallet(&self) -> Result<(), Failure> {
        let Some(ui) = self.ui.upgrade() else { return Ok(()) };
        let (strings, wallet) = (ui.global::<Strings>(), ui.global::<Wallet>());
        let trips = self.storage.trips()?;
        let all = self.storage.documents()?;
        let here = self.trip.get();
        let validity = |document: &Document| {
            // One that is for every trip has to last for the one on screen.
            let trip = trips.iter().find(|trip| Some(trip.id) == document.trip.or(here));
            document.validity(today(), trip.map(|trip| trip.end))
        };
        let item = |document: &Document| document_item(document, validity(document), &trips, &strings);

        wallet.set_total(all.len() as i32);
        wallet.set_alarming(all.iter().filter(|document| validity(document).needs_attention()).count() as i32);
        // What is locked isn't in the UI at all.
        let locked = wallet.get_locked();
        let viewed = all.iter().find(|document| Some(document.id) == self.wallet.viewed.get() && !locked);
        wallet.set_document(viewed.map(&item).unwrap_or_default());
        wallet.set_files(model(
            viewed.iter().flat_map(|document| &document.files).map(|file| self.file_item(file, &strings)),
        ));
        let mut shown: Vec<_> = all.iter().filter(|document| !locked && in_reach(document, here)).collect();
        let kinds = DocumentKind::ALL.iter().zip(0..);
        let kinds = kinds.filter(|(kind, _)| shown.iter().any(|document| document.kind == **kind));
        wallet.set_kinds(model(kinds.map(|(_, index)| index)));

        let (query, kind) = (wallet.get_query(), wallet.get_kind());
        shown.retain(|document| (kind < 0 || kind_index(document.kind) == kind) && document.matches(&query));
        // What needs a look, then this trip's own, then the rest.
        shown.sort_by_key(|document| (!validity(document).needs_attention(), document.trip != here));
        wallet.set_documents(model(shown.into_iter().map(item)));
        Ok(())
    }

    fn file_item(&self, file: &Attachment, strings: &Strings<'_>) -> FileItem {
        let missing = !self.files.document(file.id).exists();
        let kind = match file.kind {
            FileKind::Pdf => strings.invoke_pdf(),
            FileKind::Picture => strings.invoke_picture(),
        };
        FileItem {
            id: file.id.to_string().into(),
            name: if file.name.is_empty() { kind.clone() } else { file.name.as_str().into() },
            detail: if missing {
                strings.invoke_missing_file()
            } else {
                strings.invoke_file(kind, size_text(file.bytes, strings))
            },
            missing,
        }
    }

    fn viewed_document(&self) -> Result<Option<Document>, Failure> {
        let id = self.wallet.viewed.get();
        Ok(self.storage.documents()?.into_iter().find(|document| Some(document.id) == id))
    }

    fn view_document(&self, id: &str) -> Result<(), Failure> {
        self.wallet.viewed.set(Some(id.parse()?));
        self.refresh_wallet()?;
        self.with_ui(|ui| {
            let wallet = ui.global::<Wallet>();
            wallet.set_no_calendar(false);
            wallet.set_viewing(true);
        });
        Ok(())
    }

    fn open_document_file(&self, at: i32) -> Result<(), Failure> {
        let document = self.viewed_document()?;
        let file = document.and_then(|document| document.files.into_iter().nth(usize::try_from(at).ok()?));
        if let Some(file) = file {
            self.view_file(file);
        }
        Ok(())
    }

    /// Fills in a day in the phone's calendar, which reminds without this app
    /// having to run.
    fn remind_of_document(&self) -> Result<(), Failure> {
        let Some(document) = self.viewed_document()? else { return Ok(()) };
        let Some(expires) = document.expires else { return Ok(()) };
        let day = expires.checked_sub(document.kind.notice_days().days())?.max(today().tomorrow()?);
        let midnight = day.to_zoned(jiff::tz::TimeZone::UTC)?.timestamp().as_millisecond();
        self.with_ui(|ui| {
            let strings = ui.global::<Strings>();
            let title = strings.invoke_reminder(document.title.as_str().into(), long_date(expires, &strings));
            ui.global::<Wallet>().set_no_calendar(!system::add_to_calendar(&title, midnight));
        });
        Ok(())
    }

    // MARK: The form

    fn open_document_form(&self, form: DocumentForm, files: Vec<Attachment>) {
        self.wallet.files.replace(files);
        self.wallet.added.take();
        self.show_form_files(FileTrouble::None);
        self.with_ui(|ui| ui.global::<Wallet>().set_form(form));
        self.open_form(Form::Document, |_| {});
    }

    fn new_document(&self) -> Result<(), Failure> {
        let trip = self.current_trip()?;
        let form = DocumentForm {
            kind: self.ui.upgrade().map_or(0, |ui| ui.global::<Wallet>().get_kind()).max(0),
            expires: ui_date(trip.as_ref().map_or_else(today, |trip| trip.end)),
            trip: self.offer_trips(trip.map(|trip| trip.id))?,
            ..DocumentForm::default()
        };
        self.open_document_form(form, Vec::new());
        Ok(())
    }

    fn edit_document(&self) -> Result<(), Failure> {
        let Some(document) = self.viewed_document()? else { return Ok(()) };
        let form = DocumentForm {
            id: document.id.to_string().into(),
            kind: kind_index(document.kind),
            title: document.title.into(),
            reference: document.reference.into(),
            notes: document.notes.into(),
            has_expiry: document.expires.is_some(),
            expires: ui_date(document.expires.unwrap_or_else(today)),
            trip: self.offer_trips(document.trip)?,
        };
        self.open_document_form(form, document.files);
        Ok(())
    }

    fn show_form_files(&self, trouble: FileTrouble) {
        self.with_ui(|ui| {
            let (strings, wallet) = (ui.global::<Strings>(), ui.global::<Wallet>());
            let files = self.wallet.files.borrow();
            wallet.set_form_files(model(files.iter().map(|file| self.file_item(file, &strings))));
            wallet.set_taking(self.wallet.picking.get());
            wallet.set_trouble(trouble);
        });
    }

    fn take_document_files(&self) {
        self.wallet.picking.set(true);
        self.show_form_files(FileTrouble::None);
        if let Err(error) = system::take_files(false) {
            tracing::warn!(%error, "documents");
            self.wallet.picking.set(false);
            self.show_form_files(FileTrouble::Failed);
        }
    }

    pub(crate) fn files_taken(&self, taken: Vec<Taken>, trouble: FileTrouble) {
        let asked = self.wallet.picking.replace(false);
        if asked && self.wallet.left_at_ms.get().is_some_and(|left| (0..=PICKING_GRACE_MS).contains(&(now_ms() - left)))
        {
            // It was the picker that was in front, and this can be known
            // before the app is.
            self.wallet.left_at_ms.set(None);
        }
        let has_form = self.ui.upgrade().is_some_and(|ui| ui.global::<Trips>().get_form() == Form::Document);
        if !has_form {
            if asked || taken.is_empty() {
                // The form was closed in the meantime.
                taken.iter().for_each(|taken| drop(self.files.delete_document(taken.file.id)));
                return;
            }
            // Android ended the app behind the picker, and the form with it.
            self.with_ui(|ui| {
                ui.set_page(Page::Trips);
                ui.global::<Wallet>().set_open(true);
            });
            self.report(self.new_document());
        }
        self.wallet.added.borrow_mut().extend(taken.iter().map(|taken| taken.file.id));
        self.wallet.files.borrow_mut().extend(taken.into_iter().map(|taken| taken.file));
        self.show_form_files(trouble);
    }

    fn remove_document_file(&self, id: &str) -> Result<(), Failure> {
        let id: FileId = id.parse()?;
        self.wallet.files.borrow_mut().retain(|file| file.id != id);
        // One that is saved goes with the form, and comes back without it.
        if self.wallet.added.borrow().contains(&id) {
            self.wallet.added.borrow_mut().retain(|added| *added != id);
            self.files.delete_document(id)?;
        }
        self.show_form_files(FileTrouble::None);
        Ok(())
    }

    fn cancel_document(&self) {
        for id in self.wallet.added.take() {
            self.report(self.files.delete_document(id).map_err(Failure::from));
        }
        self.wallet.files.take();
        self.with_ui(|ui| {
            ui.global::<Trips>().set_form(Form::None);
            ui.global::<Wallet>().set_form(DocumentForm::default());
        });
    }

    fn save_document(&self, _trips: &Trips<'_>) -> Result<(), Refusal> {
        if self.wallet.picking.get() {
            return Err(Problem::Waiting.into());
        }
        let ui = self.ui.upgrade().ok_or(Problem::Failed)?;
        let form = ui.global::<Wallet>().get_form();
        let old = match form.id.as_str() {
            "" => None,
            id => self.storage.documents()?.into_iter().find(|document| document.id.to_string() == id),
        };
        let document = Document {
            id: old.as_ref().map_or_else(DocumentId::generate, |old| old.id),
            trip: self.offered_trip(form.trip),
            kind: usize::try_from(form.kind).ok().and_then(|at| DocumentKind::ALL.get(at)).copied().unwrap_or_default(),
            title: mm_domain::name(&form.title)?,
            reference: form.reference.trim().into(),
            notes: form.notes.trim().into(),
            expires: if form.has_expiry { Some(date(&form.expires).ok_or(Problem::Dates)?) } else { None },
            created_at_ms: old.as_ref().map_or_else(now_ms, |old| old.created_at_ms),
            files: self.wallet.files.borrow().clone(),
        };
        document.validate()?;
        self.storage.save_document(&document)?;
        for file in old.iter().flat_map(|old| &old.files).filter(|old| document.files.iter().all(|f| f.id != old.id)) {
            self.report(self.files.delete_document(file.id).map_err(Failure::from));
        }
        self.wallet.added.take();
        self.wallet.files.take();
        Ok(())
    }

    fn delete_document(&self) -> Result<(), Failure> {
        if let Some(document) = self.viewed_document()? {
            self.storage.delete_document(document.id)?;
            document.files.iter().try_for_each(|file| self.files.delete_document(file.id))?;
        }
        self.wallet.viewed.set(None);
        self.with_ui(|ui| {
            let wallet = ui.global::<Wallet>();
            wallet.set_deleting(false);
            wallet.set_viewing(false);
        });
        self.refresh_wallet()
    }
}

/// In a trip, its own documents and those for every trip.
fn in_reach(document: &Document, trip: Option<mm_domain::TripId>) -> bool {
    trip.is_none() || document.trip.is_none() || document.trip == trip
}

fn kind_index(kind: DocumentKind) -> i32 {
    DocumentKind::ALL.iter().position(|known| *known == kind).unwrap_or(0) as i32
}

fn document_item(document: &Document, validity: Validity, trips: &[Trip], strings: &Strings<'_>) -> DocumentItem {
    let trip = trips.iter().find(|trip| Some(trip.id) == document.trip);
    let ends = document.expires.map(|day| long_date(day, strings)).unwrap_or_default();
    DocumentItem {
        id: document.id.to_string().into(),
        kind: kind_index(document.kind),
        title: document.title.as_str().into(),
        reference: document.reference.as_str().into(),
        notes: document.notes.as_str().into(),
        trip: trip.map_or_else(|| strings.invoke_every_trip(), |trip| trip.name.as_str().into()),
        validity: match validity {
            Validity::Open => SharedString::default(),
            Validity::Good => strings.invoke_good_until(ends),
            Validity::Soon(days) => strings.invoke_ends_in(days, ends),
            Validity::BeforeTripEnds => strings.invoke_ends_before_the_trip(ends),
            Validity::Expired => strings.invoke_expired(ends),
        },
        alarming: validity.needs_attention(),
        files: document.files.len() as i32,
    }
}

fn size_text(bytes: i64, strings: &Strings<'_>) -> SharedString {
    if bytes < 1_000_000 {
        strings.invoke_kilobytes(((bytes + 999) / 1000) as i32)
    } else {
        strings.invoke_megabytes(format!("{:.1}", bytes as f64 / 1_000_000.0).into())
    }
}
