//! Installed apps as the system knows them: a program of its own in its
//! menu of programs, which starts the browser on the app, and a window the
//! taskbar tells apart from the browser's.
//!
//! On Windows an app is a shortcut in the Start menu, in a folder of the
//! apps (see [`FOLDER`]): it starts the browser's program with
//! `--app <id>`, shows the app's icon, kept as an ICO file in the profile,
//! and names the app's own AppUserModelID. The app's windows name the same
//! one, so the taskbar groups them apart from the browser's, under the
//! app's icon, and pins the app and not the browser.
//!
//! On macOS an app is a small application bundle in `~/Applications`, in
//! the same folder, whose program starts the browser's program with
//! `--app <id>`: the browser that runs takes it, as it takes any start.
//!
//! A profile for trying things out keeps its apps in a folder of its own,
//! never among those of the user's own profile.

use browser_core::web_apps::{AppId, InstalledApp, shortcut_name};
use std::path::{Path, PathBuf};

use crate::web_app_install::{self, Drawn};

/// The folder of the apps' shortcuts, among the system's programs.
pub const FOLDER: &str = "Navi Apps";
/// The same, for a profile for trying things out.
pub const TRYING_FOLDER: &str = "Navi Apps (profile for trying)";

/// What an app's icon is called in its folder of the profile.
const ICON_PNG: &str = "icon.png";
const ICON_ICO: &str = "icon.ico";
const ICON_ICNS: &str = "icon.icns";

/// The folder of the apps, by the profile it is for.
pub fn folder_name(for_trying: bool) -> &'static str {
    if for_trying { TRYING_FOLDER } else { FOLDER }
}

/// What the system knows an app's windows and shortcut by, to group them
/// apart from the browser's. Windows only: the Dock knows a program's
/// windows by their program.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn app_user_model_id(id: AppId, for_trying: bool) -> String {
    match for_trying {
        false => format!("Navi.App.{}", id.name()),
        true => format!("Navi.TryingApp.{}", id.name()),
    }
}

/// The arguments the program is started with to open the app.
pub fn arguments(id: AppId) -> String {
    format!("{} {}", browser_core::web_apps::SWITCH, id.name())
}

/// Where a shortcut for `name`, with `extension`, goes in `folder`: under
/// the app's name, made fit for a file, with a number after it when
/// another file has that name already.
pub fn shortcut_path(
    folder: &Path,
    name: &str,
    extension: &str,
    taken: impl Fn(&Path) -> bool,
) -> PathBuf {
    let stem = shortcut_name(name);
    (1..)
        .map(|number| match number {
            1 => folder.join(format!("{stem}.{extension}")),
            number => folder.join(format!("{stem} {number}.{extension}")),
        })
        .find(|path| !taken(path))
        .unwrap_or_else(|| folder.join(format!("{stem}.{extension}")))
}

/// The folder of the icons of the app `id`, in `apps`, the profile's.
pub fn icon_folder(apps: &Path, id: AppId) -> PathBuf {
    apps.join(id.name())
}

/// The app's icon, as a PNG, if it was kept.
pub fn icon_png(apps: &Path, id: AppId) -> Option<Vec<u8>> {
    std::fs::read(icon_folder(apps, id).join(ICON_PNG)).ok()
}

/// Keeps the app's icon in the profile, then makes the app a program of
/// the system. Gives where its shortcut is, or why there is none: the app
/// is installed all the same, and opens from the browser.
pub fn install(
    app: &InstalledApp,
    drawn: &Drawn,
    apps: &Path,
    for_trying: bool,
) -> Result<PathBuf, String> {
    let folder = icon_folder(apps, app.id);
    std::fs::create_dir_all(&folder)
        .map_err(|error| format!("couldn't make {}: {error}", folder.display()))?;
    let write = |name: &str, bytes: &[u8]| {
        let path = folder.join(name);
        std::fs::write(&path, bytes)
            .map(|()| path.clone())
            .map_err(|error| format!("couldn't write {}: {error}", path.display()))
    };
    if let Some(png) = drawn.largest() {
        write(ICON_PNG, png)?;
    }
    let program = std::env::current_exe()
        .map_err(|error| format!("couldn't find the browser's program: {error}"))?;
    // With no icon drawn, the shortcut shows the browser's.
    let drawn_icon = !drawn.pngs.is_empty();
    if cfg!(windows) {
        let ico = match drawn_icon {
            true => write(ICON_ICO, &web_app_install::ico(drawn))?,
            false => program.clone(),
        };
        platform::make_shortcut(app, &program, &ico, for_trying)
    } else if cfg!(target_os = "macos") {
        let icns = match drawn_icon {
            true => write(ICON_ICNS, &web_app_install::icns(drawn))?,
            false => PathBuf::new(),
        };
        platform::make_shortcut(app, &program, &icns, for_trying)
    } else {
        Err("Apps can't be added to this system's menu yet".into())
    }
}

/// Takes away what made the app a program of the system, and its icons.
pub fn uninstall(app: &InstalledApp, apps: &Path) {
    if let Some(shortcut) = &app.shortcut {
        platform::remove_shortcut(Path::new(shortcut));
    }
    let folder = icon_folder(apps, app.id);
    if folder.exists()
        && let Err(error) = std::fs::remove_dir_all(&folder)
    {
        log::warn!("the icons of an app could not be deleted: {error}");
    }
}

/// Has the system know `window` as one of the app's: the taskbar groups it
/// with the app's shortcut and shows its icon, and pinning it pins the app.
pub fn mark_window(
    window: &impl raw_window_handle::HasWindowHandle,
    app: &InstalledApp,
    apps: &Path,
    for_trying: bool,
) {
    let ico = icon_folder(apps, app.id).join(ICON_ICO);
    platform::mark_window(window, app, &ico, for_trying);
}

#[cfg(windows)]
mod platform {
    use super::{app_user_model_id, arguments, folder_name, shortcut_path};
    use browser_core::web_apps::InstalledApp;
    use std::path::{Path, PathBuf};
    use windows::{
        Win32::{
            Foundation::{HWND, PROPERTYKEY},
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                IPersistFile, StructuredStorage::PROPVARIANT,
            },
            UI::Shell::{
                IShellLinkW,
                PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
                ShellLink,
            },
        },
        core::{GUID, HSTRING, Interface as _},
    };

    /// The properties of the system's AppUserModel: the id, what starts the
    /// window's program again, its icon and its name, as pinned.
    const APP_USER_MODEL: GUID = GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3);
    const ID: PROPERTYKEY = PROPERTYKEY {
        fmtid: APP_USER_MODEL,
        pid: 5,
    };
    const RELAUNCH_COMMAND: PROPERTYKEY = PROPERTYKEY {
        fmtid: APP_USER_MODEL,
        pid: 2,
    };
    const RELAUNCH_ICON: PROPERTYKEY = PROPERTYKEY {
        fmtid: APP_USER_MODEL,
        pid: 3,
    };
    const RELAUNCH_NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: APP_USER_MODEL,
        pid: 4,
    };

    /// The folder of the apps in the user's Start menu.
    fn folder(for_trying: bool) -> Option<PathBuf> {
        Some(
            dirs::data_dir()?
                .join(r"Microsoft\Windows\Start Menu\Programs")
                .join(folder_name(for_trying)),
        )
    }

    pub fn make_shortcut(
        app: &InstalledApp,
        program: &Path,
        ico: &Path,
        for_trying: bool,
    ) -> Result<PathBuf, String> {
        let folder = folder(for_trying).ok_or("the system names no Start menu")?;
        std::fs::create_dir_all(&folder)
            .map_err(|error| format!("couldn't make {}: {error}", folder.display()))?;
        let path = shortcut_path(&folder, &app.name, "lnk", |path| path.exists());
        let error = |what: &'static str| {
            move |error: windows::core::Error| format!("couldn't {what}: {error}")
        };
        // SAFETY: COM is started for this thread, as the toolkit already
        // has it; the shortcut is an object of the system's, used here and
        // let go of at the end.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                .map_err(error("make a shortcut"))?;
            link.SetPath(&HSTRING::from(program.as_os_str()))
                .map_err(error("name the program"))?;
            link.SetArguments(&HSTRING::from(arguments(app.id)))
                .map_err(error("give the arguments"))?;
            if let Some(directory) = program.parent() {
                link.SetWorkingDirectory(&HSTRING::from(directory.as_os_str()))
                    .map_err(error("give the folder"))?;
            }
            link.SetIconLocation(&HSTRING::from(ico.as_os_str()), 0)
                .map_err(error("give the icon"))?;
            link.SetDescription(&HSTRING::from(app.name.as_str()))
                .map_err(error("describe the shortcut"))?;
            let store: IPropertyStore = link.cast().map_err(error("reach its properties"))?;
            let id = PROPVARIANT::from(app_user_model_id(app.id, for_trying).as_str());
            store.SetValue(&ID, &id).map_err(error("name the app"))?;
            store.Commit().map_err(error("keep its properties"))?;
            let file: IPersistFile = link.cast().map_err(error("reach its file"))?;
            file.Save(&HSTRING::from(path.as_os_str()), true)
                .map_err(error("save the shortcut"))?;
        }
        Ok(path)
    }

    pub fn remove_shortcut(path: &Path) {
        if path.extension().is_none_or(|extension| extension != "lnk") {
            return;
        }
        match std::fs::remove_file(path) {
            Ok(()) => {
                // The folder of the apps goes with the last of them.
                if let Some(folder) = path.parent() {
                    let _ = std::fs::remove_dir(folder);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => log::warn!("the shortcut of an app could not be deleted: {error}"),
        }
    }

    pub fn mark_window(
        window: &impl raw_window_handle::HasWindowHandle,
        app: &InstalledApp,
        ico: &Path,
        for_trying: bool,
    ) {
        use raw_window_handle::RawWindowHandle;
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return;
        };
        let hwnd = HWND(handle.hwnd.get() as *mut _);
        let program = std::env::current_exe().unwrap_or_default();
        let relaunch = format!("\"{}\" {}", program.display(), arguments(app.id));
        let id = app_user_model_id(app.id, for_trying);
        let ico_text = format!("{},0", ico.display());
        // SAFETY: the window is alive and this thread's; its property store
        // is the system's, used here and let go of at the end.
        let marked = unsafe {
            SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd).and_then(|store| {
                store.SetValue(&RELAUNCH_COMMAND, &PROPVARIANT::from(relaunch.as_str()))?;
                store.SetValue(&RELAUNCH_NAME, &PROPVARIANT::from(app.name.as_str()))?;
                if ico.is_file() {
                    store.SetValue(&RELAUNCH_ICON, &PROPVARIANT::from(ico_text.as_str()))?;
                }
                store.SetValue(&ID, &PROPVARIANT::from(id.as_str()))
            })
        };
        if let Err(error) = marked {
            log::warn!("the window of an app is not told apart by the taskbar: {error}");
        }
        set_icon(handle.hwnd.get(), ico);
    }

    /// Gives the window the app's icon, in its title bar and its taskbar
    /// button, large and small.
    fn set_icon(hwnd: isize, ico: &Path) {
        use std::os::windows::ffi::OsStrExt as _;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_LOADFROMFILE, LoadImageW,
            SM_CXICON, SM_CXSMICON, SendMessageW, WM_SETICON,
        };
        if !ico.is_file() {
            return;
        }
        let path: Vec<u16> = ico.as_os_str().encode_wide().chain(Some(0)).collect();
        for (kind, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            // SAFETY: the path ends with a nul; the icon loaded is the
            // window's from now on, as long as it lives.
            unsafe {
                let side = GetSystemMetrics(metric);
                let icon = LoadImageW(
                    std::ptr::null_mut(),
                    path.as_ptr(),
                    IMAGE_ICON,
                    side,
                    side,
                    LR_LOADFROMFILE,
                );
                if !icon.is_null() {
                    SendMessageW(hwnd as _, WM_SETICON, kind as usize, icon as isize);
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{arguments, folder_name, shortcut_path};
    use browser_core::web_apps::InstalledApp;
    use std::path::{Path, PathBuf};

    /// What a word of a shell script is, quoted.
    fn quoted(text: &str) -> String {
        format!("'{}'", text.replace('\'', r"'\''"))
    }

    /// Text as a property list holds it.
    fn escaped(text: &str) -> String {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    pub fn make_shortcut(
        app: &InstalledApp,
        program: &Path,
        icns: &Path,
        for_trying: bool,
    ) -> Result<PathBuf, String> {
        use std::os::unix::fs::PermissionsExt as _;
        let home = dirs::home_dir().ok_or("the system names no home folder")?;
        let folder = home.join("Applications").join(folder_name(for_trying));
        let bundle = shortcut_path(&folder, &app.name, "app", |path| path.exists());
        let contents = bundle.join("Contents");
        let fail = |error: std::io::Error| format!("couldn't make {}: {error}", bundle.display());
        std::fs::create_dir_all(contents.join("MacOS")).map_err(fail)?;
        std::fs::create_dir_all(contents.join("Resources")).map_err(fail)?;
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>app</string>
  <key>CFBundleIdentifier</key><string>app.navi.installed.{id}</string>
  <key>CFBundleName</key><string>{name}</string>
  <key>CFBundleDisplayName</key><string>{name}</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>1.0</string>
  <key>LSUIElement</key><true/>
</dict>
</plist>
"#,
            id = app.id.name(),
            name = escaped(&app.name),
        );
        std::fs::write(contents.join("Info.plist"), plist).map_err(fail)?;
        let script = format!(
            "#!/bin/sh\nexec {} {}\n",
            quoted(&program.to_string_lossy()),
            arguments(app.id)
        );
        let launcher = contents.join("MacOS").join("app");
        std::fs::write(&launcher, script).map_err(fail)?;
        std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755))
            .map_err(fail)?;
        if icns.is_file() {
            std::fs::copy(icns, contents.join("Resources").join("icon.icns")).map_err(fail)?;
        }
        Ok(bundle)
    }

    pub fn remove_shortcut(path: &Path) {
        if path.extension().is_none_or(|extension| extension != "app") {
            return;
        }
        if path.exists()
            && let Err(error) = std::fs::remove_dir_all(path)
        {
            log::warn!("the bundle of an app could not be deleted: {error}");
        }
        if let Some(folder) = path.parent() {
            let _ = std::fs::remove_dir(folder);
        }
    }

    /// The windows of the browser are its program's: the Dock tells none
    /// of them apart.
    pub fn mark_window(
        _window: &impl raw_window_handle::HasWindowHandle,
        _app: &InstalledApp,
        _icns: &Path,
        _for_trying: bool,
    ) {
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use browser_core::web_apps::InstalledApp;
    use std::path::{Path, PathBuf};

    pub fn make_shortcut(
        _app: &InstalledApp,
        _program: &Path,
        _icon: &Path,
        _for_trying: bool,
    ) -> Result<PathBuf, String> {
        Err("Apps can't be added to this system's menu yet".into())
    }

    pub fn remove_shortcut(_path: &Path) {}

    pub fn mark_window(
        _window: &impl raw_window_handle::HasWindowHandle,
        _app: &InstalledApp,
        _icon: &Path,
        _for_trying: bool,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_is_named_after_its_app_and_not_over_another() {
        let folder = Path::new("Programs").join(FOLDER);
        assert_eq!(
            shortcut_path(&folder, "Chat: Work", "lnk", |_| false),
            folder.join("Chat Work.lnk")
        );
        let taken = [folder.join("Chat.lnk"), folder.join("Chat 2.lnk")];
        assert_eq!(
            shortcut_path(&folder, "Chat", "lnk", |path| taken
                .iter()
                .any(|one| one == path)),
            folder.join("Chat 3.lnk")
        );
        assert_eq!(
            shortcut_path(&folder, "", "app", |_| false),
            folder.join("App.app")
        );
    }

    #[test]
    fn a_profile_for_trying_keeps_its_apps_apart() {
        assert_eq!(folder_name(false), "Navi Apps");
        assert_eq!(folder_name(true), "Navi Apps (profile for trying)");
        let id = AppId::from_u64(0xab);
        assert_eq!(app_user_model_id(id, false), "Navi.App.00000000000000ab");
        assert_ne!(app_user_model_id(id, true), app_user_model_id(id, false));
        assert_eq!(arguments(id), "--app 00000000000000ab");
    }
}
