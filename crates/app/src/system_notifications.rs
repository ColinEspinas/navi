//! The notifications of pages, shown as the system's own.
//!
//! The engine tells what a page shows (see [`engine::PageEvent::Notified`]);
//! the browser shows it here, named by its site, unless the user blocked
//! notifications for that site. A click on one is heard here, on a thread of
//! the system's, and comes to the browser through [`Notifications::clicks`]:
//! it brings the window and the tab of the page forward, and the page hears
//! the click.
//!
//! On Windows they are toasts. Windows shows those of a program that has
//! made itself known under a name, an application user model id: the
//! browser writes its own under the user's classes, with the name shown on
//! each toast. On other systems none is shown yet: there, Chromium shows
//! them itself, and the engine does not hand them over.

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use std::collections::HashMap;

/// What a notification shown is known by here.
pub type Key = u64;

/// One shown: what it says, and who showed it.
pub struct Shown<T> {
    pub title: String,
    pub body: String,
    /// The site that shows it, as the user knows it.
    pub site: String,
    /// A notification of the same site with the same tag takes its place.
    /// Empty for none.
    pub tag: String,
    /// Who showed it, for the click to be told: kept until it is closed.
    pub from: T,
}

/// The notifications shown as the system's.
pub struct Notifications<T> {
    platform: platform::Notifier,
    shown: HashMap<Key, T>,
    last: Key,
    clicked: UnboundedSender<Key>,
    clicks: Option<UnboundedReceiver<Key>>,
}

/// How many are kept to be clicked: the oldest are let go beyond that.
const KEPT: usize = 64;

impl<T: PartialEq> Notifications<T> {
    /// `for_trying` keeps a profile for trying things out apart: Windows
    /// knows its notifications under another name, which goes with it.
    pub fn new(for_trying: bool) -> Self {
        let (clicked, clicks) = unbounded();
        Self {
            platform: platform::Notifier::new(for_trying),
            shown: HashMap::new(),
            last: 0,
            clicked,
            clicks: Some(clicks),
        }
    }

    /// The keys of the notifications the user clicks, once: the browser
    /// waits on them.
    pub fn clicks(&mut self) -> Option<UnboundedReceiver<Key>> {
        self.clicks.take()
    }

    /// Shows `notification`. One of the same site and tag goes.
    pub fn show(&mut self, notification: Shown<T>) {
        self.last += 1;
        let key = self.last;
        if !self.platform.show(
            key,
            &notification.title,
            &notification.body,
            &notification.site,
            &notification.tag,
            self.clicked.clone(),
        ) {
            return;
        }
        self.shown.insert(key, notification.from);
        if self.shown.len() > KEPT
            && let Some(oldest) = self.shown.keys().min().copied()
        {
            self.shown.remove(&oldest);
            self.platform.forget(oldest);
        }
    }

    /// Takes away the notification `from` showed, which it closed.
    pub fn close(&mut self, from: &T) {
        let keys: Vec<Key> = self
            .shown
            .iter()
            .filter(|(_, shown)| *shown == from)
            .map(|(key, _)| *key)
            .collect();
        for key in keys {
            self.shown.remove(&key);
            self.platform.hide(key);
        }
    }

    /// Who showed the notification the user clicked, which is gone then.
    pub fn clicked(&mut self, key: Key) -> Option<T> {
        self.platform.forget(key);
        self.shown.remove(&key)
    }
}

/// The text of a toast: its title, its text and, under them, the site.
#[cfg(any(windows, test))]
fn toast_xml(title: &str, body: &str, site: &str) -> String {
    format!(
        "<toast><visual><binding template=\"ToastGeneric\">\
         <text hint-maxLines=\"2\">{}</text><text>{}</text>\
         <text placement=\"attribution\">{}</text>\
         </binding></visual></toast>",
        escaped(title),
        escaped(body),
        escaped(site)
    )
}

/// `text` as it is written in XML.
#[cfg(any(windows, test))]
fn escaped(text: &str) -> String {
    let mut written = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => written.push_str("&amp;"),
            '<' => written.push_str("&lt;"),
            '>' => written.push_str("&gt;"),
            '"' => written.push_str("&quot;"),
            '\'' => written.push_str("&apos;"),
            // What XML 1.0 cannot hold is left out.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => written.push(c),
        }
    }
    written
}

#[cfg(windows)]
mod platform {
    use super::{Key, toast_xml};
    use futures::channel::mpsc::UnboundedSender;
    use std::collections::HashMap;
    use windows::{
        Data::Xml::Dom::XmlDocument,
        Foundation::TypedEventHandler,
        UI::Notifications::{ToastNotification, ToastNotificationManager, ToastNotifier},
        core::{HSTRING, IInspectable},
    };

    /// The names Windows knows the browser's notifications by: the user's
    /// own profile's, and those of a profile for trying things out.
    const APP_ID: &str = "Navi.Browser";
    const APP_ID_TRYING: &str = "Navi.Browser.Trying";
    /// The name shown on each toast.
    const SHOWN_NAME: &str = "Navi";

    pub struct Notifier {
        notifier: Option<ToastNotifier>,
        /// The toasts shown, kept for a click on one to be heard and for
        /// one closed by its page to be taken away.
        toasts: HashMap<Key, ToastNotification>,
    }

    impl Notifier {
        pub fn new(for_trying: bool) -> Self {
            let id = if for_trying { APP_ID_TRYING } else { APP_ID };
            let notifier = match register(id) {
                Ok(()) => ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(id))
                    .map_err(|error| log::warn!("notifications are not shown: {error}"))
                    .ok(),
                Err(error) => {
                    log::warn!(
                        "notifications are not shown: Windows was not told the browser's name ({error})"
                    );
                    None
                }
            };
            Self {
                notifier,
                toasts: HashMap::new(),
            }
        }

        /// Shows a toast. `false` when it could not be.
        pub fn show(
            &mut self,
            key: Key,
            title: &str,
            body: &str,
            site: &str,
            tag: &str,
            clicked: UnboundedSender<Key>,
        ) -> bool {
            let Some(notifier) = &self.notifier else {
                return false;
            };
            let shown = (|| -> windows::core::Result<ToastNotification> {
                let xml = XmlDocument::new()?;
                xml.LoadXml(&HSTRING::from(toast_xml(title, body, site)))?;
                let toast = ToastNotification::CreateToastNotification(&xml)?;
                // A tag and a group are short: a site and its page's tag
                // are made to fit.
                if !tag.is_empty() {
                    toast.SetTag(&HSTRING::from(short(tag)))?;
                    toast.SetGroup(&HSTRING::from(short(site)))?;
                }
                toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
                    move |_, _| {
                        clicked.unbounded_send(key).ok();
                        Ok(())
                    },
                ))?;
                notifier.Show(&toast)?;
                Ok(toast)
            })();
            match shown {
                Ok(toast) => {
                    log::debug!("notification {key} is shown");
                    self.toasts.insert(key, toast);
                    true
                }
                Err(error) => {
                    log::warn!("a notification was not shown: {error}");
                    false
                }
            }
        }

        /// Takes the toast away from the screen and from the Action Center.
        pub fn hide(&mut self, key: Key) {
            if let (Some(notifier), Some(toast)) = (&self.notifier, self.toasts.remove(&key)) {
                notifier.Hide(&toast).ok();
            }
        }

        /// Lets go of the toast: a click on it is not heard any more.
        pub fn forget(&mut self, key: Key) {
            self.toasts.remove(&key);
        }
    }

    /// At most 64 characters, as Windows takes for a tag or a group.
    fn short(text: &str) -> String {
        text.chars().take(64).collect()
    }

    /// Makes the browser known to Windows under `id`, with the name its
    /// toasts show, under the user's classes.
    fn register(id: &str) -> Result<(), u32> {
        use std::ptr;
        use windows_sys::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
            RegCreateKeyExW, RegSetValueExW,
        };
        let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
        let key = wide(&format!(r"Software\Classes\AppUserModelId\{id}"));
        let mut handle: HKEY = ptr::null_mut();
        // SAFETY: the key's name ends with a nul, and `handle` is written
        // by the call before it is read.
        let made = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                0,
                ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                ptr::null(),
                &mut handle,
                ptr::null_mut(),
            )
        };
        if made != 0 {
            return Err(made);
        }
        let name = wide("DisplayName");
        let value = wide(SHOWN_NAME);
        // SAFETY: `handle` is open, the name ends with a nul, and the value
        // is read for as many bytes as it has, its nul with it.
        let set = unsafe {
            RegSetValueExW(
                handle,
                name.as_ptr(),
                0,
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        };
        // SAFETY: `handle` was opened above and is closed once.
        unsafe { RegCloseKey(handle) };
        if set == 0 { Ok(()) } else { Err(set) }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::Key;
    use futures::channel::mpsc::UnboundedSender;

    /// None is shown: Chromium shows the notifications of pages itself on
    /// this system, and the engine does not hand them over.
    pub struct Notifier;

    impl Notifier {
        pub fn new(_for_trying: bool) -> Self {
            Self
        }

        pub fn show(
            &mut self,
            _key: Key,
            _title: &str,
            _body: &str,
            _site: &str,
            _tag: &str,
            _clicked: UnboundedSender<Key>,
        ) -> bool {
            false
        }

        pub fn hide(&mut self, _key: Key) {}

        pub fn forget(&mut self, _key: Key) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_page_says_is_written_as_text_of_the_toast() {
        assert_eq!(
            toast_xml("Tom & Jerry <3", "\"Hi\" it's\u{7} me", "example.com"),
            "<toast><visual><binding template=\"ToastGeneric\">\
             <text hint-maxLines=\"2\">Tom &amp; Jerry &lt;3</text>\
             <text>&quot;Hi&quot; it&apos;s me</text>\
             <text placement=\"attribution\">example.com</text>\
             </binding></visual></toast>"
        );
    }
}
