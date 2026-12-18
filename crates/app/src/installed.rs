//! The entry Navi's Windows installer leaves in the system's list of
//! programs (Settings → Apps), under the user's keys: its version is the
//! one installed, and the browser updates itself without the installer.
//! Each start puts the running version there, when the entry is that of the
//! folder the browser runs from.

/// Where the installer writes its entry.
#[cfg_attr(not(windows), allow(dead_code))]
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Navi";

/// Puts the running version in the installer's entry, if this browser was
/// installed by it. Nothing is told of a failure: the entry is the system's
/// list, not the browser.
pub fn note_version() {
    #[cfg(windows)]
    platform::note_version(env!("CARGO_PKG_VERSION"));
}

/// Whether `location`, as the installer wrote it (quoted), names `folder`.
#[cfg_attr(not(windows), allow(dead_code))]
fn names(location: &str, folder: &std::path::Path) -> bool {
    let location = location.trim().trim_matches('"').trim_end_matches('\\');
    let folder = folder.to_string_lossy();
    let folder = folder.trim_end_matches('\\');
    !location.is_empty() && location.eq_ignore_ascii_case(folder)
}

#[cfg(windows)]
mod platform {
    use super::{ENTRY, names};
    use std::{ffi::OsStr, os::windows::ffi::OsStrExt as _, ptr};
    use windows_sys::Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey,
            RegGetValueW, RegOpenKeyExW, RegSetValueExW,
        },
    };

    fn wide(text: &str) -> Vec<u16> {
        OsStr::new(text).encode_wide().chain(Some(0)).collect()
    }

    /// The text value `name` of the entry, if it has one.
    fn read(name: &str) -> Option<String> {
        let key = wide(ENTRY);
        let name = wide(name);
        let mut buffer = [0u16; 1024];
        let mut size = std::mem::size_of_val(&buffer) as u32;
        // SAFETY: the strings end with a nul, and the buffer is as large as
        // the size said.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        let length = buffer.iter().position(|&unit| unit == 0).unwrap_or(0);
        Some(String::from_utf16_lossy(&buffer[..length]))
    }

    pub fn note_version(version: &str) {
        let Some(location) = read("InstallLocation") else {
            return;
        };
        let Some(folder) = std::env::current_exe()
            .ok()
            .and_then(|program| program.parent().map(|folder| folder.to_path_buf()))
        else {
            return;
        };
        if !names(&location, &folder) || read("DisplayVersion").as_deref() == Some(version) {
            return;
        }
        let key = wide(ENTRY);
        let mut handle: HKEY = ptr::null_mut();
        // SAFETY: the path ends with a nul; the handle is written on success.
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut handle,
            )
        };
        if status != ERROR_SUCCESS {
            return;
        }
        let name = wide("DisplayVersion");
        let value = wide(version);
        // SAFETY: the key is open; the data is the nul-ended text, its size
        // in bytes.
        let status = unsafe {
            RegSetValueExW(
                handle,
                name.as_ptr(),
                0,
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        };
        // SAFETY: the key was opened above.
        unsafe { RegCloseKey(handle) };
        if status != ERROR_SUCCESS {
            log::warn!("the installed version was not noted ({status})");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_entry_is_this_install_s_whatever_its_quotes_and_case() {
        let folder = Path::new(r"C:\Users\ada\AppData\Local\Programs\Navi");
        assert!(names(
            r#""C:\Users\ada\AppData\Local\Programs\Navi""#,
            folder
        ));
        assert!(names(r"c:\users\ada\appdata\local\programs\navi\", folder));
        assert!(!names(r#""C:\Users\ada\Downloads\Navi""#, folder));
        assert!(!names("", folder));
    }
}
