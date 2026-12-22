//! Navi as the system's default browser: whether it is, and asking to
//! become it.
//!
//! Neither system lets a program make itself the default on its own: it may
//! only offer itself, and have the user say yes. On macOS the program asks
//! the system, which asks the user. On Windows the program writes, for its
//! user alone, what says it is a browser and which links and files it
//! opens; the user then chooses it among the browsers in the system's
//! settings, which this opens at Navi's page.
//!
//! Links come back to the browser as what it is started with: the address
//! of a page, given to the running browser when there is one (see
//! `Shell::launched`).

/// Whether Navi is the browser the system opens web links with. `None` where
/// it cannot be told.
pub fn is_default() -> Option<bool> {
    platform::is_default()
}

/// Offers Navi to the system as its browser. What comes after is the
/// user's: a question from the system, or its settings opened at Navi.
pub fn make_default() -> Result<(), String> {
    platform::make_default()
}

/// What the system is to know of a browser on Windows, for its user alone:
/// keys under `HKEY_CURRENT_USER`, each with its values. `program` is the
/// full path of `navi.exe`.
#[cfg_attr(not(windows), allow(dead_code))]
fn registration(program: &str) -> Vec<(String, Vec<(&'static str, String)>)> {
    const CLIENT: &str = r"Software\Clients\StartMenuInternet\Navi";
    let open = format!("\"{program}\" \"%1\"");
    let icon = format!("{program},0");
    let mut keys = vec![
        (CLIENT.to_string(), vec![("", "Navi".to_string())]),
        (
            format!(r"{CLIENT}\Capabilities"),
            vec![
                ("ApplicationName", "Navi".to_string()),
                (
                    "ApplicationDescription",
                    "A minimal browser you can change with mods.".to_string(),
                ),
                ("ApplicationIcon", icon.clone()),
            ],
        ),
        (
            format!(r"{CLIENT}\Capabilities\StartMenu"),
            vec![("StartMenuInternet", "Navi".to_string())],
        ),
        (
            format!(r"{CLIENT}\Capabilities\URLAssociations"),
            vec![
                ("http", URL_CLASS.to_string()),
                ("https", URL_CLASS.to_string()),
            ],
        ),
        (
            format!(r"{CLIENT}\Capabilities\FileAssociations"),
            vec![
                (".htm", FILE_CLASS.to_string()),
                (".html", FILE_CLASS.to_string()),
                (".xhtml", FILE_CLASS.to_string()),
            ],
        ),
        (format!(r"{CLIENT}\DefaultIcon"), vec![("", icon.clone())]),
        (
            format!(r"{CLIENT}\shell\open\command"),
            vec![("", format!("\"{program}\""))],
        ),
        (
            r"Software\RegisteredApplications".to_string(),
            vec![("Navi", format!(r"{CLIENT}\Capabilities"))],
        ),
    ];
    for (class, name, is_link) in [
        (URL_CLASS, "Navi link", true),
        (FILE_CLASS, "Navi page", false),
    ] {
        let mut values = vec![("", name.to_string())];
        if is_link {
            values.push(("URL Protocol", String::new()));
        }
        keys.push((format!(r"Software\Classes\{class}"), values));
        keys.push((
            format!(r"Software\Classes\{class}\DefaultIcon"),
            vec![("", icon.clone())],
        ));
        keys.push((
            format!(r"Software\Classes\{class}\shell\open\command"),
            vec![("", open.clone())],
        ));
    }
    keys
}

/// The class web links are opened by when Navi opens them.
const URL_CLASS: &str = "NaviURL";
/// The class pages saved as files are opened by when Navi opens them.
const FILE_CLASS: &str = "NaviHTML";

#[cfg(windows)]
mod platform {
    use super::{URL_CLASS, registration};
    use std::{ffi::OsStr, os::windows::ffi::OsStrExt as _, ptr};
    use windows_sys::Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
            RegCloseKey, RegCreateKeyExW, RegGetValueW, RegSetValueExW,
        },
        UI::Shell::ShellExecuteW,
        UI::WindowsAndMessaging::SW_SHOWNORMAL,
    };

    /// Where the system says which class opens `https` links for the user.
    const CHOICE: &str =
        r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice";

    fn wide(text: &str) -> Vec<u16> {
        OsStr::new(text).encode_wide().chain(Some(0)).collect()
    }

    pub fn is_default() -> Option<bool> {
        let key = wide(CHOICE);
        let name = wide("ProgId");
        let mut buffer = [0u16; 128];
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
            // No choice made: the system's own browser opens links.
            return Some(false);
        }
        let length = buffer.iter().position(|&unit| unit == 0).unwrap_or(0);
        Some(String::from_utf16_lossy(&buffer[..length]) == URL_CLASS)
    }

    pub fn make_default() -> Result<(), String> {
        let program = std::env::current_exe()
            .map_err(|error| format!("couldn't find the Navi program: {error}"))?;
        let program = program.to_string_lossy();
        for (key, values) in registration(&program) {
            write(&key, &values).map_err(|code| format!("couldn't write {key} ({code})"))?;
        }
        // On a thread of its own: while it opens them, the system hands
        // the messages of the thread's windows out, and one that reached a
        // window of the browser now, in the middle of a click, would end
        // the browser.
        std::thread::Builder::new()
            .name("default-apps".into())
            .spawn(show_settings)
            .map(|_| ())
            .map_err(|error| format!("couldn't open the system's settings: {error}"))
    }

    /// Opens the system's settings, at Navi's page among the browsers.
    fn show_settings() {
        let page = wide("ms-settings:defaultapps?registeredAppUser=Navi");
        let verb = wide("open");
        // SAFETY: the strings end with a nul; the rest may be null.
        unsafe {
            ShellExecuteW(
                ptr::null_mut(),
                verb.as_ptr(),
                page.as_ptr(),
                ptr::null(),
                ptr::null(),
                SW_SHOWNORMAL,
            );
        }
    }

    /// Writes the text `values` of `key` under the user's keys, making it.
    fn write(key: &str, values: &[(&str, String)]) -> Result<(), u32> {
        let path = wide(key);
        let mut handle: HKEY = ptr::null_mut();
        // SAFETY: the path ends with a nul; the handle is written on success.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                ptr::null(),
                &mut handle,
                ptr::null_mut(),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(status);
        }
        let mut result = Ok(());
        for (name, value) in values {
            let name = wide(name);
            let value = wide(value);
            // SAFETY: the key is open; the data is the nul-ended text, its
            // size in bytes.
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
            if status != ERROR_SUCCESS {
                result = Err(status);
                break;
            }
        }
        // SAFETY: the key was opened above.
        unsafe { RegCloseKey(handle) };
        result
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use block2::RcBlock;
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    use objc2_foundation::{NSError, NSString, NSURL};

    /// The URL of the application that opens `https` links, and that of
    /// this one.
    fn applications() -> Option<(Retained<NSURL>, Retained<NSURL>)> {
        let link = NSURL::URLWithString(&NSString::from_str("https://example.org/"))?;
        // SAFETY: both are documented messages of AppKit's and Foundation's
        // shared objects, which live as long as the application.
        unsafe {
            let workspace: Retained<AnyObject> = msg_send![class!(NSWorkspace), sharedWorkspace];
            let opener: Option<Retained<NSURL>> =
                msg_send![&*workspace, URLForApplicationToOpenURL: &*link];
            let bundle: Retained<AnyObject> = msg_send![class!(NSBundle), mainBundle];
            let this: Retained<NSURL> = msg_send![&*bundle, bundleURL];
            Some((opener?, this))
        }
    }

    pub fn is_default() -> Option<bool> {
        let (opener, this) = applications()?;
        let path = |url: &NSURL| url.path().map(|path| path.to_string());
        Some(path(&opener) == path(&this))
    }

    pub fn make_default() -> Result<(), String> {
        // SAFETY: as above; the system asks the user, and tells the block
        // how it went, on a queue of its own.
        unsafe {
            let workspace: Retained<AnyObject> = msg_send![class!(NSWorkspace), sharedWorkspace];
            let bundle: Retained<AnyObject> = msg_send![class!(NSBundle), mainBundle];
            let this: Retained<NSURL> = msg_send![&*bundle, bundleURL];
            for scheme in ["http", "https"] {
                let told = RcBlock::new(|error: *mut NSError| {
                    if !error.is_null() {
                        log::warn!("Navi was not made the default browser");
                    }
                });
                let _: () = msg_send![
                    &*workspace,
                    setDefaultApplicationAtURL: &*this,
                    toOpenURLsWithScheme: &*NSString::from_str(scheme),
                    completionHandler: &*told
                ];
            }
        }
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    pub fn is_default() -> Option<bool> {
        None
    }

    pub fn make_default() -> Result<(), String> {
        Err("Can't be set as the default browser on this system yet".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navi_is_offered_for_web_links_and_pages_and_opens_them_itself() {
        let keys = registration(r"C:\Navi\navi.exe");
        let value = |key: &str, name: &str| {
            keys.iter()
                .find(|(path, _)| path == key)
                .and_then(|(_, values)| values.iter().find(|(named, _)| *named == name))
                .map(|(_, value)| value.as_str())
        };
        let client = r"Software\Clients\StartMenuInternet\Navi";
        assert_eq!(
            value(r"Software\RegisteredApplications", "Navi"),
            Some(r"Software\Clients\StartMenuInternet\Navi\Capabilities")
        );
        for scheme in ["http", "https"] {
            assert_eq!(
                value(&format!(r"{client}\Capabilities\URLAssociations"), scheme),
                Some(URL_CLASS)
            );
        }
        assert_eq!(
            value(&format!(r"{client}\Capabilities\FileAssociations"), ".html"),
            Some(FILE_CLASS)
        );
        // A link is handed over as the one thing the browser is started
        // with, quoted: an address may have spaces in it.
        assert_eq!(
            value(
                &format!(r"Software\Classes\{URL_CLASS}\shell\open\command"),
                ""
            ),
            Some(r#""C:\Navi\navi.exe" "%1""#)
        );
        assert_eq!(
            value(&format!(r"Software\Classes\{URL_CLASS}"), "URL Protocol"),
            Some("")
        );
        // Nothing is written anywhere but under the user's own keys.
        assert!(keys.iter().all(|(path, _)| path.starts_with(r"Software\")));
    }
}
