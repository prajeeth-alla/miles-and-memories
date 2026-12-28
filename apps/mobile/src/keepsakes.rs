//! What documents and the journal have in common: files that come in from the
//! system's picker, small photos for the lists, and the page that shows one
//! file on the whole screen.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use jiff::civil::Date;
use mm_domain::{Attachment, FileId, FileKind, TripId};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString};

use crate::app::{Controller, Failure, on, with_controller};
use crate::trips::model;
use crate::{App, FileTrouble, Journal, PhotoItem, Strings, Viewer, Wallet};

/// The longest side in pixels: enough to read a page that is drawn larger.
const LARGE: i32 = 2400;
const SMALL: i32 = 800;

#[derive(Default)]
pub(crate) struct KeepsakesState {
    small: RefCell<HashMap<FileId, Image>>,
    loading: RefCell<HashSet<FileId>>,
    /// The trips that a form offers, after "no trip".
    trips: RefCell<Vec<TripId>>,
    viewed: RefCell<Option<Viewed>>,
    /// Counts what the viewer asked for, so that a late answer is dropped.
    request: Cell<u64>,
}

enum Viewed {
    Photos { ids: Vec<FileId>, at: i32 },
    File { file: Attachment, page: i32 },
}

/// A file that the system's picker brought in.
#[derive(Debug, PartialEq)]
pub(crate) struct Taken {
    pub(crate) file: Attachment,
    /// When a photo was taken, if it says so.
    pub(crate) day: Option<Date>,
}

pub(crate) fn connect(ui: &App, controller: &Rc<Controller>) {
    let viewer = ui.global::<Viewer>();
    viewer.on_turn(on!(controller, c, |by| c.turn_page(by)));
    viewer.on_close(on!(controller, c, || c.close_viewer()));
}

impl Controller {
    // MARK: Files that come in

    /// The answer can come before the app is ready for it, if Android ended the
    /// app behind its picker. Then this runs once more at the start.
    pub(crate) fn use_taken_files(&self) {
        let Some((photos, taken, trouble)) = read_taken(&system::taken()) else { return };
        if photos {
            self.photos_taken(taken, trouble);
        } else {
            self.files_taken(taken, trouble);
        }
    }

    pub(crate) fn sweep_files(&self) {
        match self.files.sweep(&self.storage) {
            Ok(0) => {}
            Ok(swept) => tracing::info!(swept, "deleted files that nothing names"),
            Err(error) => tracing::warn!(%error, "can't sweep the files"),
        }
    }

    // MARK: Trips in a form

    /// The names to choose from, and the position of this trip.
    pub(crate) fn offer_trips(&self, chosen: Option<TripId>) -> Result<i32, Failure> {
        let mut trips = self.storage.trips()?;
        trips.retain(|trip| !trip.archived || Some(trip.id) == chosen);
        trips.reverse();
        self.with_ui(|ui| {
            let none = ui.global::<Strings>().invoke_no_trip();
            let names = std::iter::once(none).chain(trips.iter().map(|trip| SharedString::from(&trip.name)));
            ui.global::<Wallet>().set_trips(model(names));
        });
        let ids: Vec<_> = trips.into_iter().map(|trip| trip.id).collect();
        let at = ids.iter().position(|id| Some(*id) == chosen).map_or(0, |at| at as i32 + 1);
        self.keepsakes.trips.replace(ids);
        Ok(at)
    }

    pub(crate) fn offered_trip(&self, at: i32) -> Option<TripId> {
        let at = usize::try_from(at).ok()?.checked_sub(1)?;
        self.keepsakes.trips.borrow().get(at).copied()
    }

    /// Where the form has this trip, or 0.
    pub(crate) fn place_of_offered(&self, id: TripId) -> i32 {
        self.keepsakes.trips.borrow().iter().position(|known| *known == id).map_or(0, |at| at as i32 + 1)
    }

    // MARK: Small photos

    pub(crate) fn small_photo(&self, id: FileId) -> Image {
        self.keepsakes.small.borrow().get(&id).cloned().unwrap_or_default()
    }

    pub(crate) fn photo_item(&self, id: FileId) -> PhotoItem {
        PhotoItem {
            id: id.to_string().into(),
            picture: self.small_photo(id),
            missing: !self.files.small_photo(id).exists(),
        }
    }

    /// Has these at hand, and no others. They appear one by one.
    pub(crate) fn load_small(&self, wanted: &HashSet<FileId>) {
        self.keepsakes.small.borrow_mut().retain(|id, _| wanted.contains(id));
        let new: Vec<(FileId, PathBuf)> = {
            let (small, mut loading) = (self.keepsakes.small.borrow(), self.keepsakes.loading.borrow_mut());
            let new = wanted.iter().filter(|id| !small.contains_key(id) && loading.insert(**id));
            new.map(|id| (*id, self.files.small_photo(*id))).collect()
        };
        if new.is_empty() {
            return;
        }
        std::thread::spawn(move || {
            for (id, path) in new {
                let pixels = path.exists().then(|| read_picture(&path, false, 0, SMALL)).flatten();
                let _ = slint::invoke_from_event_loop(move || {
                    with_controller(|controller| controller.small_is_there(id, pixels.map(|(_, pixels)| pixels)));
                });
            }
        });
    }

    fn small_is_there(&self, id: FileId, pixels: Option<SharedPixelBuffer<Rgba8Pixel>>) {
        self.keepsakes.loading.borrow_mut().remove(&id);
        let Some(pixels) = pixels else { return };
        let picture = Image::from_rgba8_premultiplied(pixels);
        self.keepsakes.small.borrow_mut().insert(id, picture.clone());
        let id = SharedString::from(id.to_string());
        self.with_ui(|ui| {
            let journal = ui.global::<Journal>();
            for list in [journal.get_memories(), journal.get_highlights()] {
                change(&list, |item| item.cover_id == id, |item| item.cover = picture.clone());
            }
            for list in [journal.get_photos(), journal.get_form_photos()] {
                change(&list, |item| item.id == id, |item| item.picture = picture.clone());
            }
        });
    }

    // MARK: On the whole screen

    pub(crate) fn view_photos(&self, ids: Vec<FileId>, at: i32) {
        self.open_viewer(Viewed::Photos { ids, at });
    }

    pub(crate) fn view_file(&self, file: Attachment) {
        self.open_viewer(Viewed::File { file, page: 0 });
    }

    fn open_viewer(&self, viewed: Viewed) {
        self.with_ui(|ui| {
            let viewer = ui.global::<Viewer>();
            viewer.set_pages(match &viewed {
                Viewed::Photos { ids, .. } => ids.len() as i32,
                Viewed::File { .. } => 1,
            });
            viewer.set_of_documents(matches!(viewed, Viewed::File { .. }));
            viewer.set_title(match &viewed {
                Viewed::Photos { .. } => ui.global::<Journal>().get_memory().title,
                Viewed::File { file, .. } => file.name.as_str().into(),
            });
            viewer.set_picture(Image::default());
            viewer.set_open(true);
        });
        self.keepsakes.viewed.replace(Some(viewed));
        self.show_viewed();
    }

    fn turn_page(&self, by: i32) {
        let pages = self.ui.upgrade().map_or(1, |ui| ui.global::<Viewer>().get_pages());
        if let Some(Viewed::Photos { at: page, .. } | Viewed::File { page, .. }) =
            self.keepsakes.viewed.borrow_mut().as_mut()
        {
            *page = (*page + by).clamp(0, (pages - 1).max(0));
        }
        self.show_viewed();
    }

    pub(crate) fn close_viewer(&self) {
        self.keepsakes.viewed.take();
        self.keepsakes.request.set(self.keepsakes.request.get() + 1);
        self.with_ui(|ui| {
            let viewer = ui.global::<Viewer>();
            viewer.set_open(false);
            // Nothing of a document stays in memory.
            viewer.set_picture(Image::default());
        });
    }

    fn show_viewed(&self) {
        let (path, sealed, page, shown) = match &*self.keepsakes.viewed.borrow() {
            None => return,
            Some(Viewed::Photos { ids, at }) => {
                let Some(id) = usize::try_from(*at).ok().and_then(|at| ids.get(at)) else { return };
                (self.files.photo(*id), false, 0, *at)
            }
            Some(Viewed::File { file, page }) => (self.files.document(file.id), true, *page, *page),
        };
        let request = self.keepsakes.request.get() + 1;
        self.keepsakes.request.set(request);
        self.with_ui(|ui| {
            let viewer = ui.global::<Viewer>();
            viewer.set_page(shown);
            viewer.set_loading(true);
            viewer.set_failed(false);
        });
        std::thread::spawn(move || {
            let read = read_picture(&path, sealed, page, LARGE);
            let _ = slint::invoke_from_event_loop(move || {
                with_controller(|controller| {
                    if controller.keepsakes.request.get() == request {
                        controller.viewed_is_there(sealed, read);
                    }
                });
            });
        });
    }

    fn viewed_is_there(&self, sealed: bool, read: Option<(i32, SharedPixelBuffer<Rgba8Pixel>)>) {
        self.with_ui(|ui| {
            let viewer = ui.global::<Viewer>();
            viewer.set_loading(false);
            viewer.set_failed(read.is_none());
            viewer.set_picture(match read {
                Some((pages, pixels)) => {
                    if sealed {
                        viewer.set_pages(pages);
                    }
                    Image::from_rgba8_premultiplied(pixels)
                }
                None => Image::default(),
            });
        });
    }
}

/// Changes the items of a list that are meant.
fn change<T: Clone + 'static>(list: &ModelRc<T>, meant: impl Fn(&T) -> bool, action: impl Fn(&mut T)) {
    for row in 0..list.row_count() {
        if let Some(mut item) = list.row_data(row).filter(&meant) {
            action(&mut item);
            list.set_row_data(row, item);
        }
    }
}

fn read_picture(path: &Path, sealed: bool, page: i32, limit: i32) -> Option<(i32, SharedPixelBuffer<Rgba8Pixel>)> {
    match path
        .to_str()
        .ok_or_else(|| "a path is no text".into())
        .and_then(|path| system::picture(path, sealed, page, limit))
    {
        Ok(bytes) => pixels(&bytes),
        Err(error) => {
            tracing::warn!(%error, "a file can't be shown");
            None
        }
    }
}

/// The number of pages, and the pixels, from what `Papers.picture` returns.
fn pixels(bytes: &[u8]) -> Option<(i32, SharedPixelBuffer<Rgba8Pixel>)> {
    let (header, pixels) = bytes.split_at_checked(12)?;
    let number = |at: usize| Some(u32::from_be_bytes(header.get(at..at + 4)?.try_into().ok()?));
    let (width, height, pages) = (number(0)?, number(4)?, number(8)?);
    let expected = u64::from(width) * u64::from(height) * 4;
    if expected == 0 || pixels.len() as u64 != expected {
        return None;
    }
    Some((i32::try_from(pages).ok()?, SharedPixelBuffer::clone_from_slice(pixels, width, height)))
}

/// Reads what `MainActivity.taken` returns: whether they are photos, those that
/// are there, and what went wrong with the others.
fn read_taken(text: &str) -> Option<(bool, Vec<Taken>, FileTrouble)> {
    let mut lines = text.lines();
    let photos = match lines.next()? {
        "photos" => true,
        "documents" => false,
        _ => return None,
    };
    let (mut taken, mut trouble) = (Vec::new(), FileTrouble::None);
    for line in lines.filter(|line| !line.is_empty()) {
        match line {
            "!type" => trouble = FileTrouble::NotShown,
            "!large" => trouble = FileTrouble::TooLarge,
            _ => match read_file(line) {
                Some(file) => taken.push(file),
                None => trouble = FileTrouble::Failed,
            },
        }
    }
    Some((photos, taken, trouble))
}

fn read_file(line: &str) -> Option<Taken> {
    let mut parts = line.split('\t');
    let mut next = || parts.next();
    let (id, name, kind) = (next()?.parse().ok()?, next()?.to_owned(), next()?);
    let kind = if kind == "pdf" { FileKind::Pdf } else { FileKind::Picture };
    let bytes = next()?.parse().ok()?;
    Some(Taken { file: Attachment { id, name, kind, bytes }, day: next().and_then(|day| day.parse().ok()) })
}

/// What only Android does so far.
pub(crate) mod system {
    #[cfg(target_os = "android")]
    pub(crate) use crate::android::{
        add_to_calendar, ask_for_screen_lock, has_screen_lock, hide_in_recents, picture, take_files, taken,
    };

    #[cfg(not(target_os = "android"))]
    mod none {
        use crate::app::Failure;

        pub(crate) fn take_files(_photos: bool) -> Result<(), Failure> {
            Err("this system has no picker yet".into())
        }

        pub(crate) fn taken() -> String {
            String::new()
        }

        pub(crate) fn picture(_path: &str, _sealed: bool, _page: i32, _limit: i32) -> Result<Vec<u8>, Failure> {
            Err("this system decodes no pictures yet".into())
        }

        pub(crate) fn has_screen_lock() -> bool {
            false
        }

        pub(crate) fn ask_for_screen_lock(_title: &str) {}

        pub(crate) fn hide_in_recents(_hide: bool) {}

        pub(crate) fn add_to_calendar(_title: &str, _day: i64) -> bool {
            false
        }
    }
    #[cfg(not(target_os = "android"))]
    pub(crate) use none::*;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_picker_brings_is_read_line_by_line() {
        let id = "0193f0a0-0000-7000-8000-000000000001";
        let text = format!("photos\n{id}\t\tpicture\t2048\t2027-02-28\n!type\n{id}\t\tpicture\t7\t0000-00-00");
        let (photos, taken, trouble) = read_taken(&text).unwrap();
        assert!(photos);
        assert_eq!(trouble, FileTrouble::NotShown);
        assert_eq!(taken[0].day, Some(jiff::civil::date(2027, 2, 28)));
        assert_eq!((taken[1].day, taken[1].file.bytes), (None, 7));

        let (photos, taken, trouble) = read_taken(&format!("documents\n{id}\tvisa.pdf\tpdf\t99\t\ngarbage")).unwrap();
        assert!(!photos);
        assert_eq!(trouble, FileTrouble::Failed);
        assert_eq!((taken[0].file.name.as_str(), taken[0].file.kind), ("visa.pdf", FileKind::Pdf));

        // Nothing was chosen, and nothing was asked for.
        assert_eq!(read_taken("photos\n").unwrap(), (true, vec![], FileTrouble::None));
        assert_eq!(read_taken(""), None);
    }

    #[test]
    fn pixels_have_to_fit_their_size() {
        let mut bytes = Vec::new();
        for number in [2_u32, 1, 5] {
            bytes.extend(number.to_be_bytes());
        }
        assert!(pixels(&bytes).is_none());
        bytes.extend([255; 8]);
        let (pages, picture) = pixels(&bytes).unwrap();
        assert_eq!((pages, picture.width(), picture.height()), (5, 2, 1));
        bytes.push(0);
        assert!(pixels(&bytes).is_none());
        assert!(pixels(&[0; 12]).is_none());
    }
}
