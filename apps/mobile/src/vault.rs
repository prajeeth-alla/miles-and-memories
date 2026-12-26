//! Keeps the sign-in where the system keeps such things: encrypted with a key
//! of the phone's keystore on Android, and in the keychain on iOS. It is not in
//! the database, which goes into backups.

use std::path::Path;

use crate::app::Failure;

#[cfg(not(target_os = "ios"))]
mod store {
    use std::io::ErrorKind;

    use super::{Failure, Path};

    const FILE: &str = "session";

    pub(crate) fn load(directory: &Path) -> Result<Option<Vec<u8>>, Failure> {
        match std::fs::read(directory.join(FILE)) {
            Ok(sealed) => open(&sealed).map(Some),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub(crate) fn save(directory: &Path, secret: &[u8]) -> Result<(), Failure> {
        let new = directory.join("session.new");
        write_private(&new, &seal(secret)?)?;
        Ok(std::fs::rename(new, directory.join(FILE))?)
    }

    pub(crate) fn clear(directory: &Path) -> Result<(), Failure> {
        match std::fs::remove_file(directory.join(FILE)) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true).mode(0o600).open(path)?.write_all(bytes)
    }

    #[cfg(target_os = "android")]
    use crate::android::{seal, unseal as open};

    /// The desktop is for development: the file is private, but not encrypted.
    #[cfg(not(target_os = "android"))]
    fn seal(secret: &[u8]) -> Result<Vec<u8>, Failure> {
        Ok(secret.to_vec())
    }

    #[cfg(not(target_os = "android"))]
    fn open(sealed: &[u8]) -> Result<Vec<u8>, Failure> {
        Ok(sealed.to_vec())
    }
}

#[cfg(target_os = "ios")]
mod store {
    use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};

    use super::{Failure, Path};

    const SERVICE: &str = "app.milesandmemories";
    const ACCOUNT: &str = "session";
    /// errSecItemNotFound
    const NOT_FOUND: i32 = -25300;

    pub(crate) fn load(_directory: &Path) -> Result<Option<Vec<u8>>, Failure> {
        match get_generic_password(SERVICE, ACCOUNT) {
            Ok(secret) => Ok(Some(secret)),
            Err(error) if error.code() == NOT_FOUND => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub(crate) fn save(_directory: &Path, secret: &[u8]) -> Result<(), Failure> {
        Ok(set_generic_password(SERVICE, ACCOUNT, secret)?)
    }

    pub(crate) fn clear(_directory: &Path) -> Result<(), Failure> {
        match delete_generic_password(SERVICE, ACCOUNT) {
            Err(error) if error.code() != NOT_FOUND => Err(error.into()),
            _ => Ok(()),
        }
    }
}

pub(crate) use store::{clear, load, save};

#[cfg(all(test, not(any(target_os = "android", target_os = "ios"))))]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_kept_replaced_and_forgotten() {
        let directory = std::env::temp_dir().join(format!("mm-vault-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        assert_eq!(load(&directory).unwrap(), None);
        save(&directory, b"first").unwrap();
        save(&directory, b"second").unwrap();
        assert_eq!(load(&directory).unwrap().as_deref(), Some(&b"second"[..]));
        clear(&directory).unwrap();
        clear(&directory).unwrap();
        assert_eq!(load(&directory).unwrap(), None);
        std::fs::remove_dir_all(&directory).unwrap();
    }
}
