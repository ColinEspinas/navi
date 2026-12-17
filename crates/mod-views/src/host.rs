//! What a view is lent by the browser it runs in: the [`Host`].
//!
//! The view reads the tabs and the spaces of its window, asks for commands
//! to run and addresses to open, and keeps a small store of its own. It
//! reaches nothing else: no network, no programs, no files.

use serde::Serialize;

/// A tab of the window, as a view reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Tab {
    /// Stays the tab's while the window is open.
    pub id: u64,
    pub title: String,
    pub address: String,
    pub pinned: bool,
    /// The tab the window shows.
    pub active: bool,
    /// Put to sleep: it has no page until it is shown again.
    pub asleep: bool,
    /// The id of the space it is in.
    pub space: u64,
}

/// A space of the window, as a view reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Space {
    pub id: u64,
    pub name: String,
    /// The space whose tabs the window shows.
    pub shown: bool,
}

/// What a view's window lends it. The browser holds one for each view.
///
/// A view calls it while one of its own functions runs: what it asks to be
/// done (a command, an address) is best kept and done once the view has
/// returned, by the one that called the view.
pub trait Host {
    /// The tabs of the window, in their order, those of every space.
    fn tabs(&self) -> Vec<Tab>;

    /// The spaces of the window, in their order.
    fn spaces(&self) -> Vec<Space>;

    /// Runs the command of this name, as a mod's `keys` names commands.
    /// Says why not when there is no such command.
    fn run(&mut self, command: &str) -> Result<(), String>;

    /// Opens this address in a tab of its own. Says why not when it cannot
    /// be opened.
    fn open(&mut self, address: &str) -> Result<(), String>;

    /// What the view's store holds, as it was last written: a JSON object,
    /// or nothing yet.
    fn read_store(&self) -> Option<String>;

    /// Keeps what the view's store holds now, a JSON object.
    fn write_store(&mut self, json: String);

    /// What the view says of itself, for whoever reads the log.
    fn log(&self, message: &str);

    /// Whether fndn has an icon of this name.
    fn knows_icon(&self, name: &str) -> bool;
}
