//! Mod views: the parts of the browser's interface that mods add, as
//! scripts.
//!
//! A mod's view is a JavaScript module whose default export is a class that
//! extends `View`, imported from `"navi"`. Its `render(cx)` returns a tree of
//! parts, each one of fndn's components named for what it is ([`Node`]),
//! which the browser draws with its own components. What a part runs when
//! it is clicked stays in the script: the tree names it by a number
//! ([`Handler`]), and the browser hands the user's action back as an
//! [`Event`].
//!
//! Each view runs in a QuickJS runtime of its own ([`View`]), on a budget
//! of time and memory. It reaches only what its [`Host`] lends it: the tabs
//! and spaces of its window, the commands, a store of its own, timers, a
//! notice now and then, and the hosts its mod declares ([`Request`]), whose
//! answers come back on a later turn: the script never waits for them.
//! A script that throws, or runs past its budget, stops its view, and says
//! what went wrong and on which line ([`Problem`]): the browser goes on.
//!
//! Nothing here draws, nor knows of a window: the browser does both.

mod declarations;
mod host;
mod store;
mod tree;
mod view;

pub use declarations::DECLARATIONS;
pub use host::{Host, LONGEST_BODY, METHODS, Request, Response, Space, Tab};
pub use store::LARGEST as LARGEST_STORE;
pub use tree::{
    ButtonSize, ButtonVariant, Detail, Event, Gap, Handler, Justify, LONGEST_INPUT, MOST_ROWS,
    MOST_ROWS_SHOWN, Node, RingTone, TagTone, TagVariant, TextSize, Tone, Weight,
};
pub use view::{BUDGET, LOADING_BUDGET, MEMORY, Problem, TOAST_GAP, View};

#[cfg(test)]
mod tests;
