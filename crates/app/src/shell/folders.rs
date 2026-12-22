//! The folders of the pinned tabs and the groups of the others, as the
//! shell has the user make them, open and close them, rename them, delete
//! them, and move tabs among them.
//!
//! A folder is made by the command, which puts it after the pinned tabs of
//! the space shown, from the sidebar's menu, from a pinned tab's menu with
//! that tab, or by letting a pinned tab go onto another, which makes one
//! of the two. A group is made from a tab's menu with that tab, or with
//! the tabs picked together, by the command, by letting a tab go onto
//! another, or from the sidebar's menu with a new tab. Either way its name
//! is changed at once, in its row. Deleting a folder closes the tabs it
//! holds: the user is asked first when it holds some. Closing a group
//! closes its tabs as closing each would, with no question: each can be
//! reopened.

use super::{About, Menu, Shell};
use crate::{
    context_menu::{Action, Item},
    folder_card::{FolderCard, FolderCardEvent, Stop},
    sidebar_folders::{FolderAsk, Outline},
    sidebar_keys::{self, Spot},
    tab_face::TabFace,
};
use browser_core::{
    BuiltIn, Command, FolderId, Keymap, NEW_FOLDER, NEW_GROUP, OutlineRow, Placement, Tab, TabId,
    unread::Unread,
};
use fndn::{AlertDialog, TextField};
use gpui::{
    App, AppContext as _, Context, Entity, Focusable as _, IntoElement, ParentElement as _, Window,
    div,
};
use std::collections::HashMap;

/// The questions the shell puts to the user about the folders, and about
/// the name of a tab, which is changed in its row too.
pub(super) struct FolderQuestions {
    /// The field a folder's name is changed in, in its row, and so is a
    /// tab's: see [`super::tab_names`].
    pub(super) name: Entity<TextField>,
    /// The folder whose name is being changed.
    renaming: Option<FolderId>,
    /// The tab whose name is being changed, while it is.
    pub(super) naming: Option<super::tab_names::Naming>,
    /// The last tab that was, for its card to fade with what it said.
    pub(super) named_last: Option<super::tab_names::Naming>,
    /// The row of the tab being named has the field, this frame: no card
    /// is drawn for it.
    pub(super) naming_in_row: std::cell::Cell<bool>,
    /// The folder the user is asked whether to delete, while the question
    /// is up.
    deleting: Option<FolderId>,
    /// The words of the last such question: they stay as they were while
    /// it fades, the folder gone.
    deleting_words: (String, String),
    /// The live folders: the card that makes or changes one, and what
    /// keeps them filled.
    pub(super) live: super::live_folders::LiveFolders,
    /// The card that names a folder or a group and gives it its mark.
    card: Entity<FolderCard>,
    /// The folder that card is open for: it, or the name of the folder in
    /// its row, has the keys.
    editing: Option<FolderId>,
    /// The keys are in that card, and not in the name.
    in_card: bool,
}

impl FolderQuestions {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let card = cx.new(FolderCard::new);
        cx.subscribe_in(&card, window, |shell, _, event, window, cx| {
            shell.on_folder_card(event, window, cx)
        })
        .detach();
        Self {
            card,
            name: cx.new(|cx| TextField::new(window, cx)),
            renaming: None,
            naming: None,
            named_last: None,
            naming_in_row: std::cell::Cell::new(false),
            deleting: None,
            deleting_words: (String::new(), String::new()),
            live: super::live_folders::LiveFolders::new(window, cx),
            editing: None,
            in_card: false,
        }
    }

    /// Whether a question about the folders is up: it has the keys, and
    /// the pages have no pointer.
    pub(super) fn is_open(&self) -> bool {
        self.renaming.is_some()
            || self.naming.is_some()
            || self.editing.is_some()
            || self.deleting.is_some()
            || self.live.is_open()
    }

    /// Leaves the name of the folder being renamed as it was.
    pub(super) fn forget_renaming(&mut self) {
        self.renaming = None;
    }

    /// Gives the keys to the question that is up.
    pub(super) fn take_keys(&self, window: &mut Window, cx: &mut App) {
        if self.editing.is_some() && self.in_card {
            let focus = self.card.read(cx).keys();
            if !focus.is_focused(window) {
                window.focus(&focus, cx);
            }
            return;
        }
        // The question of a deletion takes them itself as it opens.
        if self.renaming.is_some() || self.naming.is_some() {
            let focus = self.name.focus_handle(cx);
            if !focus.is_focused(window) {
                window.focus(&focus, cx);
            }
        }
        self.live.take_keys(window, cx);
    }
}

impl Shell {
    /// Makes a folder after the pinned tabs of the space shown, and has the
    /// user name it.
    pub(super) fn new_folder(&mut self, cx: &mut Context<Self>) {
        self.bar = None;
        if let Some(folder) = self.session.add_folder(NEW_FOLDER) {
            self.rename_folder(folder, cx);
        }
    }

    /// Puts `tabs`, of one kind, in a new group, or in a new folder when
    /// they are pinned, where the first stands, and has the user name it.
    pub(super) fn group_tabs(&mut self, tabs: &[TabId], cx: &mut Context<Self>) {
        self.bar = None;
        let pinned = tabs
            .first()
            .and_then(|tab| self.session.tab(*tab))
            .is_some_and(Tab::is_pinned);
        let made = match pinned {
            true => self.session.fold_tabs(tabs),
            false => self.session.group_tabs(tabs),
        };
        if let Some(made) = made {
            self.rename_folder(made, cx);
        }
    }

    /// Opens a new tab in a new group, after the others, and has the user
    /// name the group.
    pub(super) fn new_group(&mut self, cx: &mut Context<Self>) {
        let tab = self
            .session
            .open(BuiltIn::NewTab.url(), Placement::End, true);
        self.group_tabs(&[tab], cx);
    }

    /// The menu of the sidebar, asked for beside its rows: what is made
    /// there.
    pub(super) fn open_sidebar_menu(&mut self, at: gpui::Point<gpui::Pixels>, cx: &App) {
        let private = self.session.is_private();
        let keymap = self.keymap(cx);
        self.menu = Some(Menu {
            about: About::Sidebar,
            at,
            groups: vec![vec![
                // A private window keeps no pinned tab, so no folder.
                Item::new("New folder", Action::Run(Command::NewFolder))
                    .shortcut(keymap, Command::NewFolder)
                    .enabled(!private),
                // No command opens a tab in a new group: the one that
                // groups puts the active tab in one.
                Item::new("New group", Action::NewGroup),
            ]],
            highlighted: None,
            sub: None,
        });
    }

    /// The outlines of the tabs of the space shown, for the sidebar.
    pub(super) fn outline(&self) -> Outline {
        Outline {
            pinned: self.session.pinned_rows(),
            groups: self.session.group_rows(),
            renaming: self
                .folders
                .renaming
                .map(|folder| (folder, self.folders.name.clone())),
            keyed: None,
            editing: self.folders.editing,
            unread: HashMap::new(),
        }
    }

    /// What the pages of the tabs each folder of the pinned tabs of
    /// `outline` holds say is unread, as `faces` have it: added up.
    pub(super) fn folders_unread(
        &self,
        outline: &Outline,
        faces: &[TabFace],
    ) -> HashMap<FolderId, Unread> {
        let marks: HashMap<TabId, Unread> = faces
            .iter()
            .filter_map(|face| Some((face.id, face.unread?)))
            .collect();
        if marks.is_empty() {
            return HashMap::new();
        }
        let space = self.session.shown_space();
        outline
            .pinned
            .iter()
            .filter_map(|row| {
                let OutlineRow::Folder { folder, .. } = row else {
                    return None;
                };
                let held = space.tabs_in_folder(folder.id());
                let unread = held.iter().filter_map(|tab| marks.get(tab).copied());
                Some((folder.id(), Unread::sum(unread)?))
            })
            .collect()
    }

    /// Does what the user asked of the folders.
    pub(super) fn on_folder(
        &mut self,
        asked: FolderAsk,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match asked {
            FolderAsk::Toggle(folder) => self.toggle_folder(folder),
            FolderAsk::Edit(folder) => self.edit_folder(folder, cx),
            FolderAsk::Menu(folder, at) => {
                // Asked for with the keys on the folder's row, which they
                // stay on.
                let on_row = self.keyed_row(window) == Some(&Spot::Folder(folder));
                let keymap = self.keymap(cx);
                let groups = match self.session.is_group(folder) {
                    true => group_menu(keymap, self.session.is_private(), on_row),
                    false => {
                        let tabs = self.session.shown_space().tabs_in_folder(folder);
                        folder_menu(keymap, tabs.is_empty(), on_row)
                    }
                };
                self.menu = Some(Menu {
                    about: About::Folder(folder),
                    at,
                    groups,
                    highlighted: None,
                    sub: None,
                });
            }
            // A tab let go among the pinned ones, or the others: those
            // picked with it come along.
            FolderAsk::Place(tab, place) => {
                self.land_carried(tab, |session| session.place_pinned(tab, place));
            }
            FolderAsk::PlaceUnpinned(tab, place) => {
                self.land_carried(tab, |session| session.place_unpinned(tab, place));
            }
            FolderAsk::PlaceFolder(folder, place) => self.session.place_folder(folder, place),
            FolderAsk::PinGroup(group, place) => {
                self.session.pin_group_at(group, place);
            }
            FolderAsk::UnpinFolder(folder, place) => {
                self.session.unpin_folder_at(folder, place);
            }
            FolderAsk::FoldTogether(tab, onto) => {
                let picked = self.picked_with(tab);
                // Let go onto a tab of a group, it joins that group: only
                // a group or folder it makes is named.
                let joined = self.session.group_of(onto);
                if let Some(folder) = self.session.fold_together(tab, onto) {
                    if let Some(tabs) = picked {
                        self.session.gather(tab, &tabs);
                    }
                    if joined != Some(folder) {
                        self.rename_folder(folder, cx);
                    }
                }
            }
            // The name was changed with the card open: the card closes
            // with it, keeping all or putting all back.
            FolderAsk::Renamed(keep) if self.folders.editing.is_some() => {
                self.folders
                    .card
                    .update(cx, |card, cx| card.close(keep, cx));
                return;
            }
            FolderAsk::ToCard(back) => {
                self.folders.in_card = true;
                self.folders
                    .card
                    .update(cx, |card, cx| card.enter(Stop::from_name(back), cx));
                self.folders.take_keys(window, cx);
            }
            FolderAsk::Renamed(keep) => {
                if let Some(folder) = self.folders.renaming.take()
                    && keep
                {
                    let name = self.folders.name.read(cx).text().to_string();
                    self.session.rename_folder(folder, &name);
                }
            }
        }
        self.settle(window, cx);
    }

    /// Takes an action of the menu of `folder`.
    pub(super) fn take_on_folder(
        &mut self,
        folder: FolderId,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            Action::RenameFolder => self.rename_folder(folder, cx),
            Action::Run(command) => return self.run(command, window, cx),
            Action::PinGroup | Action::UnpinFolder => self.toggle_folder_pinned(folder),
            Action::Ungroup => self.session.ungroup(folder),
            Action::EditFolder => self.edit_folder(folder, cx),
            // Each of its tabs closes as it would alone, the one in view
            // last, for the next in view to be one that stays.
            Action::CloseGroup => {
                let tabs = self.session.shown_space().tabs_in_folder(folder);
                return self.take_on_picked(tabs, Action::CloseTab, window, cx);
            }
            Action::DeleteFolder => {
                let tabs = self.session.shown_space().tabs_in_folder(folder).len();
                let name = self
                    .session
                    .folder(folder)
                    .map(|folder| folder.name().to_string())
                    .unwrap_or_default();
                if tabs == 0 {
                    self.session.delete_folder(folder);
                } else {
                    let tabs = match tabs {
                        1 => "This closes the tab in it.".to_string(),
                        many => format!("This closes the {many} tabs in it."),
                    };
                    self.folders.deleting_words = (format!("Delete “{name}”?"), tabs);
                    self.folders.deleting = Some(folder);
                }
            }
            _ => {}
        }
        self.settle(window, cx);
    }

    /// Pins the group `folder`, a folder from then on, or unpins the folder,
    /// a group from then on.
    pub(super) fn toggle_folder_pinned(&mut self, folder: FolderId) {
        if self.session.is_group(folder) {
            self.session.pin_group(folder);
        } else {
            self.session.unpin_folder(folder);
        }
    }

    /// Opens `folder` if it is closed, and closes it if it is open.
    fn toggle_folder(&mut self, folder: FolderId) {
        let open = self
            .session
            .folder(folder)
            .is_some_and(|folder| folder.is_open());
        self.session.open_folder(folder, !open);
    }

    /// Opens the card that gives `folder`, a folder or a group, its mark,
    /// under its row, and has its name changed in the row; or closes it,
    /// keeping all, when it is open for it.
    pub(super) fn edit_folder(&mut self, folder: FolderId, cx: &mut Context<Self>) {
        if self.folders.editing == Some(folder) {
            self.folders
                .card
                .update(cx, |card, cx| card.close(true, cx));
            return;
        }
        // Open for another, that one keeps what the card and its row show,
        // now: the card's word that it closed comes after this.
        if let Some(other) = self.folders.editing.take() {
            self.keep_name_of(other, cx);
            self.folders
                .card
                .update(cx, |card, cx| card.close(true, cx));
        }
        let Some(mark) = self
            .session
            .folder(folder)
            .map(|folder| (folder.icon(), folder.color()))
        else {
            return;
        };
        self.rename_folder(folder, cx);
        self.folders.editing = Some(folder);
        self.folders.in_card = false;
        self.folders
            .card
            .update(cx, |card, cx| card.open(folder, mark, cx));
    }

    /// Does what the card of a folder asks: the mark it shows, as it is
    /// chosen; the name it was given, or the mark put back, as it closes.
    fn on_folder_card(
        &mut self,
        event: &FolderCardEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FolderCardEvent::Marked(folder, icon, color) => {
                self.session.mark_folder(*folder, *icon, *color);
                cx.notify();
            }
            // Closed as it opened for another folder: that one was seen to.
            FolderCardEvent::Closed { folder, .. } if self.folders.editing != Some(*folder) => {}
            FolderCardEvent::Closed { folder, keep, had } => {
                self.folders.editing = None;
                self.folders.in_card = false;
                // The name in the row goes with the card.
                match keep {
                    true => self.keep_name_of(*folder, cx),
                    false => {
                        self.folders.renaming = None;
                    }
                }
                if !*keep {
                    self.session.mark_folder(*folder, had.0, had.1);
                }
                self.settle(window, cx);
            }
            FolderCardEvent::ToName => {
                self.folders.in_card = false;
                self.folders.take_keys(window, cx);
                cx.notify();
            }
        }
    }

    /// Gives `folder` the name its row's field has, if it is being renamed,
    /// and ends the renaming.
    fn keep_name_of(&mut self, folder: FolderId, cx: &mut Context<Self>) {
        if self.folders.renaming == Some(folder) {
            self.folders.renaming = None;
            let name = self.folders.name.read(cx).text().to_string();
            self.session.rename_folder(folder, &name);
        }
    }

    /// Has the user change the name of `folder`, in its row.
    pub(super) fn rename_folder(&mut self, folder: FolderId, cx: &mut Context<Self>) {
        let Some(name) = self
            .session
            .folder(folder)
            .map(|folder| folder.name().to_string())
        else {
            return;
        };
        // The sidebar is where the row is: a folded one opens.
        self.sidebar_folded = false;
        self.folders.naming = None;
        self.folders.renaming = Some(folder);
        let unnamed = match self.session.is_group(folder) {
            true => NEW_GROUP,
            false => NEW_FOLDER,
        };
        self.folders.name.update(cx, |field, cx| {
            field.set_placeholder(unnamed, cx);
            field.set_text(name, cx);
            field.select_all(cx);
        });
    }

    /// The question asked before a folder with tabs is deleted.
    fn deleting_folder_dialog(&self, cx: &mut Context<Self>) -> AlertDialog {
        let shell = cx.weak_entity();
        let answer = move |delete: bool| {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |shell, cx| {
                        shell.answered_deleting_folder(delete, window, cx)
                    })
                    .ok();
            }
        };
        let (title, description) = &self.folders.deleting_words;
        AlertDialog::new("delete-folder", self.folders.deleting.is_some())
            .title(title.clone())
            .description(description.clone())
            .action("Delete folder")
            .danger()
            .on_cancel(answer(false))
            .on_action(answer(true))
    }

    /// The user answered whether to delete the folder they were asked
    /// about.
    fn answered_deleting_folder(
        &mut self,
        delete: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(folder) = self.folders.deleting.take()
            && delete
        {
            self.session.delete_folder(folder);
        }
        self.settle(window, cx);
    }

    /// The questions of the folders, drawn over everything while they are
    /// up and while they fade.
    pub(super) fn folder_dialogs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(self.deleting_folder_dialog(cx))
            .child(self.live_folder_card(cx))
            .child(self.folders.card.clone())
    }

    /// Whether the folder being renamed or asked about is gone.
    pub(super) fn forget_gone_folders(&mut self) {
        let session = &self.session;
        self.folders
            .renaming
            .take_if(|folder| session.folder(*folder).is_none());
        self.folders
            .deleting
            .take_if(|folder| session.folder(*folder).is_none());
        self.folders
            .naming
            .take_if(|naming| session.tab(naming.tab).is_none());
    }
}

/// The action that renames a folder or a group in its row, with the key of
/// the rows that does it when the menu was asked for `on_row`, the keys on
/// that row: no command renames a folder.
pub(super) fn rename_folder_item(on_row: bool) -> Item {
    Item::new("Rename", Action::RenameFolder)
        .keys(on_row.then(|| sidebar_keys::row_chord(sidebar_keys::RENAME)))
}

/// What can be done with a folder, from its menu, asked for `on_row` or
/// not: see [`rename_folder_item`]. An `empty` one makes no group.
fn folder_menu(keymap: &Keymap, empty: bool, on_row: bool) -> Vec<Vec<Item>> {
    vec![
        vec![
            rename_folder_item(on_row),
            Item::new("Edit folder…", Action::EditFolder),
            Item::new("Unpin as group", Action::UnpinFolder)
                .shortcut(keymap, Command::TogglePinned)
                .enabled(!empty),
        ],
        vec![
            Item::new(
                Command::NewLiveFolder.label(),
                Action::Run(Command::NewLiveFolder),
            )
            .shortcut(keymap, Command::NewLiveFolder),
        ],
        vec![Item::new("Delete folder", Action::DeleteFolder)],
    ]
}

/// What can be done with a group, from its menu, asked for `on_row` or
/// not. A private window keeps no pinned tab, so no folder to make of it.
fn group_menu(keymap: &Keymap, private: bool, on_row: bool) -> Vec<Vec<Item>> {
    vec![
        vec![
            rename_folder_item(on_row),
            Item::new("Edit group…", Action::EditFolder),
            Item::new("Pin as folder", Action::PinGroup)
                .shortcut(keymap, Command::TogglePinned)
                .enabled(!private),
            Item::new("Ungroup", Action::Ungroup),
        ],
        vec![Item::new("Close group", Action::CloseGroup)],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::Chord;

    #[test]
    fn folders_and_groups_alike_are_edited_from_their_menu() {
        let edit = |groups: &[Vec<Item>]| {
            groups
                .iter()
                .flatten()
                .find(|item| item.action == Action::EditFolder)
                .map(|item| item.label.to_string())
        };
        let keymap = Keymap::standard();
        assert_eq!(
            edit(&folder_menu(&keymap, false, false)).as_deref(),
            Some("Edit folder…")
        );
        assert_eq!(
            edit(&group_menu(&keymap, false, false)).as_deref(),
            Some("Edit group…")
        );
    }

    #[test]
    fn a_folder_s_menu_shows_its_keys_where_they_act_on_it() {
        let mut keymap = Keymap::standard();
        let keys = |groups: &[Vec<Item>]| -> Vec<Option<Chord>> {
            groups
                .iter()
                .flatten()
                .map(|item| item.keys.clone())
                .collect()
        };
        // No command renames a folder: F2 does on its row, when the keys
        // are there.
        let f2 = Some(Chord::new("f2", false, false, false));
        // The key that pins a tab pins a group, and unpins a folder.
        let pin = keymap.chord_for(Command::TogglePinned).cloned();
        assert!(pin.is_some());
        assert_eq!(
            keys(&folder_menu(&keymap, false, false)),
            [None, None, pin.clone(), None, None]
        );
        assert_eq!(
            keys(&folder_menu(&keymap, false, true)),
            [f2.clone(), None, pin.clone(), None, None]
        );
        assert_eq!(keys(&group_menu(&keymap, false, true))[0], f2);
        assert_eq!(
            keys(&group_menu(&keymap, false, false)),
            [None, None, pin, None, None]
        );
        // A command the user gave a key shows it.
        let live: Chord = "alt-shift-f7".parse().expect("a chord");
        keymap.rebind(live.clone(), Some(Command::NewLiveFolder));
        assert_eq!(keys(&folder_menu(&keymap, false, false))[3], Some(live));
    }
}
