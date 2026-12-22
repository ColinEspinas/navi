//! The browser's own logic: what the user's tabs are, what typed text means,
//! which key runs which command, what was visited.
//!
//! Nothing here knows about the UI toolkit or the web engine. The shell feeds
//! this crate what happened (a command, an update from a page) and reads back
//! what is now true, so all of it is tested without a window.

pub mod address;
pub mod archive;
pub mod autofill;
pub mod blocking;
pub mod built_in;
pub mod calendar;
pub mod clearing;
pub mod closed_window;
pub mod command;
pub mod dns;
pub mod downloads;
pub mod feeds;
pub mod history;
pub mod image_search;
pub mod import;
pub mod invocation;
pub mod key_context;
pub mod keymap;
pub mod languages;
pub mod layouts;
pub mod links_from_apps;
pub mod media;
pub mod mod_commands;
pub mod mod_network;
pub mod mods;
pub mod notes;
pub mod pages;
pub mod passwords;
pub mod permissions;
pub mod reader;
pub mod recent_tabs;
pub mod restyle;
pub mod saved_sessions;
pub mod sealed;
pub mod search_suggestions;
pub mod session;
pub mod settings;
pub mod settings_sections;
pub mod site_additions;
pub mod site_settings;
pub mod sleep;
pub mod space;
pub mod store;
pub mod suggest;
pub mod tab_selection;
pub mod themes;
pub mod tracking;
pub mod translation;
pub mod unread;
pub mod web_apps;
pub mod web_panels;
pub mod whats_new;
pub mod windows;

pub use built_in::BuiltIn;
pub use command::Command;
pub use downloads::Downloads;
pub use history::History;
pub use invocation::Invocation;
pub use key_context::KeyContext;
pub use keymap::{Chord, KeyChanges, KeyQuery, Keyboard, Keymap, NotGivable};
pub use permissions::Permissions;
pub use session::{
    Arrangement, Edge, FolderId, GridShares, JoinRefusal, NEW_FOLDER, NEW_GROUP, OutlinePlace,
    OutlineRow, Placement, Session, Space, SpaceId, Split, Tab, TabId, TabIds, place_at_top,
    place_between, rows_carrying,
};
pub use settings::Settings;
pub use space::{SpaceColor, SpaceIcon, StorageId};
pub use tab_selection::{Pick, TabSelection};
