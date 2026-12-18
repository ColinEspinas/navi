//! Updates, apart from how they are fetched: what a release says of
//! itself, and putting the version it has in the place of the one that is
//! installed.
//!
//! [`release`] reads the signed manifest a release is published with, and
//! says whether its version is newer. [`install`] checks and unpacks the
//! package that was fetched, and exchanges it for the installed browser
//! when the browser starts. Fetching is the application's: it goes through
//! the engine, as everything the browser asks of the network does.

pub mod install;
pub mod release;

pub use install::{AFTER_QUIT, Install, Lock, NO_UPDATE, NotUpdatable, QUIT_WAIT, Updates};
pub use release::{Digest, Package, Platform, Release, Unreadable, Version};
