//! The spaces of a window, as the shell has the user go between them, make
//! them, rename them, delete them, and say what each keeps apart.
//!
//! Making a space and changing one go through the [`SpacePopover`], by the
//! button that opened it or the mark of the space. The commands change the
//! space shown; the menu of a mark changes its space, whichever is shown,
//! without going to it. Deleting a space closes
//! its tabs: the user is asked first when it has some, or sign-ins of its
//! own, which go with it. A window keeps its last space, and a private
//! window has no other.
//!
//! A separate space keeps what sites store for its tabs in a storage of
//! its own. Made separate, its pages load again there; made to share the
//! profile's again, the user is asked first, for its storage is deleted.
//! A tab that goes to a space that keeps what sites store elsewhere loads
//! again there, and the user is told.

use super::{About, Menu};
use super::{NOTICE_TIME, Shell};
use crate::context_menu::{Action, Item};
use crate::{
    command_bar::Listing,
    space_bar::{self, Spaces, Trigger},
    space_popover::{Apart, Chosen, Editing, SpacePopover, SpacePopoverEvent},
    space_swipe::{self, Landing},
};
use browser_core::{
    Command, SpaceIcon, SpaceId, StorageId, TabId,
    pages::{self, PageStorage},
};
use fndn::AlertDialog;
use gpui::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, SharedString, Window,
    div,
};

/// The questions the shell puts to the user about its spaces.
pub(super) struct SpaceQuestions {
    /// The card that names a space and marks it.
    card: Entity<SpacePopover>,
    /// The card is open.
    naming: bool,
    /// The space the user is asked whether to delete, while the question
    /// is up.
    deleting: Option<SpaceId>,
    /// The words of the last such question: they stay as they were while
    /// it fades, the space gone.
    deleting_words: (String, String),
    /// The separate space the user is asked whether to make share the
    /// profile's storage again, deleting its own, while the question is up.
    sharing: Option<SpaceId>,
    /// The words of the last such question.
    sharing_words: String,
}

impl SpaceQuestions {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let card = cx.new(|cx| SpacePopover::new(window, cx));
        cx.subscribe_in(&card, window, |shell, _, event, window, cx| match event {
            SpacePopoverEvent::Closed(chosen) => shell.space_named(chosen.clone(), window, cx),
        })
        .detach();
        Self {
            card,
            naming: false,
            deleting: None,
            deleting_words: (String::new(), String::new()),
            sharing: None,
            sharing_words: String::new(),
        }
    }

    /// Whether a question about the spaces is up: it has the keys, and the
    /// pages have no pointer.
    pub(super) fn is_open(&self) -> bool {
        self.naming || self.deleting.is_some() || self.sharing.is_some()
    }

    /// Gives the keys to the question that is up.
    pub(super) fn take_keys(&self, window: &mut Window, cx: &mut App) {
        // The questions of a deletion take them themselves as they open.
        if self.naming {
            let card = self.card.clone();
            card.update(cx, |card, cx| card.take_keys(window, cx));
        }
    }
}

impl Shell {
    /// Goes to `space`, as the user asked: in the sidebar, its tabs move
    /// to it as two fingers swiped sideways would take them, and it is
    /// shown halfway; where no sidebar shows the spaces, it is shown at
    /// once.
    pub(super) fn go_to_space(&mut self, space: SpaceId, window: &Window, cx: &mut Context<Self>) {
        self.bar = None;
        let gone = space_swipe::drawn(window).is_some_and(|reach| reach.go(space, cx));
        if !gone {
            self.session.show_space(space);
        }
    }

    /// Goes to the space beside the one shown, on the side of `landing`:
    /// the spaces stop at the first and the last, where the sidebar's tabs
    /// give a little and come back.
    fn go_beside(&mut self, landing: Landing, window: &Window, cx: &mut Context<Self>) {
        let beside = match landing {
            Landing::Before => self.session.previous_space_id(),
            Landing::After => self.session.next_space_id(),
            Landing::Back => None,
        };
        match beside {
            Some(space) => self.go_to_space(space, window, cx),
            None => {
                if let Some(reach) = space_swipe::drawn(window) {
                    reach.bump(landing, cx);
                }
            }
        }
    }

    /// Runs a command about the spaces.
    pub(super) fn run_on_spaces(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.bar = None;
        // A private window's tabs are one set: there is nothing to go to,
        // make or delete.
        if self.session.is_private() {
            return;
        }
        match command {
            Command::NextSpace => self.go_beside(Landing::After, window, cx),
            Command::PreviousSpace => self.go_beside(Landing::Before, window, cx),
            // The button that makes a space closes the card it opened, as a
            // popover's trigger does.
            Command::NewSpace if self.spaces.card.read(cx).editing() == Some(Editing::New) => {
                self.spaces
                    .card
                    .update(cx, |card, cx| card.close(false, cx));
            }
            Command::NewSpace => {
                let (suggested, icon) = (
                    self.session.name_for_new_space(),
                    self.session.icon_for_new_space(),
                );
                // By the button that makes a space, or the one in its place
                // when the marks do not all fit, or else by the mark of the
                // space shown, the one that is always drawn.
                let shown = Trigger::Space(self.session.shown_space_id());
                let triggers = vec![Trigger::NewSpace, Trigger::AllSpaces, shown];
                self.spaces.naming = true;
                self.spaces.card.update(cx, |card, cx| {
                    // The name it would get is there to keep or type over.
                    card.open(
                        Editing::New,
                        &suggested,
                        &suggested,
                        icon,
                        None,
                        Apart::default(),
                        triggers,
                        cx,
                    )
                });
            }
            Command::RenameSpace => self.edit_space(self.session.shown_space_id(), cx),
            Command::DeleteSpace => self.delete_space(self.session.shown_space_id(), cx),
            _ => {}
        }
    }

    /// The menu of a space, asked for on its mark at `at`.
    pub(super) fn open_space_menu(
        &mut self,
        space: SpaceId,
        at: gpui::Point<gpui::Pixels>,
        cx: &gpui::App,
    ) {
        // A private window's tabs are one set, with nothing to change.
        if self.session.is_private() || self.session.space(space).is_none() {
            return;
        }
        self.menu = Some(Menu {
            groups: space_bar::mark_menu(&Spaces::of(&self.session), space, self.keymap(cx)),
            about: About::Space(space),
            at,
            highlighted: None,
            sub: None,
        });
    }

    /// Does what was chosen in the menu of a space.
    pub(super) fn take_on_space(&mut self, space: SpaceId, action: Action, cx: &mut Context<Self>) {
        self.bar = None;
        if self.session.is_private() {
            return;
        }
        match action {
            Action::EditSpace => self.edit_space(space, cx),
            Action::DeleteSpace => self.delete_space(space, cx),
            _ => {}
        }
    }

    /// Opens the card that names and marks `space`, by its mark, the space
    /// shown staying the one shown.
    fn edit_space(&mut self, id: SpaceId, cx: &mut Context<Self>) {
        let Some(space) = self.session.space(id) else {
            return;
        };
        let (name, icon, color) = (space.name().to_string(), space.icon(), space.color());
        let apart = Apart {
            separate: space.is_separate(),
            sites: space.claimed_sites().join(", "),
        };
        // By its mark, or the button in its place when the marks do not all
        // fit.
        let triggers = vec![Trigger::Space(id), Trigger::AllSpaces];
        self.spaces.naming = true;
        self.spaces.card.update(cx, |card, cx| {
            card.open(
                Editing::Space(id),
                &name,
                &name,
                icon,
                color,
                apart,
                triggers,
                cx,
            )
        });
    }

    /// Opens the card that names and marks `folder`, a folder or a group,
    /// by its row: a space's card, without what a space keeps apart.
    pub(super) fn edit_folder(&mut self, folder: browser_core::FolderId, cx: &mut Context<Self>) {
        let Some((name, icon, color)) = self.session.folder(folder).map(|folder| {
            (
                folder.name().to_string(),
                folder.icon().unwrap_or(SpaceIcon::Folder),
                folder.color(),
            )
        }) else {
            return;
        };
        // The sidebar is where the row is: a folded one opens.
        self.sidebar_folded = false;
        let unnamed = match self.session.is_group(folder) {
            true => browser_core::NEW_GROUP,
            false => browser_core::NEW_FOLDER,
        };
        self.spaces.naming = true;
        let triggers = vec![Trigger::Folder(folder)];
        self.spaces.card.update(cx, |card, cx| {
            card.open(
                Editing::Folder(folder),
                &name,
                unnamed,
                icon,
                color,
                Apart::default(),
                triggers,
                cx,
            )
        });
    }

    /// Deletes `space`, closing its tabs: the user is asked first when it
    /// has some, or sign-ins of its own. The last space stays.
    fn delete_space(&mut self, id: SpaceId, cx: &mut Context<Self>) {
        let Some(space) = self.session.space(id) else {
            return;
        };
        let (name, tabs, separate) = (
            space.name().to_string(),
            space.tabs().len(),
            space.is_separate(),
        );
        if self.session.spaces().len() <= 1 {
            if let Some(tab) = self.session.in_view_id() {
                self.tell(tab, "Can't delete the last space", cx);
            }
        } else if tabs == 0 && !separate {
            self.session.delete_space(id);
        } else {
            self.spaces.deleting_words =
                (format!("Delete “{name}”?"), deleting_words(tabs, separate));
            self.spaces.deleting = Some(id);
        }
    }

    /// The user closed the card that names a space, having chosen this
    /// or nothing.
    fn space_named(&mut self, chosen: Option<Chosen>, window: &mut Window, cx: &mut Context<Self>) {
        self.spaces.naming = false;
        if let Some(chosen) = chosen {
            let space = match chosen.editing {
                Editing::New => {
                    let Some(space) =
                        self.session
                            .add_space(&chosen.name, chosen.icon, chosen.color)
                    else {
                        return self.settle(window, cx);
                    };
                    // Shown first: what the user is told of it is told
                    // there.
                    self.session.show_space(space);
                    self.keep_apart(space, &chosen.apart, cx);
                    // A space starts with no tab: the user is ready to go
                    // somewhere in it.
                    return self.open_bar(Listing::Places, window, cx);
                }
                Editing::Space(space) => {
                    self.session.rename_space(space, &chosen.name);
                    self.session.mark_space(space, chosen.icon, chosen.color);
                    space
                }
                // A folder's own glyph is the folder, which opens and
                // closes: chosen, it is no icon of the user's.
                Editing::Folder(folder) => {
                    self.session.rename_folder(folder, &chosen.name);
                    let icon = (chosen.icon != SpaceIcon::Folder).then_some(chosen.icon);
                    self.session.mark_folder(folder, icon, chosen.color);
                    return self.settle(window, cx);
                }
            };
            self.keep_apart(space, &chosen.apart, cx);
        }
        self.settle(window, cx);
    }

    /// Has a space keep apart what the user chose in its card: the sites
    /// it claims, and whether it is separate. Making it share the profile's
    /// storage again deletes its own: the user is asked first.
    fn keep_apart(&mut self, space: SpaceId, apart: &Apart, cx: &mut Context<Self>) {
        let unread = self.session.claim_sites(space, apart.typed_sites());
        let Some(name) = self
            .session
            .space(space)
            .map(|space| space.name().to_string())
        else {
            return;
        };
        let separate = self
            .session
            .space(space)
            .is_some_and(|space| space.is_separate());
        match (separate, apart.separate) {
            (false, true) => {
                self.session.set_storage(space, Some(StorageId::new()));
                let reloads = self.pages_of_space(space).next().is_some();
                if reloads {
                    self.tell_in_view(format!("“{name}” has its own sign-ins now"), cx);
                }
            }
            (true, false) => {
                self.spaces.sharing_words = format!("Delete the sign-ins of “{name}”?");
                self.spaces.sharing = Some(space);
            }
            _ => {}
        }
        if let Some(first) = unread.first() {
            let text = match unread.len() {
                1 => format!("“{first}” isn't a site: it was left out"),
                _ => format!("“{first}” and others aren't sites: they were left out"),
            };
            self.tell_in_view(text, cx);
        }
    }

    /// The tabs of a space that have a page.
    fn pages_of_space(&self, space: SpaceId) -> impl Iterator<Item = TabId> + '_ {
        self.session
            .space(space)
            .into_iter()
            .flat_map(|space| space.tabs())
            .map(|tab| tab.id())
            .filter(|tab| self.pages.has_page(*tab))
    }

    /// Moves a tab to another space. A tab whose page keeps what sites
    /// store elsewhere than that space does loads again there, and the user
    /// is told; one with downloads under way is not moved, for they would
    /// stop.
    pub(super) fn move_tab_to_space(&mut self, tab: TabId, space: SpaceId, cx: &mut Context<Self>) {
        let Some(after) = self.storage_moved(&[tab], space, cx) else {
            return;
        };
        self.session.move_to_space(tab, space);
        self.tell_reloaded(after, space, cx);
    }

    /// Moves the split `tab` is in to another space, whole, as
    /// [`move_tab_to_space`](Self::move_tab_to_space) moves one tab: none
    /// of it moves while one of its pages that would load again downloads.
    pub(super) fn move_split_to_space(
        &mut self,
        tab: TabId,
        space: SpaceId,
        cx: &mut Context<Self>,
    ) {
        let tabs: Vec<TabId> = match self.session.split_of(tab) {
            Some(split) => split.tabs().collect(),
            None => return self.move_tab_to_space(tab, space, cx),
        };
        let Some(after) = self.storage_moved(&tabs, space, cx) else {
            return;
        };
        self.session.move_split_to_space(tab, space);
        self.tell_reloaded(after, space, cx);
    }

    /// Asks, in a menu at `at`, whether the split `tab` is in goes to
    /// `space` with it, or the tab alone.
    pub(super) fn ask_how_split_moves(
        &mut self,
        tab: TabId,
        space: SpaceId,
        at: gpui::Point<gpui::Pixels>,
    ) {
        let Some(name) = self
            .session
            .space(space)
            .map(|space| space.name().to_string())
        else {
            return;
        };
        self.menu = Some(Menu {
            groups: vec![vec![
                Item::new(
                    format!("Move the split to {name}"),
                    Action::MoveSplitToSpace(space),
                ),
                Item::new("Move only this tab", Action::MoveTabAloneToSpace(space)),
            ]],
            about: About::Tab(tab),
            at,
            highlighted: None,
            sub: None,
        });
    }

    /// Where the pages of `tabs` keep what sites store once they are in
    /// `space`, when one of them that runs loads again for it: `None`, and
    /// the user told why, when such a one downloads and none may move.
    fn storage_moved(
        &mut self,
        tabs: &[TabId],
        space: SpaceId,
        cx: &mut Context<Self>,
    ) -> Option<Option<PageStorage>> {
        let storage = self.session.space(space).and_then(|space| space.storage());
        let mut reloaded = None;
        for tab in tabs {
            let Some(moving) = self.session.tab(*tab) else {
                continue;
            };
            let before = pages::storage_of(&self.session, moving);
            let after = match (before, storage) {
                (PageStorage::Private, _) => PageStorage::Private,
                (_, Some(storage)) => PageStorage::Separate(storage),
                (_, None) => PageStorage::Profile,
            };
            if before != after && self.pages.has_page(*tab) {
                if self.pages.is_downloading(*tab) {
                    self.tell_in_view("Can't move a tab while it downloads", cx);
                    return None;
                }
                reloaded = Some(after);
            }
        }
        Some(reloaded)
    }

    /// Tells the user the pages moved to `space` loaded again, with the
    /// sign-ins they now have, when they did.
    fn tell_reloaded(
        &mut self,
        after: Option<PageStorage>,
        space: SpaceId,
        cx: &mut Context<Self>,
    ) {
        let Some(after) = after else {
            return;
        };
        let text = match (after, self.session.space(space)) {
            (PageStorage::Separate(_), Some(space)) => {
                format!("Reloaded with the sign-ins of “{}”", space.name())
            }
            _ => "Reloaded with the shared sign-ins".to_string(),
        };
        self.tell_in_view(text, cx);
    }

    /// Has the space of `tab` claim the site of its address, or no longer,
    /// from the tab's menu, and tells the user so.
    pub(super) fn claim_site(&mut self, tab: TabId, claim: bool, cx: &mut Context<Self>) {
        let (Some(space), Some(url)) = (
            self.session.space_of(tab),
            self.session.tab(tab).map(|tab| tab.url().to_string()),
        ) else {
            return;
        };
        let site = browser_core::space::site_to_claim(&url).unwrap_or_default();
        let name = self
            .session
            .space(space)
            .map(|space| space.name().to_string())
            .unwrap_or_default();
        let text = if claim {
            if !self.session.claim_site_of(space, &url) {
                return;
            }
            format!("{site} opens in “{name}” from now on")
        } else {
            self.session.release_site_of(space, &url);
            format!("{site} no longer opens in “{name}”")
        };
        self.tell_in_view(text, cx);
    }

    /// Tells `text` over what is in view, for a moment.
    pub(super) fn tell_in_view(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let tab = self.session.in_view_id();
        self.tell_for(tab, text, None, None, NOTICE_TIME, cx);
    }

    /// Has the engine delete a storage no space keeps any more.
    fn forget_storage(&self, storage: StorageId, cx: &App) {
        self.browser
            .read(cx)
            .engine()
            .forget_storage(storage.as_u64());
    }

    /// The question asked before a space with tabs is deleted.
    fn deleting_space_dialog(&self, cx: &mut Context<Self>) -> AlertDialog {
        let shell = cx.weak_entity();
        let answer = move |delete: bool| {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |shell, cx| {
                        shell.answered_deleting_space(delete, window, cx)
                    })
                    .ok();
            }
        };
        let (title, description) = &self.spaces.deleting_words;
        AlertDialog::new("delete-space", self.spaces.deleting.is_some())
            .title(title.clone())
            .description(description.clone())
            .action("Delete space")
            .danger()
            .on_cancel(answer(false))
            .on_action(answer(true))
    }

    /// The user answered whether to delete the space they were asked about.
    fn answered_deleting_space(
        &mut self,
        delete: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(space) = self.spaces.deleting.take()
            && delete
        {
            let storage = self.session.space(space).and_then(|space| space.storage());
            if self.session.delete_space(space)
                && let Some(storage) = storage
            {
                // Its tabs' pages close as the session settles, before the
                // engine gets to this.
                self.forget_storage(storage, cx);
            }
        }
        self.settle(window, cx);
    }

    /// The question asked before a separate space shares the profile's
    /// storage again.
    fn sharing_space_dialog(&self, cx: &mut Context<Self>) -> AlertDialog {
        let shell = cx.weak_entity();
        let answer = move |share: bool| {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |shell, cx| {
                        shell.answered_sharing_space(share, window, cx)
                    })
                    .ok();
            }
        };
        AlertDialog::new("share-space", self.spaces.sharing.is_some())
            .title(self.spaces.sharing_words.clone())
            .description(
                "Its tabs reload with the sign-ins the other spaces share, and the cookies and \
                 site data kept for it are deleted.",
            )
            .action("Delete sign-ins")
            .danger()
            .on_cancel(answer(false))
            .on_action(answer(true))
    }

    /// The user answered whether a separate space shares the profile's
    /// storage again, its own deleted.
    fn answered_sharing_space(&mut self, share: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(space) = self.spaces.sharing.take()
            && share
            && let Some(storage) = self.session.set_storage(space, None)
        {
            self.forget_storage(storage, cx);
        }
        self.settle(window, cx);
    }

    /// The questions of the spaces, drawn over everything while they are up
    /// and while they fade.
    pub(super) fn space_dialogs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(self.spaces.card.clone())
            .child(self.deleting_space_dialog(cx))
            .child(self.sharing_space_dialog(cx))
    }
}

/// What the question asked before a space is deleted says goes with it:
/// its `tabs`, and its sign-ins when it is `separate`.
fn deleting_words(tabs: usize, separate: bool) -> String {
    let closes = match tabs {
        0 => String::new(),
        1 => "This closes its tab.".to_string(),
        many => format!("This closes its {many} tabs."),
    };
    match separate {
        true => format!("{closes} Its sign-ins and site data are deleted too.")
            .trim()
            .to_string(),
        false => closes,
    }
}

#[cfg(test)]
mod tests {
    use super::deleting_words;

    #[test]
    fn the_question_before_deleting_a_space_says_what_goes_with_it() {
        assert_eq!(deleting_words(1, false), "This closes its tab.");
        assert_eq!(deleting_words(3, false), "This closes its 3 tabs.");
        assert_eq!(
            deleting_words(2, true),
            "This closes its 2 tabs. Its sign-ins and site data are deleted too."
        );
        assert_eq!(
            deleting_words(0, true),
            "Its sign-ins and site data are deleted too."
        );
    }
}
