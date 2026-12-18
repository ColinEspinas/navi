//! Translating pages in a window: which language each tab's page is in, the
//! button of the address field that offers translating it, and the pages
//! being translated.
//!
//! A page of the web tells its language once it has loaded (see
//! [`crate::translation::SAMPLE`]). One in a language the user does not read
//! is offered translating; one the user always wants translated on its site
//! is translated at once, when its models are kept. Translating asks the
//! browser's [`Translations`] to have the models ready, downloading them the
//! first time, then hands the page's text, as it comes into view, to the
//! window's translator: a page of the browser's own that is never shown, in
//! which the engine runs. A page that goes elsewhere or loads again is not
//! translated any more.

use super::{Shell, pages};
use crate::{
    page_calls, system,
    translate_button::{Act, Status, TranslateHere},
    translation::{self, Next, Translations},
};
use browser_core::{
    Tab, TabId, address,
    translation::{self as choosing, Offer, Pair, SiteChoice, detect, route},
};
use engine::{PageEvent, PageId, Storage};
use gpui::{Context, Entity, SharedString, Subscription};
use std::{
    collections::HashMap,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

/// Where the translators' pages are named from: far from the tabs' pages,
/// which are named by the tabs.
static TRANSLATORS: AtomicU64 = AtomicU64::new(1 << 61);
/// How many times a text is sent to the translator before giving up: its
/// page may still be loading the first time.
const TRIES: u32 = 3;
/// What the user is told when the translator fails.
const FAILED: &str = "Couldn't translate this page.";

/// A page being translated.
struct Run {
    /// Told apart from the runs before it in the same tab.
    id: u64,
    from: &'static str,
    to: &'static str,
    /// Its first text came back translated.
    shown: bool,
}

/// What goes of translating a page with it to another window.
#[derive(Default)]
pub(super) struct TranslationCarried {
    language: Option<&'static str>,
    /// The languages it was translated from and into.
    translated: Option<(&'static str, &'static str)>,
}

/// What a window knows of translating its tabs' pages.
#[derive(Default)]
pub(super) struct Translating {
    /// The language of each tab's page, as the models write it, once told.
    languages: HashMap<TabId, &'static str>,
    /// The pages translated, or on their way to be.
    runs: HashMap<TabId, Run>,
    last_run: u64,
    /// What went wrong the last time a tab's page was to be translated.
    problems: HashMap<TabId, SharedString>,
    /// The tab whose panel is open.
    panel: Option<TabId>,
    /// The window's translator, once it was needed.
    translator: Option<PageId>,
    /// The window follows what downloads for translating, once it asked.
    _following: Option<Subscription>,
}

impl Shell {
    /// A page tells what happened in it: one that loaded tells its
    /// language, one that has another document is not translated any more.
    pub(super) fn translation_page_event(
        &mut self,
        tab: TabId,
        event: &PageEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            PageEvent::NewDocument => {
                self.translating.languages.remove(&tab);
                self.translating.runs.remove(&tab);
                self.translating.problems.remove(&tab);
                if self.translating.panel == Some(tab) {
                    self.translating.panel = None;
                }
            }
            PageEvent::Load { loading: false, .. } => self.tell_language(tab, cx),
            _ => {}
        }
    }

    /// Has the page of `tab` tell its language, and translates it at once
    /// when the user always wants that on its site.
    fn tell_language(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if self.translating.runs.contains_key(&tab) {
            return;
        }
        let told = page_calls::evaluate(&self.engine, pages::page_of(tab), translation::SAMPLE);
        cx.spawn(async move |shell, cx| {
            let Ok(told) = told.await else { return };
            let told = translation::told(told);
            let declared = Some(told.lang.as_str()).filter(|lang| !lang.is_empty());
            let language = detect::page_language(declared, &told.sample);
            log::debug!(
                "the page of {tab:?} is in {language:?}: it says {declared:?}, from {} characters",
                told.sample.len()
            );
            let _ = shell.update(cx, |shell, cx| {
                let changed = match language {
                    Some(language) => {
                        shell.translating.languages.insert(tab, language) != Some(language)
                    }
                    None => shell.translating.languages.remove(&tab).is_some(),
                };
                if let Offer::Automatic { from, to } = shell.offer_for(tab, cx)
                    && !shell.translating.runs.contains_key(&tab)
                {
                    let ready = shell.translations(cx).read(cx).is_ready(&route(from, to));
                    // Downloading is the user's to start.
                    if ready {
                        shell.start_translating(tab, from, to, cx);
                    }
                }
                if changed {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn translations(&self, cx: &gpui::App) -> Entity<Translations> {
        self.browser.read(cx).translations().clone()
    }

    /// What is offered for the page of `tab`, as its language, the user's
    /// languages and their choices say.
    fn offer_for(&self, tab: TabId, cx: &gpui::App) -> Offer {
        let Some(page) = self.session.tab(tab).filter(|tab| tab.has_working_page()) else {
            return Offer::Nothing;
        };
        let settings = self.browser.read(cx).settings();
        let readers = settings.languages.of(&system::language_tags()).told;
        choosing::offer(
            self.translating.languages.get(&tab).copied(),
            &readers,
            &settings.translation,
            page.url(),
        )
    }

    /// The page of `tab` as the address field's button tells it: `None`
    /// when nothing is offered and it is not translated.
    pub(super) fn translate_here(&self, tab: &Tab, cx: &gpui::App) -> Option<TranslateHere> {
        let id = tab.id();
        let run = self.translating.runs.get(&id);
        let (from, to) = match (run, self.offer_for(id, cx)) {
            (Some(run), _) => (run.from, run.to),
            (None, Offer::Offered { from, to } | Offer::Automatic { from, to }) => (from, to),
            (None, Offer::Nothing) => return None,
        };
        let status = match run {
            None => Status::Original,
            Some(run) if run.shown => Status::Translated,
            Some(_) => match self.translations(cx).read(cx).progress(&route(from, to)) {
                Some(progress) => Status::Downloading(progress),
                None => Status::Starting,
            },
        };
        let settings = &self.browser.read(cx).settings().translation;
        Some(TranslateHere {
            from,
            to,
            status,
            choice: settings.choice(tab.url(), from),
            site: address::site_of(tab.url()).to_string().into(),
            private: tab.is_private(),
            panel_open: self.translating.panel == Some(id),
            problem: self.translating.problems.get(&id).cloned(),
        })
    }

    /// Whether the panel of the button is open over the page in view.
    pub(super) fn translation_panel_open(&self) -> bool {
        self.translating.panel.is_some() && self.translating.panel == self.session.in_view_id()
    }

    /// Does what the user asked of the button or its panel.
    pub(super) fn translation_act(&mut self, act: Act, cx: &mut Context<Self>) {
        match &act {
            Act::DeleteModel(pair) => return self.delete_translation_model(pair, cx),
            Act::OpenFolder => {
                let folder = self
                    .translations(cx)
                    .read(cx)
                    .store()
                    .directory()
                    .to_path_buf();
                match std::fs::create_dir_all(&folder) {
                    Ok(()) => cx.open_with_system(&folder),
                    Err(error) => log::error!("no folder for the translation models: {error}"),
                }
                return;
            }
            _ => {}
        }
        let Some(tab) = self.session.in_view_id() else {
            return;
        };
        match act {
            Act::TogglePanel => {
                self.translating.panel = match self.translating.panel {
                    Some(open) if open == tab => None,
                    _ => Some(tab),
                };
            }
            Act::DismissPanel => self.translating.panel = None,
            Act::Toggle => self.toggle_translation(cx),
            Act::Choose(choice) => self.choose_translation(tab, choice, cx),
            Act::DeleteModel(_) | Act::OpenFolder => {}
        }
        cx.notify();
    }

    /// Keeps what the user says about the language of the page of `tab` on
    /// its site. A private tab keeps nothing.
    fn choose_translation(
        &mut self,
        tab: TabId,
        choice: Option<SiteChoice>,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.session.tab(tab).filter(|tab| !tab.is_private()) else {
            return;
        };
        let url = page.url().to_string();
        let Some(&language) = self.translating.languages.get(&tab) else {
            return;
        };
        let mut settings = self.browser.read(cx).settings().clone();
        settings.translation.set_choice(&url, language, choice);
        self.change_settings(settings, cx);
        match choice {
            // Always: as it would be once it loads again.
            Some(SiteChoice::Always) if !self.translating.runs.contains_key(&tab) => {
                self.toggle_translation(cx)
            }
            // Never: the page shows its original, and the button goes, with
            // its panel.
            Some(SiteChoice::Never) => {
                self.translating.panel = None;
                if self.translating.runs.contains_key(&tab) {
                    self.toggle_translation(cx);
                }
            }
            _ => {}
        }
    }

    /// Translates the page in view, or shows its original.
    pub(super) fn toggle_translation(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self
            .session
            .in_view()
            .filter(|tab| tab.has_working_page())
            .map(|tab| tab.id())
        else {
            return;
        };
        if self.translating.runs.remove(&tab).is_some() {
            drop(page_calls::evaluate(
                &self.engine,
                pages::page_of(tab),
                translation::STOP,
            ));
            cx.notify();
            return;
        }
        let (from, to) = match self.offer_for(tab, cx) {
            Offer::Offered { from, to } | Offer::Automatic { from, to } => (from, to),
            // Offered or not, the command translates what it can.
            Offer::Nothing => {
                let settings = self.browser.read(cx).settings();
                let readers = settings.languages.of(&system::language_tags()).told;
                let to = choosing::target_language(&readers);
                match self.translating.languages.get(&tab) {
                    Some(&from) if from != to => (from, to),
                    Some(_) => return self.tell(tab, "This page is in your language", cx),
                    None => return self.tell(tab, "Can't tell this page's language", cx),
                }
            }
        };
        self.start_translating(tab, from, to, cx);
    }

    /// Translates the page of `tab` from `from` into `to`: gets the models
    /// ready, then hands the page's text to the translator as it comes.
    fn start_translating(
        &mut self,
        tab: TabId,
        from: &'static str,
        to: &'static str,
        cx: &mut Context<Self>,
    ) {
        self.translating.last_run += 1;
        let id = self.translating.last_run;
        self.translating.runs.insert(
            tab,
            Run {
                id,
                from,
                to,
                shown: false,
            },
        );
        self.translating.problems.remove(&tab);
        let translations = self.translations(cx);
        if self.translating._following.is_none() {
            // The button rings as the models download.
            self.translating._following = Some(cx.observe(&translations, |_, _, cx| cx.notify()));
        }
        let path = route(from, to);
        let ready = translations.update(cx, |translations, cx| {
            translations.prepare(path.clone(), cx)
        });
        let engine = self.engine.clone();
        let page = pages::page_of(tab);
        cx.spawn(async move |shell, cx| {
            let ready = ready.await.unwrap_or_else(|_| Err(FAILED.to_string()));
            let current = |shell: &mut Shell| {
                shell
                    .translating
                    .runs
                    .get(&tab)
                    .is_some_and(|run| run.id == id)
            };
            let prepared = shell.update(cx, |shell, cx| {
                if !current(shell) {
                    return None;
                }
                if let Err(problem) = &ready {
                    shell.translating.runs.remove(&tab);
                    shell
                        .translating
                        .problems
                        .insert(tab, problem.clone().into());
                    // The open panel says it already.
                    if shell.translating.panel != Some(tab) {
                        shell.tell(tab, problem.clone(), cx);
                    }
                    cx.notify();
                    return None;
                }
                let models =
                    translation::route_for(shell.translations(cx).read(cx).store(), &path)?;
                Some((models, shell.translator(cx)))
            });
            let Ok(Some((models, translator))) = prepared else {
                return;
            };
            let started = page_calls::evaluate(&engine, page, &translation::start(from, to)).await;
            if started.is_err() {
                let _ = shell.update(cx, |shell, cx| shell.translation_failed(tab, id, cx));
                return;
            }
            loop {
                let next = page_calls::evaluate(&engine, page, translation::NEXT).await;
                let still = shell.update(cx, |shell, _| current(shell)).unwrap_or(false);
                if !still {
                    return;
                }
                let units = match next.as_ref().map(translation::next) {
                    Ok(Next::Units(units)) if units.is_empty() => continue,
                    Ok(Next::Units(units)) => units,
                    // The page stopped, or went: nothing more to do.
                    Ok(Next::Stopped) | Err(_) => {
                        let _ = shell.update(cx, |shell, cx| {
                            if current(shell) {
                                shell.translating.runs.remove(&tab);
                                cx.notify();
                            }
                        });
                        return;
                    }
                };
                let mut texts = None;
                for _ in 0..TRIES {
                    let asked = page_calls::evaluate(
                        &engine,
                        translator,
                        &translation::translate(&models, &units),
                    )
                    .await;
                    match asked {
                        Ok(value) => {
                            texts = translation::translated(value, &units);
                            break;
                        }
                        Err(error) => {
                            log::debug!("the translator did not answer: {error}");
                            cx.background_executor()
                                .timer(Duration::from_millis(500))
                                .await;
                        }
                    }
                }
                let Some(texts) = texts else {
                    let _ = shell.update(cx, |shell, cx| shell.translation_failed(tab, id, cx));
                    return;
                };
                let applied =
                    page_calls::evaluate(&engine, page, &translation::apply(&units, &texts)).await;
                if applied.is_ok() {
                    let _ = shell.update(cx, |shell, cx| {
                        if let Some(run) = shell.translating.runs.get_mut(&tab)
                            && run.id == id
                            && !run.shown
                        {
                            run.shown = true;
                            cx.notify();
                        }
                    });
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Lets go of what the window knows of translating the page of `tab`,
    /// which goes to another window: a translation under way ends here,
    /// the page showing its original until the window it goes to
    /// translates it again with [`Shell::translation_take_up`].
    pub(super) fn translation_let_go(&mut self, tab: TabId) -> TranslationCarried {
        self.translating.problems.remove(&tab);
        if self.translating.panel == Some(tab) {
            self.translating.panel = None;
        }
        let run = self.translating.runs.remove(&tab);
        if run.is_some() {
            drop(page_calls::evaluate(
                &self.engine,
                pages::page_of(tab),
                translation::STOP,
            ));
        }
        TranslationCarried {
            language: self.translating.languages.remove(&tab),
            translated: run.map(|run| (run.from, run.to)),
        }
    }

    /// Takes up what another window knew of translating the page of `tab`,
    /// which comes here: its language, and the translation it showed,
    /// made again.
    pub(super) fn translation_take_up(
        &mut self,
        tab: TabId,
        carried: TranslationCarried,
        cx: &mut Context<Self>,
    ) {
        if let Some(language) = carried.language {
            self.translating.languages.insert(tab, language);
        }
        if let Some((from, to)) = carried.translated {
            self.start_translating(tab, from, to, cx);
        }
    }

    /// The translator failed the run `id` of `tab`: the page shows its
    /// original, and the user is told.
    fn translation_failed(&mut self, tab: TabId, id: u64, cx: &mut Context<Self>) {
        if self
            .translating
            .runs
            .get(&tab)
            .is_none_or(|run| run.id != id)
        {
            return;
        }
        self.translating.runs.remove(&tab);
        drop(page_calls::evaluate(
            &self.engine,
            pages::page_of(tab),
            translation::STOP,
        ));
        self.translating.problems.insert(tab, FAILED.into());
        if self.translating.panel != Some(tab) {
            self.tell(tab, FAILED, cx);
        }
        cx.notify();
    }

    /// The window's translator: a page of the browser's own, never shown,
    /// opened the first time it is needed, which loads the engine and the
    /// models from the profile and nothing from the network.
    fn translator(&mut self, cx: &mut Context<Self>) -> PageId {
        if let Some(page) = self.translating.translator {
            return page;
        }
        let page = PageId(TRANSLATORS.fetch_add(1, Ordering::Relaxed));
        let store = self.translations(cx).read(cx).store().clone();
        self.engine
            .serve_locally(page, translation::ORIGIN, translation::files(store));
        self.engine.open_unseen_page(
            page,
            self.pages.host(),
            &format!("{}/", translation::ORIGIN),
            Storage::Profile,
        );
        self.translating.translator = Some(page);
        page
    }

    /// Whether `page` is the window's translator.
    pub(super) fn is_translator(&self, page: PageId) -> bool {
        self.translating.translator == Some(page)
    }

    /// What the translator's page reports: one that stopped working is
    /// opened again the next time it is needed.
    pub(super) fn translator_event(&mut self, event: PageEvent) {
        match event {
            PageEvent::StoppedWorking(stoppage) => {
                log::warn!("the translator stopped working: {stoppage:?}");
                self.close_translator();
            }
            event => log::debug!("the translator: {event:?}"),
        }
    }

    /// Closes the window's translator, as the window closes.
    pub(super) fn close_translator(&mut self) {
        if let Some(page) = self.translating.translator.take() {
            self.engine.close_page(page);
        }
    }

    /// Lets go of the models of `pair` kept in the profile.
    pub(super) fn delete_translation_model(&mut self, pair: &Pair, cx: &mut Context<Self>) {
        let translations = self.translations(cx);
        translations.update(cx, |translations, cx| translations.delete(pair, cx));
        // The translator holds the models it loaded: it starts again.
        self.close_translator();
    }
}
