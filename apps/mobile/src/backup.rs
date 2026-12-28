//! Backup files: where they are saved and read is the person's choice, in the
//! system's own file picker.

use std::fs::File;
use std::sync::{Mutex, PoisonError};

use mm_offline_storage::{Backup, Restored, StorageError};

use crate::app::{Controller, Failure, now_ms, with_controller};
use crate::{App, Strings};
use slint::{ComponentHandle, SharedString};

#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(target_os = "android"), allow(dead_code, reason = "only Android has the picker so far"))]
pub(crate) enum Purpose {
    Save,
    Restore,
}

/// The file that was picked, or none if it can't be opened. Android may have
/// ended the app behind its picker, so the answer can come before the app is
/// ready for it.
static PICKED: Mutex<Option<(Purpose, Option<File>)>> = Mutex::new(None);

#[cfg_attr(not(target_os = "android"), allow(dead_code, reason = "only Android has the picker so far"))]
pub(crate) fn picked(purpose: Purpose, file: Option<File>) {
    *PICKED.lock().unwrap_or_else(PoisonError::into_inner) = Some((purpose, file));
    let _ = slint::invoke_from_event_loop(|| with_controller(|controller| controller.use_picked_file()));
}

impl Controller {
    pub(crate) fn pick_backup(&self, purpose: Purpose) {
        self.say(|_| SharedString::default());
        let name = format!("miles-and-memories-{}.backup", jiff::Zoned::now().date());
        #[cfg(target_os = "android")]
        let result = crate::android::choose_file(purpose, &name);
        #[cfg(not(target_os = "android"))]
        let result: Result<(), Failure> = Err(format!("no file picker for {purpose:?} of {name}").into());
        if let Err(error) = result {
            self.backup_failed(purpose, &error);
        }
    }

    pub(crate) fn use_picked_file(&self) {
        let picked = PICKED.lock().unwrap_or_else(PoisonError::into_inner).take();
        match picked {
            None => {}
            Some((purpose, None)) => self.backup_failed(purpose, &"the file can't be opened".into()),
            Some((Purpose::Save, Some(mut file))) => {
                let backup = self.storage.back_up(now_ms());
                let files = self.files.clone();
                // The file may be in a cloud, which takes its time.
                self.in_background(
                    Purpose::Save,
                    move || Ok(backup?.write(&files, &mut file)?),
                    |controller, ()| {
                        controller.say(|strings| strings.invoke_backup_saved());
                        Ok(())
                    },
                );
            }
            Some((Purpose::Restore, Some(file))) => {
                let files = self.files.clone();
                let read = move || Ok(Backup::read(file, &files)?);
                self.in_background(Purpose::Restore, read, |controller, (backup, photos)| {
                    let restored = controller.storage.restore(&backup).inspect_err(|_| {
                        photos.iter().for_each(|photo| drop(controller.files.delete_photo(*photo)));
                    })?;
                    controller.refresh_places()?;
                    controller.refresh_trips()?;
                    controller.say(|strings| {
                        let Restored { trips, places, documents, memories } = restored;
                        let all = [trips, places, documents, memories, photos.len()];
                        if all == [0; 5] {
                            return strings.invoke_nothing_to_restore();
                        }
                        let [trips, places, documents, memories, photos] = all.map(|count| count as i32);
                        strings.invoke_restored(trips, places, documents, memories, photos)
                    });
                    Ok(())
                });
            }
        }
    }

    fn in_background<T: Send + 'static>(
        &self,
        purpose: Purpose,
        work: impl FnOnce() -> Result<T, Box<dyn std::error::Error + Send + Sync>> + Send + 'static,
        then: impl FnOnce(&Controller, T) -> Result<(), Failure> + Send + 'static,
    ) {
        std::thread::spawn(move || {
            let result = work();
            let _ = slint::invoke_from_event_loop(move || {
                with_controller(|controller| {
                    let result = result.map_err(|error| -> Failure { error }).and_then(|value| then(controller, value));
                    if let Err(error) = result {
                        controller.backup_failed(purpose, &error);
                    }
                });
            });
        });
    }

    fn backup_failed(&self, purpose: Purpose, error: &Failure) {
        tracing::warn!(%error, ?purpose, "backup");
        self.say(|strings| match (purpose, error.downcast_ref()) {
            (Purpose::Save, _) => strings.invoke_backup_failed(),
            (Purpose::Restore, Some(StorageError::NewerSchema { .. })) => strings.invoke_backup_too_new(),
            (Purpose::Restore, Some(StorageError::Corrupt(_))) => strings.invoke_not_a_backup(),
            (Purpose::Restore, _) => strings.invoke_restore_failed(),
        });
    }

    fn say(&self, text: impl FnOnce(&Strings<'_>) -> SharedString) {
        self.with_ui(|ui: &App| ui.set_backup_news(text(&ui.global::<Strings>())));
    }
}
