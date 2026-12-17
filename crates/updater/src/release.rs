//! Updates: what a release says of itself, and whether it is newer than
//! the browser that runs.
//!
//! A release is told by its manifest, a small file published with it: the
//! version, and for each system the browser runs on a package to fetch,
//! with its size and its digest. The manifest is signed. [`Release::read`]
//! gives nothing of a manifest whose signature is not that of the key it is
//! given: what gets installed is what the holder of the key published,
//! whoever served it and whatever stood between.
//!
//! Nothing here touches the network or the disk, apart from [`digest_of`],
//! which reads what it is handed.

use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};
use std::{
    collections::BTreeMap,
    fmt,
    io::{self, Read},
};

/// The version of a release: three numbers, as `0.2.0` or `v0.2.0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    major: u32,
    minor: u32,
    patch: u32,
}

impl Version {
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    /// The version `text` names. Anything else than three numbers with dots
    /// between them, a `v` before them or not, names none.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let mut numbers = text.strip_prefix('v').unwrap_or(text).split('.');
        let mut number = || {
            let digits = numbers.next()?;
            let plain = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
            plain.then(|| digits.parse().ok()).flatten()
        };
        let version = Self::new(number()?, number()?, number()?);
        numbers.next().is_none().then_some(version)
    }

    /// The version of the browser this is built into.
    pub fn current() -> Self {
        Self::read(env!("CARGO_PKG_VERSION")).unwrap_or(Self::new(0, 0, 0))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// A system the browser is published for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    WindowsX64,
    MacosArm64,
}

impl Platform {
    /// The one this program was built for, when releases are made for it.
    pub fn here() -> Option<Self> {
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            Some(Platform::WindowsX64)
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Some(Platform::MacosArm64)
        } else {
            None
        }
    }

    /// The name a manifest has its package under.
    pub fn name(self) -> &'static str {
        match self {
            Platform::WindowsX64 => "windows-x64",
            Platform::MacosArm64 => "macos-arm64",
        }
    }
}

/// The SHA-256 digest of a package.
pub type Digest = [u8; 32];

/// What a release has for one system: an archive of the whole browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    /// Where the archive is fetched from.
    pub url: String,
    /// Its size in bytes.
    pub size: u64,
    /// What its bytes must come to.
    pub digest: Digest,
}

/// A release, as its signed manifest tells it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// The page that says what changed.
    pub notes: Option<String>,
    packages: BTreeMap<String, Package>,
}

/// Why a manifest gave no release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// The signature is not the key's signature of these bytes.
    NotSigned,
    /// It is signed, and is not a manifest: this is what is wrong with it.
    Malformed(String),
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unreadable::NotSigned => f.write_str("its signature is not Navi's"),
            Unreadable::Malformed(what) => write!(f, "it is not read: {what}"),
        }
    }
}

impl std::error::Error for Unreadable {}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    notes: Option<String>,
    #[serde(default)]
    packages: BTreeMap<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct Entry {
    url: String,
    size: u64,
    sha256: String,
}

impl Release {
    /// The release `manifest` tells, given that `signature` is the
    /// Ed25519 signature of exactly these bytes by the holder of `key`, a
    /// public key of 32 bytes.
    ///
    /// A manifest may say more than is read here, and have packages for
    /// systems unknown here: a release made later is still read by a
    /// browser made earlier. A package that is not told whole is left out,
    /// and no other.
    pub fn read(manifest: &[u8], signature: &[u8], key: &[u8]) -> Result<Self, Unreadable> {
        let key = <&[u8; 32]>::try_from(key)
            .ok()
            .and_then(|key| VerifyingKey::from_bytes(key).ok())
            .ok_or(Unreadable::NotSigned)?;
        let signature = Signature::from_slice(signature).map_err(|_| Unreadable::NotSigned)?;
        key.verify_strict(manifest, &signature)
            .map_err(|_| Unreadable::NotSigned)?;
        let malformed = |what: String| Unreadable::Malformed(what);
        let manifest: Manifest =
            serde_json::from_slice(manifest).map_err(|error| malformed(error.to_string()))?;
        let version = Version::read(&manifest.version)
            .ok_or_else(|| malformed(format!("`{}` is not a version", manifest.version)))?;
        let packages = manifest
            .packages
            .into_iter()
            .filter_map(|(platform, entry)| {
                let entry: Entry = serde_json::from_value(entry).ok()?;
                Some((
                    platform,
                    Package {
                        url: entry.url,
                        size: entry.size,
                        digest: digest_read(&entry.sha256)?,
                    },
                ))
            })
            .collect();
        Ok(Self {
            version,
            notes: manifest.notes,
            packages,
        })
    }

    /// What the release has for `platform`.
    pub fn package_for(&self, platform: Platform) -> Option<&Package> {
        self.packages.get(platform.name())
    }
}

/// The digest written as 64 hexadecimal digits.
fn digest_read(text: &str) -> Option<Digest> {
    let text = text.trim().as_bytes();
    if text.len() != 64 {
        return None;
    }
    let digit = |byte: u8| {
        char::from(byte)
            .to_digit(16)
            .and_then(|digit| u8::try_from(digit).ok())
    };
    let mut digest = [0; 32];
    let (pairs, _) = text.as_chunks::<2>();
    for (byte, [high, low]) in digest.iter_mut().zip(pairs) {
        *byte = digit(*high)? << 4 | digit(*low)?;
    }
    Some(digest)
}

/// The SHA-256 digest of all that `content` gives.
pub fn digest_of(mut content: impl Read) -> io::Result<Digest> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    loop {
        match content.read(&mut buffer)? {
            0 => break,
            read => hasher.update(&buffer[..read]),
        }
    }
    let mut digest = [0; 32];
    digest.copy_from_slice(&hasher.finalize());
    Ok(digest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    const MANIFEST: &str = r#"{
        "version": "0.3.1",
        "notes": "https://example.org/notes",
        "packages": {
            "windows-x64": {
                "url": "https://example.org/Navi-windows-x64.zip",
                "size": 1234,
                "sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
            },
            "half-told": { "url": "https://example.org/x.zip" },
            "amiga": { "url": "https://example.org/a.lha", "size": 1, "sha256": "zz" }
        },
        "added-later": true
    }"#;

    fn signed(manifest: &str) -> (Vec<u8>, Vec<u8>) {
        let key = SigningKey::from_bytes(&[7; 32]);
        (
            key.sign(manifest.as_bytes()).to_bytes().to_vec(),
            key.verifying_key().to_bytes().to_vec(),
        )
    }

    #[test]
    fn versions_are_read_and_put_in_order() {
        assert_eq!(Version::read("0.2.0"), Some(Version::new(0, 2, 0)));
        assert_eq!(Version::read("v1.10.3\n"), Some(Version::new(1, 10, 3)));
        for not_one in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "1.2.-3",
            "1.2.3-beta",
            "+1.2.3",
        ] {
            assert_eq!(Version::read(not_one), None, "{not_one}");
        }
        assert!(Version::new(0, 10, 0) > Version::new(0, 9, 9));
        assert!(Version::new(1, 0, 0) > Version::new(0, 99, 99));
        assert_eq!(Version::new(1, 2, 3).to_string(), "1.2.3");
    }

    #[test]
    fn the_version_built_in_is_one() {
        assert!(Version::current() > Version::new(0, 0, 0));
    }

    #[test]
    fn a_signed_manifest_gives_its_release() {
        let (signature, key) = signed(MANIFEST);
        let release = Release::read(MANIFEST.as_bytes(), &signature, &key).expect("it is signed");
        assert_eq!(release.version, Version::new(0, 3, 1));
        assert_eq!(release.notes.as_deref(), Some("https://example.org/notes"));
        let package = release
            .package_for(Platform::WindowsX64)
            .expect("the manifest has it");
        assert_eq!(package.url, "https://example.org/Navi-windows-x64.zip");
        assert_eq!(package.size, 1234);
        // The digest of "abc".
        assert_eq!(digest_of(&b"abc"[..]).expect("it is read"), package.digest);
        assert_eq!(release.package_for(Platform::MacosArm64), None);
    }

    #[test]
    fn a_package_not_told_whole_is_left_out_and_no_other() {
        let (signature, key) = signed(MANIFEST);
        let release = Release::read(MANIFEST.as_bytes(), &signature, &key).expect("it is signed");
        assert_eq!(release.packages.len(), 1);
    }

    #[test]
    fn a_manifest_changed_after_it_was_signed_gives_nothing() {
        let (signature, key) = signed(MANIFEST);
        let changed = MANIFEST.replace("0.3.1", "9.9.9");
        assert_eq!(
            Release::read(changed.as_bytes(), &signature, &key),
            Err(Unreadable::NotSigned)
        );
    }

    #[test]
    fn a_manifest_signed_by_another_gives_nothing() {
        let (signature, _) = signed(MANIFEST);
        let other = SigningKey::from_bytes(&[8; 32]).verifying_key().to_bytes();
        assert_eq!(
            Release::read(MANIFEST.as_bytes(), &signature, &other),
            Err(Unreadable::NotSigned)
        );
        assert_eq!(
            Release::read(MANIFEST.as_bytes(), &[], &[]),
            Err(Unreadable::NotSigned)
        );
    }

    #[test]
    fn what_is_signed_and_is_no_manifest_says_why() {
        for not_one in ["", "[]", r#"{"version": "soon"}"#] {
            let (signature, key) = signed(not_one);
            assert!(matches!(
                Release::read(not_one.as_bytes(), &signature, &key),
                Err(Unreadable::Malformed(_))
            ));
        }
    }
}
