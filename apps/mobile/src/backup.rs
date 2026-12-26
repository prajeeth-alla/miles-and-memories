//! Backup files: where they are saved and read is the person's choice, in the
//! system's own file picker.

use std::fs::File;
use std::io::{Read, Write};
use std::sync::{Mutex, PoisonError};

use mm_offline_storage::{Backup, StorageError};

use crate::app::{Controller, Failure, now_ms, with_controller};
use crate::{App, Strings};
use slint::{ComponentHandle, SharedString};

/// More than anyone types, and little enough to hold in memory.
const LARGEST: u64 = 64 * 1024 * 1024;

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
        let name = format!("miles-and-memories-{}.json", jiff::Zoned::now().date());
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
                let json = self.storage.back_up(now_ms()).and_then(|backup| backup.to_json());
                // The file may be in a cloud, which takes its time.
                self.in_background(
                    Purpose::Save,
                    move || Ok(file.write_all(&json?)?),
                    |controller, ()| {
                        controller.say(|strings| strings.invoke_backup_saved());
                        Ok(())
                    },
                );
            }
            Some((Purpose::Restore, Some(file))) => {
                let read = move || {
                    let mut json = Vec::new();
                    if file.take(LARGEST + 1).read_to_end(&mut json)? as u64 > LARGEST {
                        return Err(StorageError::Corrupt("too large for a backup".into()).into());
                    }
                    Ok(Backup::from_json(&json)?)
                };
                self.in_background(Purpose::Restore, read, |controller, backup| {
                    let restored = controller.storage.restore(&backup)?;
                    controller.refresh_places()?;
                    controller.refresh_trips()?;
                    controller.say(|strings| {
                        if restored.trips + restored.places == 0 {
                            strings.invoke_nothing_to_restore()
                        } else {
                            strings.invoke_restored(restored.trips as i32, restored.places as i32)
                        }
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
