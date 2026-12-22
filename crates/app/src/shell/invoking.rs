//! What a key, a row of the command bar or a mod's view runs, as a window
//! runs it: one of the browser's commands, one given its arguments, or a
//! mod's command.
//!
//! A mod's command is run by the views of that mod in this window that
//! listen for commands (`cx.onCommand`), each of them. When none does (the
//! mod has no view, or its view stopped or never listened), the command
//! runs nowhere: the command bar shows its row disabled, and a key that
//! asks for it says why over the page.
//!
//! Which keys apply depends on where the window is: see [`KeyContext`].

use super::Shell;
use crate::{
    aimed_tab::{self, Keys},
    sidebar_keys::Spot,
};
use browser_core::{Command, FolderId, Invocation, KeyContext, Placement, TabId};
use gpui::{App, Context, Window};
use std::collections::HashSet;

impl Shell {
    /// Runs `invocation`, whatever asked for it.
    pub(super) fn invoke(
        &mut self,
        invocation: &Invocation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        log::debug!("running {invocation:?}");
        match invocation {
            Invocation::Command(command) => return self.run(*command, window, cx),
            Invocation::Open(url) => {
                self.session.open(url.clone(), Placement::End, true);
                self.bar = None;
            }
            Invocation::ShowSpace(position) => {
                self.bar = None;
                // A private window's tabs are one set: there is no other
                // space to go to.
                let space = usize::from(*position)
                    .checked_sub(1)
                    .and_then(|index| self.session.spaces().get(index))
                    .map(|space| space.id());
                if let (false, Some(space)) = (self.session.is_private(), space) {
                    self.go_to_space(space, window, cx);
                }
            }
            Invocation::Mod { name, args } => {
                self.bar = None;
                self.run_mod_command(name, args.as_deref().unwrap_or("{}"), cx);
            }
        }
        self.settle(window, cx);
    }

    /// Runs what a key asked for: as [`invoke`](Self::invoke), a command
    /// about one tab acting on the tab the user points at, by the sidebar's
    /// keys or the pointer (see [`crate::aimed_tab`]).
    pub(super) fn invoke_key(
        &mut self,
        invocation: &Invocation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(invocation, Invocation::Command(Command::TogglePinned))
            && let Some(folder) = self.aimed_folder(window)
        {
            self.toggle_folder_pinned(folder);
            return self.settle(window, cx);
        }
        let aimed = match invocation {
            Invocation::Command(command) if aimed_tab::follows(*command) => self.aimed_tab(window),
            _ => None,
        };
        // On a tab picked with others, it acts on all of them. A peek over
        // the tab in view is what such a key is about first.
        let active = self.session.active_id();
        let peeking = aimed.is_none() && self.session.in_view_id() != active;
        let picked = match invocation {
            Invocation::Command(command) if !peeking => {
                let order = self.pickable();
                aimed_tab::spread(*command, aimed.or(active), &self.selection.in_order(&order))
                    .map(|tabs| (*command, tabs))
            }
            _ => None,
        };
        if let Some((command, tabs)) = picked {
            return self.run_on_picked(command, tabs, window, cx);
        }
        match (invocation, aimed) {
            // The row of a tab that is gone, still drawn as it leaves: the
            // key has nothing to act on.
            (_, Some(tab)) if self.session.tab(tab).is_none() => {}
            (Invocation::Command(command), Some(tab)) => {
                self.run_on(*command, Some(tab), window, cx);
            }
            _ => self.invoke(invocation, window, cx),
        }
    }

    /// The tab a key's command about one tab acts on in place of the
    /// active tab, if it is another.
    fn aimed_tab(&self, window: &Window) -> Option<TabId> {
        // The row of the sidebar's keys counts while it wears the ring: the
        // pointer has not moved since the keys last did.
        let keys = match self.keyed_row(window) {
            None => Keys::Away,
            Some(Spot::Tab(tab) | Spot::Favorite(tab)) => Keys::OnTab(*tab),
            Some(_) => Keys::OnOther,
        };
        aimed_tab::aimed(keys, aimed_tab::pointed(window), self.session.active_id())
    }

    /// The folder or the group whose row the sidebar's keys are on, or else
    /// the pointer.
    fn aimed_folder(&self, window: &Window) -> Option<FolderId> {
        match self.keyed_row(window) {
            None => aimed_tab::pointed_folder(window),
            Some(Spot::Folder(folder)) => Some(*folder),
            Some(_) => None,
        }
        .filter(|folder| self.session.folder(*folder).is_some())
    }

    /// Has the views of the mod here that listen run its command `name`,
    /// or says why none could.
    fn run_mod_command(&mut self, name: &str, args: &str, cx: &mut Context<Self>) {
        let Some((id, command)) = name.rsplit_once('.') else {
            return;
        };
        let mut ran = 0;
        for views in [self.mod_views.clone(), self.new_tab_views.clone()] {
            ran += views.update(cx, |views, cx| views.command(id, command, args, cx));
        }
        if ran > 0 {
            return;
        }
        let keymap = self.browser.read(cx).keymap();
        let said = match keymap
            .mod_commands()
            .iter()
            .find(|known| known.name() == name)
        {
            Some(known) => format!("{} isn't running", known.mod_name),
            None => format!("No mod has the command {name}"),
        };
        log::info!("the command {name} ran nowhere: {said}");
        if let Some(tab) = self.session.in_view_id() {
            self.tell(tab, said, cx);
        }
    }

    /// The mods whose commands no view in this window runs now.
    pub(super) fn idle_mods(&self, cx: &App) -> HashSet<String> {
        let views = [&self.mod_views, &self.new_tab_views];
        self.browser
            .read(cx)
            .keymap()
            .mod_commands()
            .iter()
            .map(|command| command.mod_id.clone())
            .filter(|id| !views.iter().any(|views| views.read(cx).takes_commands(id)))
            .collect()
    }

    /// The contexts a key pressed now applies in, besides the global one:
    /// the command bar's while it is open, the peek's while one shows over
    /// the tab in view, and the page's when `in_page`, a page had the keys.
    pub(super) fn key_contexts(&self, in_page: bool) -> Vec<KeyContext> {
        let mut contexts = Vec::new();
        if self.bar.is_some() {
            contexts.push(KeyContext::CommandBar);
        }
        if self.peek_in_view().is_some() {
            contexts.push(KeyContext::Peek);
        }
        if in_page {
            contexts.push(KeyContext::Page);
        }
        contexts
    }
}
