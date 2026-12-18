//! The folders of the pinned tabs, as the shell has the user make them,
//! open and close them, rename them, delete them, and move tabs among them.
//!
//! A folder is made by the command, which puts it after the pinned tabs of
//! the space shown, or by letting a pinned tab go onto another, which makes
//! one of the two. Either way its name is changed at once, in its row.
//! Deleting a folder closes the tabs it holds: the user is asked first when
//! it holds some.

use super::{About, Menu, Shell};
use crate::{
    context_menu::{Action, Item},
    sidebar_folders::{FolderAsk, Pinned},
    tab_face::{TabFace, UnreadMark},
};
use browser_core::{Command, FolderId, NEW_FOLDER, PinnedRow, TabId, unread::Unread};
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
}

impl FolderQuestions {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        Self {
            name: cx.new(|cx| TextField::new(window, cx)),
            renaming: None,
            naming: None,
            named_last: None,
            naming_in_row: std::cell::Cell::new(false),
            deleting: None,
            deleting_words: (String::new(), String::new()),
            live: super::live_folders::LiveFolders::new(window, cx),
        }
    }

    /// Whether a question about the folders is up: it has the keys, and
    /// the pages have no pointer.
    pub(super) fn is_open(&self) -> bool {
        self.renaming.is_some()
            || self.naming.is_some()
            || self.deleting.is_some()
            || self.live.is_open()
    }

    /// Leaves the name of the folder being renamed as it was.
    pub(super) fn forget_renaming(&mut self) {
        self.renaming = None;
    }

    /// Gives the keys to the question that is up.
    pub(super) fn take_keys(&self, window: &mut Window, cx: &mut App) {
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

    /// The outline of the pinned tabs of the space shown, for the sidebar.
    pub(super) fn pinned_outline(&self) -> Pinned {
        Pinned {
            rows: self.session.pinned_rows(),
            renaming: self
                .folders
                .renaming
                .map(|folder| (folder, self.folders.name.clone())),
            keyed: None,
            unread: HashMap::new(),
        }
    }

    /// What the pages of the tabs each folder of `pinned` holds say is
    /// unread, as `faces` have it: added up, and faded when every one of
    /// those pages sleeps.
    pub(super) fn folders_unread(
        &self,
        pinned: &Pinned,
        faces: &[TabFace],
    ) -> HashMap<FolderId, UnreadMark> {
        let marks: HashMap<TabId, UnreadMark> = faces
            .iter()
            .filter_map(|face| Some((face.id, face.unread_mark()?)))
            .collect();
        if marks.is_empty() {
            return HashMap::new();
        }
        let space = self.session.shown_space();
        pinned
            .rows
            .iter()
            .filter_map(|row| {
                let PinnedRow::Folder { folder, .. } = row else {
                    return None;
                };
                let held: Vec<UnreadMark> = space
                    .tabs_in_folder(folder.id())
                    .iter()
                    .filter_map(|tab| marks.get(tab).copied())
                    .collect();
                let unread = Unread::sum(held.iter().map(|mark| mark.unread))?;
                let asleep = held.iter().all(|mark| mark.asleep);
                Some((folder.id(), UnreadMark { unread, asleep }))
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
            FolderAsk::Toggle(folder) => {
                let open = self
                    .session
                    .folder(folder)
                    .is_some_and(|folder| folder.is_open());
                self.session.open_folder(folder, !open);
            }
            FolderAsk::Menu(folder, at) => {
                self.menu = Some(Menu {
                    about: About::Folder(folder),
                    at,
                    groups: folder_menu(),
                    highlighted: None,
                });
            }
            // A tab let go among the pinned ones: those picked with it come
            // along.
            FolderAsk::Place(tab, place) => {
                self.land_carried(tab, |session| session.place_pinned(tab, place));
            }
            FolderAsk::FoldTogether(tab, onto) => {
                let picked = self.picked_with(tab);
                if let Some(folder) = self.session.fold_together(tab, onto) {
                    if let Some(tabs) = picked {
                        self.session.gather(tab, &tabs);
                    }
                    self.rename_folder(folder, cx);
                }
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
        self.folders.name.update(cx, |field, cx| {
            field.set_placeholder(NEW_FOLDER, cx);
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

/// What can be done with a folder, from its menu.
fn folder_menu() -> Vec<Vec<Item>> {
    vec![
        vec![Item::new("Rename", Action::RenameFolder)],
        vec![Item::new(
            Command::NewLiveFolder.label(),
            Action::Run(Command::NewLiveFolder),
        )],
        vec![Item::new("Delete folder", Action::DeleteFolder)],
    ]
}
