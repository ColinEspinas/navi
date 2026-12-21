//! The keys of a profile for trying, kept in its own folder.
//!
//! The user's own profile has the system keep its keys: the Credential
//! Manager of their account on Windows, their keychain on macOS. On macOS
//! the keychain lets only the program that kept a key read it back without
//! asking, and it knows a program by its signature: a build made for
//! trying, signed by nobody in particular, is a program it has never seen
//! each time it is built again, and asks the user for every key. A profile
//! for trying holds nothing worth that: it keeps its keys beside its other
//! files, readable by the user's account only, and the system is never
//! asked. The engine keeps its own key the same way: see
//! `engine::Config::system_secrets`.

use std::{
    fs, io,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

/// The folder of the profile the keys are kept in.
const FOLDER: &str = "keys";

/// The file the key called `name` is kept in, in the profile in `profile`.
pub fn file(profile: &Path, name: &str) -> PathBuf {
    profile.join(FOLDER).join(name)
}

/// The key kept in `file`, if there is one.
pub fn read(file: &Path) -> io::Result<Option<Zeroizing<String>>> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(Some(Zeroizing::new(text))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Keeps `text` in `file`, in the place of what it held, readable and
/// writable by the user's account only.
pub fn write(file: &Path, text: &str) -> io::Result<()> {
    use io::Write as _;
    if let Some(folder) = file.parent() {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            builder.mode(0o700);
        }
        builder.create(folder)?;
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(file)?.write_all(text.as_bytes())
}

/// Removes the key kept in `file`. Removing one that is not there is no
/// error.
pub fn delete(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_kept_read_back_replaced_and_removed() {
        let profile = tempfile::tempdir().expect("a folder");
        let file = file(profile.path(), "a key");
        assert_eq!(read(&file).expect("nothing to read"), None);
        write(&file, "one").expect("kept");
        write(&file, "two").expect("kept again");
        assert_eq!(
            read(&file).expect("read").as_deref().map(String::as_str),
            Some("two")
        );
        delete(&file).expect("removed");
        delete(&file).expect("removed again");
        assert_eq!(read(&file).expect("nothing to read"), None);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_reads_a_key() {
        use std::os::unix::fs::PermissionsExt as _;
        let profile = tempfile::tempdir().expect("a folder");
        let file = file(profile.path(), "a key");
        write(&file, "secret").expect("kept");
        let mode = fs::metadata(&file).expect("its file").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
