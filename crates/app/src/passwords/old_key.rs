//! The key older versions had the system keep for the logins of a profile,
//! read once to move those logins into the user's password manager, then
//! deleted: the Credential Manager of the user's account on Windows, under
//! `<profile folder>.<service>`; their keychain on macOS, a generic
//! password of the service and the profile's folder. Nothing here writes a
//! key. See [`browser_core::passwords::legacy`].
//!
//! A profile for trying never asks the system: see [`crate::kept_for_trying`].
//! Its logins of older versions, if it has any, stay where they are.

use browser_core::passwords::legacy::{SERVICE, SERVICE_FOR_TRYING};
use std::path::Path;
use zeroize::Zeroizing;

/// Where the key of a profile is kept.
pub struct OldKey {
    service: &'static str,
    /// The profile, by its folder: each profile had a key of its own.
    account: String,
    /// The profile is one for trying: the system is not asked.
    for_trying: bool,
}

impl OldKey {
    pub fn new(profile: &Path, for_trying: bool) -> Self {
        Self {
            service: if for_trying {
                SERVICE_FOR_TRYING
            } else {
                SERVICE
            },
            account: profile.display().to_string(),
            for_trying,
        }
    }

    /// The key, as the system keeps it: `None` when it keeps none, or
    /// cannot be asked.
    pub fn read(&self) -> Option<Zeroizing<String>> {
        if self.for_trying {
            return None;
        }
        platform::read(self.service, &self.account)
    }

    /// Deletes the key. `true` once the system keeps none.
    pub fn delete(&self) -> bool {
        self.for_trying || platform::delete(self.service, &self.account)
    }
}

#[cfg(windows)]
mod platform {
    use std::ptr;
    use windows_sys::Win32::{
        Foundation::{ERROR_NOT_FOUND, GetLastError},
        Security::Credentials::{CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW},
    };
    use zeroize::{Zeroize as _, Zeroizing};

    fn target(service: &str, account: &str) -> Vec<u16> {
        format!("{account}.{service}")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn read(service: &str, account: &str) -> Option<Zeroizing<String>> {
        let target = target(service, account);
        let mut credential: *mut CREDENTIALW = ptr::null_mut();
        // SAFETY: the target is a string ending in a zero; the system
        // gives a credential that is freed below.
        let found = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) };
        if found == 0 || credential.is_null() {
            return None;
        }
        // SAFETY: the system gave a credential, whose blob is as long as it
        // says; it is read, wiped and freed before this returns.
        unsafe {
            let blob = (*credential).CredentialBlob;
            let size = (*credential).CredentialBlobSize as usize;
            let key = if blob.is_null() {
                None
            } else {
                let bytes = std::slice::from_raw_parts_mut(blob, size);
                // Kept as UTF-16, as the keeper of older versions wrote it.
                let mut units: Vec<u16> = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| u16::from_le_bytes(*pair))
                    .collect();
                let text = String::from_utf16(&units).ok().map(Zeroizing::new);
                units.zeroize();
                bytes.zeroize();
                text
            };
            CredFree(credential.cast());
            key
        }
    }

    pub fn delete(service: &str, account: &str) -> bool {
        let target = target(service, account);
        // SAFETY: the target is a string ending in a zero.
        let deleted = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
        // SAFETY: called on the thread that failed, at once.
        deleted != 0 || unsafe { GetLastError() } == ERROR_NOT_FOUND
    }
}

#[cfg(target_os = "macos")]
mod platform {
    //! Through the system's `security` tool: the keychain may ask the user
    //! once to let it read the key.

    use std::process::{Command, Stdio};
    use zeroize::Zeroizing;

    pub fn read(service: &str, account: &str) -> Option<Zeroizing<String>> {
        let output = Command::new("/usr/bin/security")
            .args(["find-generic-password", "-s", service, "-a", account, "-w"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let stdout = Zeroizing::new(output.stdout);
        if !output.status.success() {
            return None;
        }
        let text = std::str::from_utf8(&stdout).ok()?.trim();
        Some(Zeroizing::new(text.to_string()))
    }

    pub fn delete(service: &str, account: &str) -> bool {
        let found = Command::new("/usr/bin/security")
            .args(["delete-generic-password", "-s", service, "-a", account])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        // 44 is what `security` answers when there is no such item.
        found.is_ok_and(|status| status.success() || status.code() == Some(44))
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use zeroize::Zeroizing;

    // Older versions kept no key on other systems.
    pub fn read(_service: &str, _account: &str) -> Option<Zeroizing<String>> {
        None
    }

    pub fn delete(_service: &str, _account: &str) -> bool {
        true
    }
}
