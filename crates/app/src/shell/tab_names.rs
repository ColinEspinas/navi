//! The names the user gives tabs, as the shell asks for them: see
//! [`crate::tab_name`]. The field is the one a folder is renamed in: one
//! name is changed at a time.

use super::Shell;
use crate::{
    sidebar_folders,
    tab_face::TabFace,
    tab_name::{NameCard, TabNameAsk},
};
use browser_core::TabId;
use gpui::{Context, IntoElement, Pixels, Point, Window};

/// A tab whose name is being changed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Naming {
    pub tab: TabId,
    /// Where the user asked, for the card to stand by when the tab has no
    /// row to be named in.
    pub at: Option<Point<Pixels>>,
}

impl Shell {
    /// Does what the user asked about the name of a tab.
    pub(super) fn on_tab_name(
        &mut self,
        asked: TabNameAsk,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match asked {
            TabNameAsk::Rename(tab, at) => self.rename_tab(tab, at, cx),
            TabNameAsk::Named(keep) => {
                if let Some(naming) = self.folders.naming.take()
                    && keep
                {
                    let name = self.folders.name.read(cx).text().to_string();
                    // Left as it was given, it is no name of the user's: the
                    // tab goes on being called what its page is.
                    let given = self.session.tab(naming.tab).map(|tab| tab.to_name());
                    if given.as_ref() != Some(&name) {
                        self.session.rename_tab(naming.tab, &name);
                    }
                }
            }
        }
        self.settle(window, cx);
    }

    /// Has the user change the name of `tab`: its name, or what its page is
    /// called without its count, is in the field, all of it selected, and the page's title
    /// stands in an empty field for what a name of nothing gives back.
    pub(super) fn rename_tab(
        &mut self,
        tab: TabId,
        at: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        // A peek is no tab to name.
        let Some((label, title)) = self
            .session
            .tab(tab)
            .filter(|_| self.session.peeked_from(tab).is_none())
            .map(|tab| (tab.to_name(), tab.title().to_string()))
        else {
            return;
        };
        self.bar = None;
        self.menu = None;
        // One name is changed at a time.
        self.folders.forget_renaming();
        let naming = Naming { tab, at };
        self.folders.naming = Some(naming);
        self.folders.named_last = Some(naming);
        self.folders.name.update(cx, |field, cx| {
            field.set_placeholder(title, cx);
            field.set_text(label, cx);
            field.select_all(cx);
        });
    }

    /// Gives the field to the row of the tab being named, among `faces`,
    /// when `rows_shown` says the sidebar shows its rows and the tab is
    /// listed there. Otherwise the card has it.
    pub(super) fn mark_naming(&self, faces: &mut [TabFace], rows_shown: bool) {
        let Some(naming) = self.folders.naming else {
            return;
        };
        let listed = rows_shown
            && sidebar_folders::listed(faces, &self.outline())
                .iter()
                .any(|face| face.id == naming.tab);
        self.folders.naming_in_row.set(listed);
        if listed && let Some(face) = faces.iter_mut().find(|face| face.id == naming.tab) {
            face.renaming = Some(self.folders.name.clone());
        }
    }

    /// The card a tab is named in when its row cannot show the field, while
    /// it is open and while it fades.
    pub(super) fn tab_name_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.folders.naming.is_some() && !self.folders.naming_in_row.get();
        let shell = cx.weak_entity();
        let on_intent: super::IntentHandler = std::rc::Rc::new(move |intent, window, cx| {
            let _ = shell.update(cx, |shell, cx| shell.handle(intent, window, cx));
        });
        let at = self.folders.named_last.and_then(|naming| naming.at);
        NameCard::new(open, at, self.folders.name.clone(), on_intent)
    }
}
