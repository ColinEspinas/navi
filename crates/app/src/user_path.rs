//! The `PATH` the user's programs are found on: the one of their shell.
//!
//! On macOS, a program opened from the Dock or the Finder gets the few
//! folders launchd gives (`/usr/bin:/bin:/usr/sbin:/sbin`), not the
//! `PATH` the user's shell makes: tools installed through Homebrew, nvm,
//! Volta or asdf are not on it, and a tool installed through npm, a script
//! run by `node`, finds no `node`. So, as other programs with a window do,
//! the browser asks the user's login shell once for its `PATH`, away from
//! the window, and looks for the tools it runs there, and gives that
//! `PATH` to them. A shell that fails or takes too long leaves the
//! browser's own `PATH` with the folders tools are most often installed
//! in.
//!
//! On Windows a program gets the `PATH` of the one that starts it, which
//! may be as it was days ago: a tool installed since, such as Node.js, is
//! not on it. So the one the system has now, for the computer and for the
//! user, is read too, each time: a tool installed while the browser runs
//! is found at once.

use std::{
    borrow::Cow,
    ffi::{OsStr, OsString},
    sync::OnceLock,
};

/// The `PATH` of the user's shell, once read.
static PATH: OnceLock<OsString> = OnceLock::new();

/// Starts reading the shell's `PATH` on a thread of its own, for it to be
/// read when a tool is first looked for.
pub fn start_reading() {
    if cfg!(windows) || PATH.get().is_some() {
        return;
    }
    let started = std::thread::Builder::new()
        .name("user-path".into())
        .spawn(|| {
            path();
        });
    if let Err(error) = started {
        log::warn!("the shell's PATH could not be read: {error}");
    }
}

/// The `PATH` tools are looked for on and run with. Waits for the shell's
/// answer, a few seconds at most: not to be called from the window's
/// thread.
pub fn path() -> Cow<'static, OsStr> {
    if cfg!(windows) {
        return Cow::Owned(read());
    }
    Cow::Borrowed(PATH.get_or_init(read))
}

/// Whether the `PATH` is known whole: what is not on it is not there.
pub fn is_known() -> bool {
    cfg!(windows) || PATH.get().is_some()
}

/// The `PATH` as it is known now, without waiting for the shell: its
/// answer once it came, the browser's own `PATH` with the usual folders
/// before.
pub fn path_now() -> Cow<'static, OsStr> {
    match PATH.get() {
        Some(path) => Cow::Borrowed(path),
        None => Cow::Owned(fallback()),
    }
}

/// Gives `path` to `command`, for the programs it starts to be found as
/// the user's shell finds them: `node`, for a tool that is a script run by
/// it.
pub fn give(command: &mut std::process::Command, path: &OsStr) {
    command.env("PATH", path);
}

#[cfg(windows)]
fn read() -> OsString {
    let own = std::env::var_os("PATH").unwrap_or_default();
    let system = registry::paths();
    let under = |variable: &str, folder: &str| {
        std::env::var_os(variable).map(|at| std::path::PathBuf::from(at).join(folder))
    };
    // Where Node.js and what npm installs are most often.
    let usual = [
        under("ProgramFiles", "nodejs"),
        under("LOCALAPPDATA", r"mise\shims"),
        under("USERPROFILE", r".volta\bin"),
        under("APPDATA", "npm"),
    ];
    let given = std::iter::once(own.as_os_str())
        .chain(system.iter().map(OsString::as_os_str))
        .flat_map(std::env::split_paths);
    joined(given.chain(usual.into_iter().flatten()))
}

#[cfg(windows)]
mod registry {
    //! The `PATH` as the system has it now.

    use std::{
        ffi::{OsStr, OsString},
        os::windows::ffi::{OsStrExt as _, OsStringExt as _},
        ptr,
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS},
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
        },
    };

    /// The computer's, then the user's.
    pub fn paths() -> Vec<OsString> {
        let machine = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
        [
            (HKEY_LOCAL_MACHINE, machine),
            (HKEY_CURRENT_USER, "Environment"),
        ]
        .into_iter()
        .filter_map(|(root, key)| read(root, key))
        .collect()
    }

    /// The value `Path` of `key`, the variables it names replaced.
    fn read(root: HKEY, key: &str) -> Option<OsString> {
        let wide =
            |text: &str| -> Vec<u16> { OsStr::new(text).encode_wide().chain(Some(0)).collect() };
        let (key, name) = (wide(key), wide("Path"));
        let mut buffer = vec![0u16; 4096];
        loop {
            let mut size = (buffer.len() * 2) as u32;
            // SAFETY: the strings end with a nul, and the buffer is as
            // large as the size says.
            let status = unsafe {
                RegGetValueW(
                    root,
                    key.as_ptr(),
                    name.as_ptr(),
                    RRF_RT_REG_SZ,
                    ptr::null_mut(),
                    buffer.as_mut_ptr().cast(),
                    &mut size,
                )
            };
            match status {
                ERROR_SUCCESS => break,
                // An environment variable is no longer than 32767.
                ERROR_MORE_DATA if buffer.len() < 1 << 17 => {
                    buffer.resize(buffer.len() * 2, 0);
                }
                _ => return None,
            }
        }
        let length = buffer.iter().position(|&unit| unit == 0)?;
        Some(OsString::from_wide(&buffer[..length]))
    }
}

#[cfg(windows)]
fn fallback() -> OsString {
    read()
}

#[cfg(not(windows))]
fn read() -> OsString {
    let shell = shell::read();
    if shell.is_none() {
        log::warn!("the shell's PATH could not be read: tools are looked for on the browser's own");
    }
    merged(
        shell.as_deref().map(OsStr::new),
        std::env::var_os("PATH").as_deref(),
        dirs::home_dir().as_deref(),
    )
}

#[cfg(not(windows))]
fn fallback() -> OsString {
    merged(
        None,
        std::env::var_os("PATH").as_deref(),
        dirs::home_dir().as_deref(),
    )
}

/// The folders tools are most often installed in, under the user's home
/// for those that start with `~/`.
const USUAL_FOLDERS: [&str; 6] = [
    "/opt/homebrew/bin",
    "/usr/local/bin",
    "~/.local/bin",
    "~/.volta/bin",
    "~/.asdf/shims",
    "~/.cargo/bin",
];

/// The `PATH` made of the shell's folders, then the browser's own, then
/// the usual folders, each once and in that order.
#[cfg_attr(windows, allow(dead_code))]
fn merged(shell: Option<&OsStr>, own: Option<&OsStr>, home: Option<&std::path::Path>) -> OsString {
    use std::path::PathBuf;
    let usual = USUAL_FOLDERS
        .iter()
        .filter_map(|folder| match folder.strip_prefix("~/") {
            Some(under) => home.map(|home| home.join(under)),
            None => Some(PathBuf::from(folder)),
        });
    let given = [shell, own]
        .into_iter()
        .flatten()
        .flat_map(std::env::split_paths);
    joined(given.chain(usual))
}

/// The `PATH` of `given`, each folder once, in that order.
fn joined(given: impl Iterator<Item = std::path::PathBuf>) -> OsString {
    let mut folders: Vec<std::path::PathBuf> = Vec::new();
    for folder in given {
        // An empty folder in a PATH means the current one: not where a
        // tool is to be found from a browser. One with the separator in
        // its name, under an odd home, cannot be in a PATH at all.
        if !folder.as_os_str().is_empty()
            && !folders.contains(&folder)
            && std::env::join_paths([&folder]).is_ok()
        {
            folders.push(folder);
        }
    }
    std::env::join_paths(folders).unwrap_or_default()
}

#[cfg(not(windows))]
mod shell {
    //! The user's login shell, asked for its `PATH`.

    use std::{
        io::Read as _,
        path::Path,
        process::{Command, Stdio},
        sync::mpsc,
        time::Duration,
    };

    /// How long the shell may take to start and answer.
    const TIME: Duration = Duration::from_secs(5);
    /// What the shell prints before and after its `PATH`, for what its
    /// startup files print to be told from it.
    const BEFORE: &str = "_NAVI_PATH_BEGINS_7c1e_";
    const AFTER: &str = "_NAVI_PATH_ENDS_7c1e_";
    /// Set for the shell, for startup files that would rather not do
    /// everything when it is a program asking.
    const ASKING: &str = "NAVI_READING_PATH";

    /// The `PATH` of the user's login shell, interactive for it to read
    /// the files most set it in (`.zshrc`, where nvm is loaded): `None`
    /// when it could not be had in time.
    pub fn read() -> Option<String> {
        let shell = std::env::var_os("SHELL")
            .filter(|shell| Path::new(shell).is_absolute())
            .unwrap_or_else(|| {
                if cfg!(target_os = "macos") {
                    "/bin/zsh"
                } else {
                    "/bin/sh"
                }
                .into()
            });
        let script = format!("printf '%s%s%s' '{BEFORE}' \"$PATH\" '{AFTER}'");
        let mut child = Command::new(&shell)
            .args(["-i", "-l", "-c", &script])
            .env(ASKING, "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| log::warn!("{} could not be started: {error}", shell.display()))
            .ok()?;
        let mut out = child.stdout.take()?;
        let (answered, answer) = mpsc::channel();
        // Read until the end is printed: a program the startup files left
        // running may hold the output open past the shell.
        std::thread::spawn(move || {
            let mut read = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match out.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        read.extend_from_slice(&chunk[..count]);
                        if read.windows(AFTER.len()).any(|at| at == AFTER.as_bytes()) {
                            break;
                        }
                    }
                }
            }
            let _ = answered.send(read);
        });
        let printed = answer.recv_timeout(TIME);
        if printed.is_err() {
            log::warn!(
                "{} did not say its PATH within {} seconds",
                shell.display(),
                TIME.as_secs()
            );
        }
        // Its logout files are of no use here.
        let _ = child.kill();
        let _ = child.wait();
        super::between_markers(&String::from_utf8_lossy(&printed.ok()?), BEFORE, AFTER)
            .map(str::to_string)
    }
}

/// What was printed between `before` and `after`, when it looks like a
/// `PATH`: what else the shell printed is left out.
#[cfg_attr(windows, allow(dead_code))]
fn between_markers<'a>(printed: &'a str, before: &str, after: &str) -> Option<&'a str> {
    let end = printed.find(after)?;
    let start = printed[..end].rfind(before)? + before.len();
    let path = printed[start..end].trim();
    (!path.is_empty() && path.contains('/')).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    #[test]
    fn the_path_is_what_is_between_the_markers() {
        let printed = "Last login: today\n\u{1b}]7;file://mac\u{7}welcome!\n<<<\
            /opt/homebrew/bin:/usr/bin:/bin>>>bye\n";
        assert_eq!(
            between_markers(printed, "<<<", ">>>"),
            Some("/opt/homebrew/bin:/usr/bin:/bin")
        );
    }

    #[test]
    fn no_path_is_read_from_what_has_no_markers_or_nothing_between() {
        assert_eq!(between_markers("/usr/bin:/bin", "<<<", ">>>"), None);
        assert_eq!(between_markers("<<</usr/bin:/bin", "<<<", ">>>"), None);
        assert_eq!(between_markers("<<<>>>", "<<<", ">>>"), None);
        assert_eq!(between_markers("<<<  \n>>>", "<<<", ">>>"), None);
        assert_eq!(
            between_markers("<<<command not found>>>", "<<<", ">>>"),
            None
        );
    }

    #[test]
    fn a_begin_marker_printed_before_the_answer_is_not_taken_for_it() {
        let printed = "<<<half a line\n<<</usr/bin>>>";
        assert_eq!(between_markers(printed, "<<<", ">>>"), Some("/usr/bin"));
    }

    /// A `PATH` of `folders`, with the separator of the system the tests
    /// run on.
    fn path_of(folders: &[&str]) -> OsString {
        std::env::join_paths(folders).expect("path")
    }

    fn folders(path: &OsStr) -> Vec<PathBuf> {
        std::env::split_paths(path).collect()
    }

    #[test]
    fn the_shell_comes_first_then_the_browser_then_the_usual_folders_each_once() {
        let home = Path::new("/Users/me");
        let path = merged(
            Some(&path_of(&[
                "/Users/me/.nvm/versions/node/v26/bin",
                "/opt/homebrew/bin",
                "/usr/bin",
            ])),
            Some(&path_of(&["/usr/bin", "/bin", "", "/usr/sbin"])),
            Some(home),
        );
        let expected: Vec<PathBuf> = vec![
            "/Users/me/.nvm/versions/node/v26/bin".into(),
            "/opt/homebrew/bin".into(),
            "/usr/bin".into(),
            "/bin".into(),
            "/usr/sbin".into(),
            "/usr/local/bin".into(),
            home.join(".local/bin"),
            home.join(".volta/bin"),
            home.join(".asdf/shims"),
            home.join(".cargo/bin"),
        ];
        assert_eq!(folders(&path), expected);
    }

    #[test]
    fn without_the_shell_or_a_home_the_browsers_own_path_and_the_usual_folders_are_left() {
        let path = merged(None, Some(&path_of(&["/usr/bin", "/bin"])), None);
        let expected: Vec<PathBuf> = ["/usr/bin", "/bin", "/opt/homebrew/bin", "/usr/local/bin"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(folders(&path), expected);
    }

    #[cfg(windows)]
    #[test]
    fn on_windows_the_path_has_the_browsers_own_then_what_the_system_has_now() {
        let own = std::env::var_os("PATH").unwrap_or_default();
        let found = folders(&path());
        let first = folders(&own)
            .into_iter()
            .find(|f| !f.as_os_str().is_empty());
        assert_eq!(found.first(), first.as_ref());
        let system: Vec<PathBuf> = registry::paths().iter().flat_map(|p| folders(p)).collect();
        // Every Windows has its own folders there, the variables replaced.
        assert!(!system.is_empty());
        for folder in system.iter().filter(|f| !f.as_os_str().is_empty()) {
            assert!(found.contains(folder), "{} is missing", folder.display());
        }
        let root = PathBuf::from(std::env::var_os("SystemRoot").expect("a system folder"));
        assert!(system.iter().any(|folder| folder.starts_with(&root)));
    }
}
