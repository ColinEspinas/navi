//! The spaces of a window, as the shell has the user go between them, make
//! them, rename them and delete them.
//!
//! Making a space and renaming one go through the [`SpaceDialog`]. Deleting
//! a space closes its tabs: the user is asked first when it has some. A
//! window keeps its last space, and a private window has no other.

use super::Shell;
use crate::{
    command_bar::Listing,
    space_dialog::{Chosen, Editing, SpaceDialog, SpaceDialogEvent},
};
use browser_core::{Command, SpaceId};
use fndn::AlertDialog;
use gpui::{App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Window, div};

/// The questions the shell puts to the user about its spaces.
pub(super) struct SpaceQuestions {
    dialog: Entity<SpaceDialog>,
    /// The dialog that names a space is open.
    naming: bool,
    /// The space the user is asked whether to delete, while the question
    /// is up.
    deleting: Option<SpaceId>,
    /// The words of the last such question: they stay as they were while
    /// it fades, the space gone.
    deleting_words: (String, String),
}

impl SpaceQuestions {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let dialog = cx.new(|cx| SpaceDialog::new(window, cx));
        cx.subscribe_in(&dialog, window, |shell, _, event, window, cx| match event {
            SpaceDialogEvent::Closed(chosen) => shell.space_named(chosen.clone(), window, cx),
        })
        .detach();
        Self {
            dialog,
            naming: false,
            deleting: None,
            deleting_words: (String::new(), String::new()),
        }
    }

    /// Whether a question about the spaces is up: it has the keys, and the
    /// pages have no pointer.
    pub(super) fn is_open(&self) -> bool {
        self.naming || self.deleting.is_some()
    }

    /// Gives the keys to the question that is up.
    pub(super) fn take_keys(&self, window: &mut Window, cx: &mut App) {
        // The question of a deletion takes them itself as it opens.
        if self.naming {
            let dialog = self.dialog.clone();
            dialog.update(cx, |dialog, cx| dialog.take_keys(window, cx));
        }
    }
}

impl Shell {
    /// Runs a command about the spaces.
    pub(super) fn run_on_spaces(&mut self, command: Command, cx: &mut Context<Self>) {
        self.bar = None;
        // A private window's tabs are one set: there is nothing to go to,
        // make or delete.
        if self.session.is_private() {
            return;
        }
        match command {
            Command::NextSpace => self.session.show_next_space(),
            Command::PreviousSpace => self.session.show_previous_space(),
            Command::NewSpace => {
                let (suggested, icon) = (
                    self.session.name_for_new_space(),
                    self.session.icon_for_new_space(),
                );
                self.spaces.naming = true;
                self.spaces.dialog.update(cx, |dialog, cx| {
                    dialog.open(Editing::New, "", &suggested, icon, None, cx)
                });
            }
            Command::RenameSpace => {
                let space = self.session.shown_space();
                let (id, name, icon, color) = (
                    space.id(),
                    space.name().to_string(),
                    space.icon(),
                    space.color(),
                );
                self.spaces.naming = true;
                self.spaces.dialog.update(cx, |dialog, cx| {
                    dialog.open(Editing::Space(id), &name, &name, icon, color, cx)
                });
            }
            Command::DeleteSpace => {
                let space = self.session.shown_space();
                let (id, tabs) = (space.id(), space.tabs().len());
                if self.session.spaces().len() <= 1 {
                    if let Some(tab) = self.session.in_view_id() {
                        self.tell(tab, "A window keeps its last space", cx);
                    }
                } else if tabs == 0 {
                    self.session.delete_space(id);
                } else {
                    let tabs = match tabs {
                        1 => "Its tab closes with it.".to_string(),
                        many => format!("Its {many} tabs close with it."),
                    };
                    self.spaces.deleting_words = (format!("Delete “{}”?", space.name()), tabs);
                    self.spaces.deleting = Some(id);
                }
            }
            _ => {}
        }
    }

    /// The user closed the dialog that names a space, having chosen this
    /// or nothing.
    fn space_named(&mut self, chosen: Option<Chosen>, window: &mut Window, cx: &mut Context<Self>) {
        self.spaces.naming = false;
        if let Some(chosen) = chosen {
            match chosen.editing {
                Editing::New => {
                    let made = self
                        .session
                        .add_space(&chosen.name, chosen.icon, chosen.color);
                    if let Some(space) = made {
                        self.session.show_space(space);
                        // A space starts with no tab: the user is ready to go
                        // somewhere in it.
                        return self.open_bar(Listing::Places, window, cx);
                    }
                }
                Editing::Space(space) => {
                    self.session.rename_space(space, &chosen.name);
                    self.session.mark_space(space, chosen.icon, chosen.color);
                }
            }
        }
        self.settle(window, cx);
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
            self.session.delete_space(space);
        }
        self.settle(window, cx);
    }

    /// The dialogs of the spaces, drawn over everything while they are up
    /// and while they fade.
    pub(super) fn space_dialogs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(self.spaces.dialog.clone())
            .child(self.deleting_space_dialog(cx))
    }
}
