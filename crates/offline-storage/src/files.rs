//! The files next to the database: photos, and the encrypted files of
//! documents. The database says which there should be.

use std::collections::HashSet;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use mm_domain::FileId;

use crate::{Storage, StorageError};

/// A file that nothing names may still be on its way into a form.
const FORGOTTEN: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Debug)]
pub struct Files {
    documents: PathBuf,
    photos: PathBuf,
}

impl Files {
    pub fn open(directory: &Path) -> io::Result<Self> {
        let files = Self { documents: directory.join("documents"), photos: directory.join("photos") };
        std::fs::create_dir_all(&files.documents)?;
        std::fs::create_dir_all(&files.photos)?;
        Ok(files)
    }

    #[must_use]
    pub fn documents(&self) -> &Path {
        &self.documents
    }

    #[must_use]
    pub fn photos(&self) -> &Path {
        &self.photos
    }

    #[must_use]
    pub fn document(&self, id: FileId) -> PathBuf {
        self.documents.join(id.to_string())
    }

    #[must_use]
    pub fn photo(&self, id: FileId) -> PathBuf {
        self.photos.join(format!("{id}.jpg"))
    }

    /// The same photo, small enough for a list.
    #[must_use]
    pub fn small_photo(&self, id: FileId) -> PathBuf {
        self.photos.join(format!("{id}.small.jpg"))
    }

    pub fn delete_document(&self, id: FileId) -> io::Result<()> {
        delete(&self.document(id))
    }

    pub fn delete_photo(&self, id: FileId) -> io::Result<()> {
        delete(&self.photo(id))?;
        delete(&self.small_photo(id))
    }

    /// Deletes old files that nothing in the database names, such as those of
    /// a form that was open when the app ended.
    pub fn sweep(&self, storage: &Storage) -> Result<usize, StorageError> {
        let documents = storage.documents()?;
        let memories = storage.memories()?;
        let mut known: HashSet<PathBuf> =
            documents.iter().flat_map(|document| &document.files).map(|file| self.document(file.id)).collect();
        for photo in memories.iter().flat_map(|memory| &memory.photos) {
            known.extend([self.photo(*photo), self.small_photo(*photo)]);
        }
        let mut swept = 0;
        for directory in [&self.documents, &self.photos] {
            for entry in std::fs::read_dir(directory)? {
                let entry = entry?;
                let age = SystemTime::now().duration_since(entry.metadata()?.modified()?).unwrap_or_default();
                if age > FORGOTTEN && !known.contains(&entry.path()) {
                    std::fs::remove_file(entry.path())?;
                    swept += 1;
                }
            }
        }
        Ok(swept)
    }
}

fn delete(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::keepsakes::tests::{document, memory};

    /// A directory that goes when the test ends.
    pub(crate) struct Place(pub(crate) PathBuf);

    impl Place {
        pub(crate) fn new() -> (Self, Files) {
            let path = std::env::temp_dir().join(format!("mm-files-{}", FileId::generate()));
            let files = Files::open(&path).unwrap();
            (Self(path), files)
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write(path: &Path, days_old: u64) {
        let file = std::fs::File::create(path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(days_old * 86_400)).unwrap();
    }

    #[test]
    fn only_old_files_that_nothing_names_are_swept() {
        let (_place, files) = Place::new();
        let storage = Storage::in_memory().unwrap();
        let (document, memory) = (document(None), memory(None));
        storage.save_document(&document).unwrap();
        storage.save_memory(&memory).unwrap();
        let kept =
            [files.document(document.files[0].id), files.photo(memory.photos[0]), files.small_photo(memory.photos[0])];
        let (old, new) = (files.photo(FileId::generate()), files.document(FileId::generate()));
        kept.iter().chain([&old]).for_each(|path| write(path, 3));
        write(&new, 0);
        assert_eq!(files.sweep(&storage).unwrap(), 1);
        assert!(!old.exists() && new.exists() && kept.iter().all(|path| path.exists()));
    }
}
