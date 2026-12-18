//! Going to a section of the settings, or to a setting in it: from the list
//! of sections, from the command bar, from another page of the browser's
//! own. The tab of the settings goes to the section's address, which is
//! what keeps the section when the tab is kept and comes back.

use super::Shell;
use crate::settings_page::Section;
use browser_core::{BuiltIn, TabId, settings_sections::Place};
use gpui::{Context, Window};

impl Shell {
    /// Shows the settings on `section`, scrolled to the card titled `card`:
    /// in their tab if they have one, as [`Shell::show`] has it. Another
    /// section opens at its top; the one on show stays where it is
    /// scrolled, unless a card is asked for.
    pub(super) fn show_settings(&mut self, section: Section, card: Option<&'static str>) {
        self.show(BuiltIn::Settings);
        let Some(tab) = self.tab_on(BuiltIn::Settings) else {
            return;
        };
        let shown = self
            .session
            .tab(tab)
            .and_then(|tab| Section::of_url(tab.url()));
        if shown != Some(section) {
            self.session.navigate(tab, section.url());
        }
        if let Some(card) = card {
            self.settings_scroll.to_card(tab, card);
        }
        // What is kept of where the settings were scrolled goes with the
        // tabs that left them.
        let on_settings: std::collections::HashSet<TabId> = self
            .session
            .all_tabs()
            .filter(|tab| tab.built_in() == Some(BuiltIn::Settings))
            .map(|tab| tab.id())
            .collect();
        self.settings_scroll
            .keep_only(|tab| on_settings.contains(&tab));
    }

    /// Opens the settings at `place`, chosen in the command bar. A mini
    /// window has no room for them: the window in front shows them, and comes
    /// forward.
    pub(super) fn open_setting(
        &mut self,
        place: &'static Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mini.is_on() {
            let browser = self.browser.clone();
            cx.defer(move |cx| {
                let main = browser.read(cx).front_window();
                if let Some(main) = main {
                    let _ = main.update(cx, |shell, window, cx| {
                        window.activate_window();
                        shell.show_settings(place.section, place.card);
                        shell.settle(window, cx);
                    });
                }
            });
        } else {
            self.show_settings(place.section, place.card);
        }
        self.settle(window, cx);
    }
}
