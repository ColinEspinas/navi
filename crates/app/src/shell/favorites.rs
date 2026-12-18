//! What the shell does about the favorites and the archive, as the user
//! asks: see [`crate::favorites_grid`] and [`crate::archive_page`].

use super::Shell;
use crate::{archive_page::ArchiveAsk, favorites_grid::FavoriteAsk};
use browser_core::Placement;
use gpui::Context;

impl Shell {
    /// Does what the user asked about the favorites.
    pub(super) fn on_favorite(&mut self, asked: FavoriteAsk) {
        match asked {
            FavoriteAsk::Place(tab, at) if self.session.is_favorite(tab) => {
                self.session.move_favorite(tab, at.unwrap_or(usize::MAX));
            }
            FavoriteAsk::Place(tab, at) => {
                self.session.add_favorite(tab, at);
            }
            FavoriteAsk::Remove(tab, position) => self.session.remove_favorite(tab, position),
        }
    }

    /// Makes the active tab a favorite, or takes it out of the favorites
    /// when it is one, as the command asks.
    pub(super) fn toggle_favorite(&mut self) {
        let Some(tab) = self.session.active_id() else {
            return;
        };
        if self.session.is_favorite(tab) {
            self.session.remove_favorite(tab, None);
        } else {
            self.session.add_favorite(tab, None);
        }
    }

    /// Does what the user asked about the archive.
    pub(super) fn on_archive(&mut self, asked: ArchiveAsk, cx: &mut Context<Self>) {
        let taken = self.browser.update(cx, |browser, cx| {
            browser.change_archive(
                |archive| match asked {
                    ArchiveAsk::Restore(id) => archive.take(id),
                    ArchiveAsk::Forget(id) => archive.take(id).and(None),
                    ArchiveAsk::Clear => {
                        archive.clear();
                        None
                    }
                },
                cx,
            )
        });
        let Some(tab) = taken else {
            return;
        };
        // A private window has no space to bring the tab back to: it opens
        // there as its tabs do, private.
        if self.session.is_private() {
            self.session.open(tab.url, Placement::End, true);
        } else {
            self.session
                .bring_back_left(&tab.url, &tab.title, tab.tab_name.as_deref(), &tab.space);
        }
        self.bar = None;
    }
}
