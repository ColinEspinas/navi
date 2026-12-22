//! What the user chose about how the browser looks and behaves.
//!
//! Settings are kept in the profile. A setting missing from the saved file
//! takes its default, so a file written by an older version still loads.

use crate::archive::ArchiveAfter;
use crate::clearing::ClearOnQuit;
use crate::dns::SecureDns;
use crate::layouts::{self, Arranged, Material, OptionValue, OptionValues, WindowLayout};
use crate::links_from_apps::LinksFromApps;
use crate::mods::{Mods, Switched};
use crate::passwords::LoginOrigin;
use crate::reader::ReaderLook;
use crate::recent_tabs::CtrlTab;
use crate::sleep::SleepAfter;
use crate::translation::TranslationSettings;
use crate::web_panels::WebPanels;
use crate::{
    KeyChanges,
    address::{self, EngineEntry, SearchEngine},
    blocking::{Categories, Category, Region, SiteRule},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub use crate::layouts::{Frame, Side, Top};

/// What [`Settings::helpers_agent`] holds for the API key.
pub const HELPERS_WITH_KEY: &str = "api-key";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Settings {
    pub appearance: Appearance,
    /// The name of the theme of a mod the browser takes its colours from:
    /// none for its own. A theme no mod gives any more leaves the browser
    /// with its own colours, and is taken again if a mod gives it again.
    pub theme: Option<String>,
    /// Whether what is behind the window shows through its frame, blurred:
    /// as the window's layout asks until the user says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translucent: Option<bool>,
    /// How much of the theme's colour covers it then.
    pub tint: Tint,
    pub motion: Motion,
    /// How long an awake tab may go unseen before it is put to sleep.
    pub sleep_tabs_after: SleepAfter,
    /// Whether a video that plays goes into picture in picture when its tab
    /// is left, and comes back when it is gone back to.
    pub picture_in_picture_on_leave: bool,
    /// Where Ctrl+Tab goes: to the tab used before, or to the next one of
    /// the list.
    pub ctrl_tab: CtrlTab,
    /// How long a tab may go unseen before it is closed and kept in the
    /// archive. A new profile has a week; one from before there was an
    /// archive has never, so that no tab it kept goes without the user
    /// asking.
    #[serde(default = "ArchiveAfter::for_existing_profiles")]
    pub archive_tabs_after: ArchiveAfter,
    /// The bang of the engine a plain search goes to.
    search: String,
    /// The bang of the engine images are searched on, when it is not the
    /// one plain searches go to.
    #[serde(skip_serializing_if = "Option::is_none")]
    image_search: Option<String>,
    /// The engines the user added, in the order they added them. One that
    /// cannot be followed, as another version or a hand wrote it, is kept
    /// and left out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    engines: Vec<EngineEntry>,
    /// Whether that engine is asked what it suggests for what is typed in
    /// the command bar. It is then sent what is typed while it is typed,
    /// before the user chose to search for it: off unless they say so.
    pub search_suggestions: bool,
    /// The layout of the window, by its id: see [`crate::layouts`].
    #[serde(deserialize_with = "layout_id")]
    pub layout: String,
    /// The values the user gave the options of each layout, by its id.
    layout_options: BTreeMap<String, OptionValues>,
    /// Whether the address had a bar of its own at the top, as versions
    /// before the layouts were data kept it: the option `address_on_top`
    /// of a layout takes it until the user gives that one a value.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    address_on_top: bool,
    /// How wide the user made the sidebar, in pixels: its own width when
    /// they never did, or put it back.
    pub sidebar_width: Option<u16>,
    /// How wide the user made the chat beside the page, in pixels: its own
    /// width when they never did.
    pub chat_width: Option<u16>,
    /// The sites kept as panels beside the page, and how wide their
    /// column is.
    pub web_panels: WebPanels,
    /// Whether the browser starts with the tabs of the last time. The
    /// pinned ones come back either way.
    pub restore_tabs: bool,
    /// Where a link another program hands over opens, when no space claims
    /// it. A new profile has the small window; one from before there was a
    /// choice keeps the new tab it had.
    #[serde(default = "LinksFromApps::for_existing_profiles")]
    pub links_from_apps: LinksFromApps,
    /// Whether the blocker keeps anything out of pages.
    pub blocking: bool,
    /// What the blocker keeps out, where it is at work.
    blocked: BTreeSet<Category>,
    /// A language whose sites the blocker follows more lists for.
    pub blocking_region: Option<Region>,
    /// The sites the blocker leaves alone, as [`address::site_of`] names them.
    exempt_sites: BTreeSet<String>,
    /// What the blocker lets through on some sites, by site.
    let_through: BTreeMap<String, BTreeSet<Category>>,
    /// Whether a site is kept from its cookies while it is only a part of
    /// another site's page: a frame, an image, a script. Some sites need
    /// them there, to keep the user signed in to what they embed.
    pub block_third_party_cookies: bool,
    /// Whether a site of the internet that cannot be reached over HTTPS is
    /// kept from loading over HTTP, until the user goes on to it.
    pub keep_to_https: bool,
    /// Where the names of sites are looked up.
    pub secure_dns: SecureDns,
    /// Which languages sites are told the user reads, and spelling is
    /// checked in.
    pub languages: Languages,
    /// The mods that are turned off, by id.
    mods_off: BTreeSet<String>,
    /// The mods that are turned on, by id: those that wait to be asked
    /// for, as a view in the sidebar does, until the user turns them on.
    mods_on: BTreeSet<String>,
    /// What the user chose of each mod beyond its switch, by id: the
    /// values of its options.
    mods: BTreeMap<String, ModChoices>,
    /// Whether the browser looks for its new versions, fetches them and
    /// installs them as it starts.
    pub update_by_itself: bool,
    /// The schemes whose app links are opened without asking, in small
    /// letters: `zoommtg` for every `zoommtg:` link.
    #[serde(deserialize_with = "kept_schemes")]
    app_links_always_opened: BTreeSet<String>,
    /// Whether the browser offers to save a password the user signs in
    /// with, in their password manager.
    pub offer_saving_passwords: bool,
    /// Whether the service of known breaches is asked about the passwords
    /// kept on this device: see `passwords::health`.
    pub check_breached_passwords: bool,
    /// The sites the user said never to offer saving a password on, by
    /// origin.
    never_save_passwords: BTreeSet<LoginOrigin>,
    /// The password managers the user connected: none unless they do.
    pub password_managers: PasswordManagers,
    /// The user's own changes to which key runs which command.
    pub keys: KeyChanges,
    /// Whether AI tools (Claude Code, Claude Desktop, any MCP client) may
    /// control the browser through `navi mcp`: off unless the user says.
    pub ai_control: bool,
    /// The AI tools the user allowed to control the browser, by the name
    /// each gives itself: they are not asked again.
    ai_clients: BTreeSet<String>,
    /// How the user likes reader view set.
    pub reader: ReaderLook,
    /// Whether pages in other languages offer to be translated, and what the
    /// user said about each language on each site.
    pub translation: TranslationSettings,
    /// The coding agent a new chat runs, by its id (`claude-code`,
    /// `gemini`, `cursor`, `opencode`, `codex`): the first installed when
    /// none. A chat can be given another in its header, for itself alone.
    pub chat_agent: Option<String>,
    /// What the helpers ask, apart from the chat: an agent by its id, or
    /// [`HELPERS_WITH_KEY`] for the API key; when none, the first agent
    /// installed, or the key without one.
    pub helpers_agent: Option<String>,
    /// The model the helpers ask for, by the agent's id (or
    /// [`HELPERS_WITH_KEY`]), then the model's value: the quickest the
    /// agent offers when there is none.
    pub helpers_models: std::collections::BTreeMap<String, String>,
    /// Whether the chat uses the user's API key, kept by the system, even
    /// where Claude Code is installed. Without Claude Code it uses the key
    /// either way.
    pub chat_with_key: bool,
    /// What the user chose of each agent's options in the chat, such as
    /// its model and effort: by the agent's id, then the option's id, the
    /// value. Applied when the agent offers that value again.
    pub chat_options:
        std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
    /// How hard Claude thinks with the key: `low`, `medium` or `high`;
    /// medium when none.
    pub chat_effort: Option<String>,
    /// The model the chat asks for with the key, by id: the chat's own
    /// choice when none.
    pub chat_model: Option<String>,
    /// The prompts the user saved, offered when they type `/` in the chat.
    chat_prompts: Vec<SavedPrompt>,
    /// The small things Claude does for the user beside the chat, each off
    /// unless they turn it on.
    pub claude_helpers: ClaudeHelpers,
    /// Whether the browser offers to save an address the user sends in a
    /// form.
    pub offer_saving_addresses: bool,
    /// Whether the browser offers to save a card the user pays with.
    pub offer_saving_cards: bool,
    /// What is cleared each time the browser quits: nothing unless the
    /// user says.
    pub clear_on_quit: ClearOnQuit,
    /// The extensions the user pinned beside the button of the extensions,
    /// by id, in the order they were pinned.
    pinned_extensions: Vec<String>,
}

/// A message of the user's, saved to be sent again from the chat: its
/// name, and what it says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPrompt {
    pub name: String,
    pub text: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            theme: None,
            translucent: None,
            tint: Tint::default(),
            motion: Motion::default(),
            sleep_tabs_after: SleepAfter::default(),
            picture_in_picture_on_leave: false,
            ctrl_tab: CtrlTab::default(),
            archive_tabs_after: ArchiveAfter::default(),
            search: "ddg".to_string(),
            image_search: None,
            engines: Vec::new(),
            mods_off: BTreeSet::new(),
            mods_on: BTreeSet::new(),
            mods: BTreeMap::new(),
            search_suggestions: false,
            layout: layouts::DEFAULT.to_string(),
            layout_options: BTreeMap::new(),
            address_on_top: false,
            sidebar_width: None,
            chat_width: None,
            web_panels: WebPanels::default(),
            restore_tabs: true,
            links_from_apps: LinksFromApps::default(),
            blocking: true,
            blocked: BTreeSet::from([Category::Ads, Category::Trackers]),
            blocking_region: None,
            exempt_sites: BTreeSet::new(),
            let_through: BTreeMap::new(),
            block_third_party_cookies: true,
            keep_to_https: false,
            secure_dns: SecureDns::default(),
            languages: Languages::default(),
            update_by_itself: true,
            app_links_always_opened: BTreeSet::new(),
            offer_saving_passwords: true,
            check_breached_passwords: true,
            never_save_passwords: BTreeSet::new(),
            password_managers: PasswordManagers::default(),
            keys: KeyChanges::default(),
            ai_control: false,
            ai_clients: BTreeSet::new(),
            reader: ReaderLook::default(),
            translation: TranslationSettings::default(),
            chat_agent: None,
            helpers_agent: None,
            helpers_models: std::collections::BTreeMap::new(),
            chat_options: std::collections::BTreeMap::new(),
            chat_effort: None,
            chat_with_key: false,
            chat_model: None,
            chat_prompts: Vec::new(),
            claude_helpers: ClaudeHelpers::default(),
            offer_saving_addresses: true,
            offer_saving_cards: true,
            clear_on_quit: ClearOnQuit::default(),
            pinned_extensions: Vec::new(),
        }
    }
}

/// The small things Claude does beside the chat, through the chat's way to
/// it (the user's Claude Code, or their API key). Each sends something to
/// Anthropic, so each is off until the user turns it on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct ClaudeHelpers {
    /// A tab whose page has a long title is given a short name of it.
    pub tidy_tab_titles: bool,
    /// A download with a name that says nothing is offered a better one.
    pub name_downloads: bool,
    /// A peek can be summed up in three points.
    pub summarize_links: bool,
}

/// What the user chose of one mod beyond its switch.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModChoices {
    /// The values the user gave its options, by key. An option they left
    /// alone is not here: it follows the mod's default.
    pub options: serde_json::Map<String, serde_json::Value>,
}
/// The password managers the user connected. See [`crate::passwords`].
/// Nothing secret is kept here: the ids of what was chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct PasswordManagers {
    /// 1Password: the account and the vault new logins go to.
    #[serde(deserialize_with = "one_password_place")]
    pub one_password: Option<OnePasswordPlace>,
    /// Bitwarden: the user connected it. Its session is never kept.
    pub bitwarden: bool,
    /// Where the user saved a login last: offered first the next time.
    pub save_to: Option<crate::passwords::manager::ManagerId>,
}

/// Where the browser works in 1Password.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct OnePasswordPlace {
    /// The account's id, as `op account list` gives it.
    pub account: String,
    /// The id of the vault new logins are saved in.
    pub vault: String,
}

/// 1Password's place, as a file saved it. Older versions kept whether 1Password
/// was turned on, as `true` or `false`: that is read as nothing chosen.
fn one_password_place<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<OnePasswordPlace>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Saved {
        Place(OnePasswordPlace),
        Other(serde::de::IgnoredAny),
    }
    Ok(match Option::<Saved>::deserialize(deserializer)? {
        Some(Saved::Place(place)) => Some(place),
        Some(Saved::Other(_)) | None => None,
    })
}

impl Settings {
    /// Whether the window is translucent, in a layout that asks for
    /// `material`: the user's word goes over the layout's.
    pub fn is_translucent(&self, material: Option<Material>) -> bool {
        self.translucent.unwrap_or(material == Some(Material::Blur))
    }

    /// The values the user gave the options of `layout`. One they never
    /// set is missing, and takes its default.
    pub fn layout_values(&self, layout: &WindowLayout) -> OptionValues {
        let mut values = self
            .layout_options
            .get(layout.id())
            .cloned()
            .unwrap_or_default();
        // As an older version kept it.
        let key = "address_on_top";
        if self.address_on_top
            && !values.contains_key(key)
            && layout.options().iter().any(|option| option.key == key)
        {
            values.insert(key.to_string(), OptionValue::Switch(true));
        }
        values
    }

    /// The layout the user chose, among those `mods` give, as a window
    /// draws it.
    pub fn arranged(&self, mods: &Mods) -> Arranged {
        let layout = mods.layout(&self.layout);
        mods.arrange(layout.id(), &self.layout_values(&layout))
    }

    /// Gives the option `key` of `layout` the value `value`.
    pub fn set_layout_option(&mut self, layout: &WindowLayout, key: &str, value: OptionValue) {
        // What an older version kept is the user's now, for this layout.
        let mut values = self.layout_values(layout);
        values.insert(key.to_string(), value);
        self.layout_options.insert(layout.id().to_string(), values);
    }

    /// The bang of the engine a plain search goes to. The mods say which
    /// engines there are: one that is gone leaves the search to the first.
    /// The extensions pinned beside the button of the extensions, by id,
    /// in the order they were pinned.
    pub fn pinned_extensions(&self) -> &[String] {
        &self.pinned_extensions
    }

    /// Pins the extension of `id`, after those pinned before it, or unpins it.
    pub fn set_extension_pinned(&mut self, id: &str, pinned: bool) {
        self.pinned_extensions.retain(|other| other != id);
        if pinned {
            self.pinned_extensions.push(id.to_string());
        }
    }

    pub fn search(&self) -> &str {
        &self.search
    }

    pub fn set_search_engine(&mut self, engine: &SearchEngine) {
        self.search = engine.bang.clone();
    }

    /// The bang of the engine images are searched on, when the user chose
    /// one for them.
    pub fn image_search(&self) -> Option<&str> {
        self.image_search.as_deref()
    }

    pub fn set_image_search_engine(&mut self, engine: Option<&SearchEngine>) {
        self.image_search = engine.map(|engine| engine.bang.clone());
    }

    /// The engines the user added, as they were written.
    pub fn engine_entries(&self) -> &[EngineEntry] {
        &self.engines
    }

    /// The engines the user added that can be searched.
    pub fn engines_added(&self) -> impl Iterator<Item = SearchEngine> {
        self.engines
            .iter()
            .filter_map(|entry| match SearchEngine::of(entry) {
                Ok(engine) => Some(engine),
                Err(problem) => {
                    log::warn!("the engine {:?} is left out: {problem}", entry.name);
                    None
                }
            })
    }

    /// Adds an engine of the user's, or puts it in the place of the one
    /// whose bang is `instead`, which searches that went to that one follow.
    pub fn add_engine(&mut self, entry: EngineEntry, instead: Option<&str>) {
        let entry = EngineEntry {
            bang: entry.bang.trim().to_lowercase(),
            ..entry
        };
        let place = instead.and_then(|bang| self.engine_place(bang));
        match place {
            Some(place) => {
                let had = std::mem::replace(&mut self.engines[place], entry.clone()).bang;
                if self.search.eq_ignore_ascii_case(&had) {
                    self.search.clone_from(&entry.bang);
                }
                if self.image_search.as_deref() == Some(had.as_str()) {
                    self.image_search = entry.images.is_some().then_some(entry.bang);
                }
            }
            None => self.engines.push(entry),
        }
    }

    /// Takes away the engine of the user's with this bang. Searches that
    /// went to it go to the first engine there is, and images are asked
    /// about again.
    pub fn remove_engine(&mut self, bang: &str) {
        if let Some(place) = self.engine_place(bang) {
            self.engines.remove(place);
            self.image_search.take_if(|chosen| chosen == bang);
        }
    }

    fn engine_place(&self, bang: &str) -> Option<usize> {
        self.engines
            .iter()
            .position(|entry| entry.bang.eq_ignore_ascii_case(bang))
    }

    /// The AI tools the user allowed to control the browser, by name.
    pub fn ai_clients(&self) -> impl Iterator<Item = &str> {
        self.ai_clients.iter().map(String::as_str)
    }

    /// Whether the user allowed the AI tool named `name`.
    pub fn allows_ai_client(&self, name: &str) -> bool {
        self.ai_clients.contains(name)
    }

    /// Allows the AI tool named `name` from now on, or no longer.
    pub fn set_ai_client_allowed(&mut self, name: &str, allowed: bool) {
        if allowed {
            self.ai_clients.insert(name.to_string());
        } else {
            self.ai_clients.remove(name);
        }
    }

    /// The prompts the user saved for the chat, in the order they saved
    /// them.
    pub fn chat_prompts(&self) -> &[SavedPrompt] {
        &self.chat_prompts
    }

    /// Saves `text` as a prompt, named from its first words. A prompt that
    /// says the same is not saved twice. Gives the name it was saved under.
    pub fn save_chat_prompt(&mut self, text: &str) -> Option<String> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        if let Some(saved) = self.chat_prompts.iter().find(|saved| saved.text == text) {
            return Some(saved.name.clone());
        }
        let name = prompt_name(text);
        self.chat_prompts.push(SavedPrompt {
            name: name.clone(),
            text: text.to_string(),
        });
        Some(name)
    }

    /// Names the prompt at `at` anew. An empty name is not taken.
    pub fn rename_chat_prompt(&mut self, at: usize, name: &str) {
        let name = name.trim();
        if let Some(saved) = self.chat_prompts.get_mut(at)
            && !name.is_empty()
        {
            saved.name = name.chars().take(PROMPT_NAME_AT_MOST).collect();
        }
    }

    /// Removes the prompt at `at`.
    pub fn remove_chat_prompt(&mut self, at: usize) {
        if at < self.chat_prompts.len() {
            self.chat_prompts.remove(at);
        }
    }

    /// The mods the user turned on, and those they turned off.
    pub fn mods_switched(&self) -> Switched {
        Switched {
            on: self.mods_on.clone(),
            off: self.mods_off.clone(),
            options: self
                .mods
                .iter()
                .filter(|(_, choices)| !choices.options.is_empty())
                .map(|(id, choices)| (id.clone(), choices.options.clone()))
                .collect(),
        }
    }

    /// Gives the option `key` of the mod `id` this value, or takes back
    /// what the user gave it with `None`: it follows the mod's default.
    pub fn set_mod_option(&mut self, id: &str, key: &str, value: Option<serde_json::Value>) {
        match value {
            Some(value) => {
                self.mods
                    .entry(id.to_string())
                    .or_default()
                    .options
                    .insert(key.to_string(), value);
            }
            None => {
                if let Some(choices) = self.mods.get_mut(id) {
                    choices.options.remove(key);
                    if choices == &ModChoices::default() {
                        self.mods.remove(id);
                    }
                }
            }
        }
    }

    /// Turns the mod with this id on or off. It is as it comes until the
    /// user says otherwise: on, unless it waits to be asked for.
    pub fn set_mod_on(&mut self, id: &str, on: bool) {
        if on {
            self.mods_off.remove(id);
            self.mods_on.insert(id.to_string());
        } else {
            self.mods_on.remove(id);
            self.mods_off.insert(id.to_string());
        }
    }

    /// What the blocker keeps out where it is at work, whether or not it is
    /// turned on.
    pub fn blocked(&self) -> Categories {
        self.blocked.iter().copied().collect()
    }

    /// Has the blocker keep `category` out, or no longer.
    pub fn set_blocked(&mut self, category: Category, blocked: bool) {
        if blocked {
            self.blocked.insert(category);
        } else {
            self.blocked.remove(&category);
        }
    }

    /// What the blocker keeps out of the page at `url`, all the user's
    /// choices counted: nothing when it is off, or the site exempt.
    pub fn blocked_on(&self, url: &str) -> Categories {
        if !self.blocking {
            return Categories::NONE;
        }
        let site = address::site_of(url);
        if self.exempt_sites.contains(site) {
            return Categories::NONE;
        }
        let let_through = self.let_through.get(site);
        self.blocked
            .iter()
            .copied()
            .filter(|category| !let_through.is_some_and(|these| these.contains(category)))
            .collect()
    }

    /// Whether the user let `category` through on the site of `url`.
    pub fn lets_through(&self, url: &str, category: Category) -> bool {
        self.let_through
            .get(address::site_of(url))
            .is_some_and(|these| these.contains(&category))
    }

    /// Lets `category` through on the site of `url`, or no longer.
    pub fn set_let_through(&mut self, url: &str, category: Category, through: bool) {
        let site = address::site_of(url);
        if through {
            self.let_through
                .entry(site.to_string())
                .or_default()
                .insert(category);
        } else if let Some(these) = self.let_through.get_mut(site) {
            these.remove(&category);
            if these.is_empty() {
                self.let_through.remove(site);
            }
        }
    }

    /// The sites the user decided something for, in the order of the
    /// alphabet, each with what was decided.
    pub fn site_rules(&self) -> Vec<(&str, SiteRule)> {
        let exempt = self
            .exempt_sites
            .iter()
            .map(|site| (site.as_str(), SiteRule::Exempt));
        let let_through = self
            .let_through
            .iter()
            .filter(|(site, _)| !self.exempt_sites.contains(*site))
            .map(|(site, these)| {
                (
                    site.as_str(),
                    SiteRule::LetsThrough(these.iter().copied().collect()),
                )
            });
        let mut rules: Vec<_> = exempt.chain(let_through).collect();
        rules.sort_by_key(|(site, _)| *site);
        rules
    }

    /// Forgets what the user decided for `site`: the blocker is at work
    /// there as it is everywhere.
    pub fn forget_site(&mut self, site: &str) {
        self.exempt_sites.remove(site);
        self.let_through.remove(site);
    }

    /// Whether the blocker leaves the site of `url` alone.
    pub fn exempts(&self, url: &str) -> bool {
        self.exempt_sites.contains(address::site_of(url))
    }

    /// Has the blocker leave the site of `url` alone, or no longer.
    pub fn set_exempt(&mut self, url: &str, exempt: bool) {
        let site = address::site_of(url);
        if exempt {
            self.exempt_sites.insert(site.to_string());
        } else {
            self.exempt_sites.remove(site);
        }
    }

    /// Whether the app links of `scheme` are opened without asking. A
    /// scheme is the same in any case: `MailTo` is `mailto`.
    pub fn always_opens(&self, scheme: &str) -> bool {
        kept_scheme(scheme).is_some_and(|scheme| self.app_links_always_opened.contains(&scheme))
    }

    /// Has the app links of `scheme` opened without asking, or asked about
    /// again. A scheme whose links are never handed to the system is never
    /// kept.
    pub fn set_always_opens(&mut self, scheme: &str, always: bool) {
        let Some(scheme) = kept_scheme(scheme) else {
            return;
        };
        if always {
            self.app_links_always_opened.insert(scheme);
        } else {
            self.app_links_always_opened.remove(&scheme);
        }
    }

    /// The schemes whose app links are opened without asking, in the order
    /// of the alphabet.
    pub fn always_opened(&self) -> impl Iterator<Item = &str> {
        self.app_links_always_opened.iter().map(String::as_str)
    }

    /// Whether the user said never to offer saving a password on `origin`.
    pub fn never_saves_on(&self, origin: &LoginOrigin) -> bool {
        self.never_save_passwords.contains(origin)
    }

    /// Never offer saving a password on `origin` again, or offer it again.
    pub fn set_never_saves_on(&mut self, origin: &LoginOrigin, never: bool) {
        if never {
            self.never_save_passwords.insert(origin.clone());
        } else {
            self.never_save_passwords.remove(origin);
        }
    }

    /// The origins saving is never offered on, in order.
    pub fn never_saved_on(&self) -> impl Iterator<Item = &LoginOrigin> {
        self.never_save_passwords.iter()
    }
}

/// `scheme` as the settings keep it, in small letters. `None` for what is
/// not a scheme alone, and for a scheme whose links are never handed to the
/// system: see [`address::app_link_scheme`].
fn kept_scheme(scheme: &str) -> Option<String> {
    let scheme = scheme.to_ascii_lowercase();
    let link = format!("{scheme}:");
    (address::app_link_scheme(&link) == Some(scheme.as_str())).then_some(scheme)
}

/// The schemes of a saved file, as the settings keep them: one written in
/// capitals by hand is the same as in small letters, and one whose links
/// are never handed to the system is left out.
fn kept_schemes<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeSet<String>, D::Error> {
    let saved = Vec::<String>::deserialize(deserializer)?;
    Ok(saved
        .iter()
        .filter_map(|scheme| kept_scheme(scheme))
        .collect())
}

/// Whether the browser is light or dark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Appearance {
    /// As the system is.
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
        }
    }
}

/// The id of a layout in a saved file. Versions before the layouts were
/// data named the four they had alone: those are the shipped mod's.
fn layout_id<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let saved = String::deserialize(deserializer)?;
    Ok(match saved.as_str() {
        "sidebar-left" | "sidebar-right" | "tab-strip" | "compact" => format!("layouts/{saved}"),
        _ => saved,
    })
}

/// The longest name of a saved prompt, in characters.
const PROMPT_NAME_AT_MOST: usize = 40;
/// How many of its first words name a prompt saved.
const PROMPT_NAME_WORDS: usize = 5;

/// The name a prompt is saved under: its first words, on one line.
fn prompt_name(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let whole = words.join(" ");
    let mut name: String = words[..words.len().min(PROMPT_NAME_WORDS)]
        .join(" ")
        .chars()
        .take(PROMPT_NAME_AT_MOST)
        .collect();
    if name != whole {
        name = name.trim_end_matches(['.', ',', ':', ';', ' ']).to_string();
        name.push('…');
    }
    name
}

/// Which languages sites are told the user reads, and spelling is checked
/// in: see [`crate::languages`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Languages {
    /// The ones the user listed in their system.
    #[default]
    System,
    /// English, whatever the system says: sites learn nothing of the user
    /// from it, and answer in English.
    English,
}

impl Languages {
    pub const ALL: [Languages; 2] = [Languages::System, Languages::English];

    pub fn label(self) -> &'static str {
        match self {
            Languages::System => "Same as system",
            Languages::English => "English only",
        }
    }

    /// The languages this choice makes of those the system lists, the
    /// preferred first.
    pub fn of<Tag: AsRef<str>>(self, system: &[Tag]) -> crate::languages::Languages {
        match self {
            Languages::System => crate::languages::Languages::of_system(system),
            Languages::English => crate::languages::Languages::english(),
        }
    }
}

/// How much of the theme's colour covers what shows through a translucent
/// window. None goes without: text is to read over any wallpaper.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tint {
    /// The most of what is behind.
    Clear,
    #[default]
    Balanced,
    /// A hint of it.
    Subtle,
}

impl Tint {
    pub const ALL: [Tint; 3] = [Tint::Clear, Tint::Balanced, Tint::Subtle];

    pub fn label(self) -> &'static str {
        match self {
            Tint::Clear => "Clear",
            Tint::Balanced => "Balanced",
            Tint::Subtle => "Subtle",
        }
    }
}

/// How much the shell moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Motion {
    /// As the system asks.
    #[default]
    System,
    Full,
    /// Things fade but do not travel.
    Reduced,
}

impl Motion {
    pub const ALL: [Motion; 3] = [Motion::System, Motion::Full, Motion::Reduced];

    pub fn label(self) -> &'static str {
        match self {
            Motion::System => "System",
            Motion::Full => "Full",
            Motion::Reduced => "Reduced",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_languages_are_the_system_s_unless_the_user_says_english() {
        assert_eq!(Settings::default().languages, Languages::System);
        let settings: Settings =
            serde_json::from_str(r#"{ "languages": "english" }"#).expect("settings that load");
        assert_eq!(settings.languages, Languages::English);
        let system = ["fr-FR", "en-US"];
        assert_eq!(
            Languages::System.of(&system).told,
            ["fr-FR", "fr", "en-US", "en"]
        );
        assert_eq!(Languages::English.of(&system).told, ["en-US", "en"]);
    }

    #[test]
    fn prompts_are_saved_once_named_by_their_first_words() {
        let mut settings = Settings::default();
        assert_eq!(settings.save_chat_prompt("  "), None);
        assert_eq!(
            settings.save_chat_prompt("Summarize this page in three bullet points, please."),
            Some("Summarize this page in three…".to_string())
        );
        assert_eq!(
            settings.save_chat_prompt("Translate to French"),
            Some("Translate to French".to_string())
        );
        // The same text again is the prompt already saved.
        settings.save_chat_prompt("Translate to French");
        assert_eq!(settings.chat_prompts().len(), 2);
        settings.rename_chat_prompt(1, "  French ");
        settings.rename_chat_prompt(1, "");
        settings.rename_chat_prompt(9, "nothing");
        assert_eq!(settings.chat_prompts()[1].name, "French");
        settings.remove_chat_prompt(0);
        settings.remove_chat_prompt(5);
        assert_eq!(
            settings.chat_prompts(),
            &[SavedPrompt {
                name: "French".into(),
                text: "Translate to French".into()
            }]
        );
        // They are kept with the settings.
        let saved = serde_json::to_string(&settings).expect("JSON");
        let loaded: Settings = serde_json::from_str(&saved).expect("settings that load");
        assert_eq!(loaded.chat_prompts(), settings.chat_prompts());
    }

    #[test]
    fn extensions_are_pinned_in_the_order_they_were_pinned_once_each() {
        let mut settings = Settings::default();
        settings.set_extension_pinned("a", true);
        settings.set_extension_pinned("b", true);
        settings.set_extension_pinned("a", true);
        assert_eq!(settings.pinned_extensions(), ["b", "a"]);
        settings.set_extension_pinned("b", false);
        settings.set_extension_pinned("c", false);
        assert_eq!(settings.pinned_extensions(), ["a"]);
        // They are kept with the settings.
        let saved = serde_json::to_string(&settings).expect("JSON");
        let loaded: Settings = serde_json::from_str(&saved).expect("settings that load");
        assert_eq!(loaded.pinned_extensions(), ["a"]);
    }

    #[test]
    fn a_file_from_an_older_version_takes_defaults_for_what_it_lacks() {
        let settings: Settings =
            serde_json::from_str(r#"{ "appearance": "dark" }"#).expect("settings that load");
        assert_eq!(
            settings,
            Settings {
                appearance: Appearance::Dark,
                // A profile from before the archive keeps its tabs.
                archive_tabs_after: ArchiveAfter::Never,
                // And its links keep coming to a new tab.
                links_from_apps: LinksFromApps::NewTab,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn a_new_profile_opens_links_from_apps_in_a_small_window_and_an_older_one_in_a_tab() {
        assert_eq!(
            Settings::default().links_from_apps,
            LinksFromApps::MiniWindow
        );
        let older: Settings = serde_json::from_str("{}").expect("settings that load");
        assert_eq!(older.links_from_apps, LinksFromApps::NewTab);
        let written = serde_json::to_string(&Settings::default()).expect("written");
        let read: Settings = serde_json::from_str(&written).expect("read");
        assert_eq!(read.links_from_apps, LinksFromApps::MiniWindow);
    }

    #[test]
    fn a_new_profile_archives_its_tabs_after_a_week_and_an_older_one_never() {
        assert_eq!(Settings::default().archive_tabs_after, ArchiveAfter::AWeek);
        let older: Settings = serde_json::from_str("{}").expect("settings that load");
        assert_eq!(older.archive_tabs_after, ArchiveAfter::Never);
        // Once saved, the choice is the user's whatever it is.
        let written = serde_json::to_string(&Settings::default()).expect("written");
        let read: Settings = serde_json::from_str(&written).expect("read");
        assert_eq!(read.archive_tabs_after, ArchiveAfter::AWeek);
    }

    #[test]
    fn ai_tools_are_off_and_none_allowed_until_the_user_says() {
        let mut settings = Settings::default();
        assert!(!settings.ai_control);
        assert!(!settings.allows_ai_client("claude-code"));
        settings.set_ai_client_allowed("claude-code", true);
        let saved = serde_json::to_string(&settings).expect("saved");
        assert!(saved.contains(r#""ai-clients":["claude-code"]"#), "{saved}");
        let loaded: Settings = serde_json::from_str(&saved).expect("loaded");
        assert!(loaded.allows_ai_client("claude-code"));
        settings.set_ai_client_allowed("claude-code", false);
        assert_eq!(settings.ai_clients().count(), 0);
    }

    /// The frame of the shipped layout `id` under `settings`.
    fn frame_of(settings: &Settings, id: &str) -> Frame {
        let settings = Settings {
            layout: id.to_string(),
            ..settings.clone()
        };
        settings.arranged(&Mods::shipped()).frame
    }

    #[test]
    fn a_layout_saved_by_an_older_version_is_the_shipped_one_of_that_name() {
        let settings: Settings =
            serde_json::from_str(r#"{ "layout": "sidebar-right", "address-on-top": true }"#)
                .expect("settings that load");
        assert_eq!(settings.layout, "layouts/sidebar-right");
        assert_eq!(
            frame_of(&settings, &settings.layout),
            Frame {
                sidebar: Some(Side::Right),
                top: Top::Address,
                autohide: false
            }
        );
        // Without a sidebar the address is at the top already.
        assert_eq!(
            frame_of(&settings, "layouts/tab-strip"),
            Frame {
                sidebar: None,
                top: Top::TabsOverAddress,
                autohide: false
            }
        );
        assert!(
            settings.block_third_party_cookies,
            "third-party cookies are refused unless the user says otherwise"
        );
        // A layout of a mod is named by its id, as saved.
        let settings: Settings =
            serde_json::from_str(r#"{ "layout": "mine/wide" }"#).expect("settings that load");
        assert_eq!(settings.layout, "mine/wide");
    }

    #[test]
    fn the_option_an_older_version_kept_is_the_user_s_once_they_change_one() {
        let mut settings: Settings =
            serde_json::from_str(r#"{ "address-on-top": true }"#).expect("settings that load");
        let mods = crate::mods::Mods::shipped();
        let layouts = mods.layouts();
        let left = layouts
            .iter()
            .find(|layout| layout.id() == "layouts/sidebar-left")
            .expect("a shipped layout");
        assert_eq!(
            settings.layout_values(left).get("address_on_top"),
            Some(&OptionValue::Switch(true))
        );
        settings.set_layout_option(left, "address_on_top", OptionValue::Switch(false));
        let saved = serde_json::to_string(&settings).expect("settings that save");
        let settings: Settings = serde_json::from_str(&saved).expect("settings that load");
        assert_eq!(
            settings.layout_values(left).get("address_on_top"),
            Some(&OptionValue::Switch(false))
        );
        assert_eq!(frame_of(&settings, "layouts/sidebar-left").top, Top::Bare);
    }

    #[test]
    fn what_is_typed_is_sent_to_no_engine_unless_the_user_says_so() {
        assert!(!Settings::default().search_suggestions);
        let settings: Settings =
            serde_json::from_str(r#"{ "search": "g" }"#).expect("settings that load");
        assert!(!settings.search_suggestions);
        let settings: Settings =
            serde_json::from_str(r#"{ "search-suggestions": true }"#).expect("settings that load");
        assert!(settings.search_suggestions);
    }

    #[test]
    fn the_window_is_as_its_layout_asks_until_the_user_says() {
        let (plain, blurred) = (None, Some(Material::Blur));
        let mut settings = Settings::default();
        assert!(!settings.is_translucent(plain), "off by default");
        assert!(!settings.is_translucent(Some(Material::Solid)));
        assert!(settings.is_translucent(blurred));
        settings.translucent = Some(true);
        assert!(settings.is_translucent(plain));
        assert!(settings.is_translucent(Some(Material::Solid)));
        settings.translucent = Some(false);
        assert!(!settings.is_translucent(blurred));
    }

    #[test]
    fn settings_come_back_as_they_were_saved() {
        let mut settings = Settings {
            translucent: Some(true),
            tint: Tint::Clear,
            motion: Motion::Reduced,
            layout: "layouts/sidebar-right".into(),
            sidebar_width: Some(300),
            restore_tabs: false,
            block_third_party_cookies: false,
            search_suggestions: true,
            ..Settings::default()
        };
        settings.set_search_engine(crate::mods::Mods::shipped().search("w").chosen());
        let saved = serde_json::to_string(&settings).expect("settings that save");
        assert_eq!(
            serde_json::from_str::<Settings>(&saved).ok(),
            Some(settings)
        );
    }

    #[test]
    fn a_site_is_exempt_whatever_its_page() {
        let mut settings = Settings::default();
        assert!(
            settings.blocking,
            "ads are blocked unless the user says otherwise"
        );
        settings.set_exempt("https://www.example.com/shop?item=1", true);
        assert!(settings.exempts("https://example.com/"));
        assert!(!settings.exempts("https://other.example/"));
        assert_eq!(settings.site_rules(), [("example.com", SiteRule::Exempt)]);

        settings.set_exempt("https://example.com/about", false);
        assert!(!settings.exempts("https://example.com/"));
    }

    #[test]
    fn ads_and_trackers_are_kept_out_unless_the_user_says_otherwise() {
        let mut settings = Settings::default();
        let everywhere = settings.blocked_on("https://news.example/");
        assert_eq!(
            everywhere.iter().collect::<Vec<_>>(),
            [Category::Ads, Category::Trackers]
        );

        settings.set_blocked(Category::Annoyances, true);
        settings.set_blocked(Category::Ads, false);
        assert_eq!(
            settings
                .blocked_on("https://news.example/")
                .iter()
                .collect::<Vec<_>>(),
            [Category::Trackers, Category::Annoyances]
        );

        settings.blocking = false;
        assert!(settings.blocked_on("https://news.example/").is_empty());
        assert!(settings.blocked().contains(Category::Trackers));
    }

    #[test]
    fn a_category_is_let_through_on_one_site_only() {
        let mut settings = Settings::default();
        settings.set_let_through("https://www.shop.example/basket", Category::Trackers, true);
        assert!(settings.lets_through("https://shop.example/", Category::Trackers));
        assert_eq!(
            settings
                .blocked_on("https://shop.example/pay")
                .iter()
                .collect::<Vec<_>>(),
            [Category::Ads]
        );
        assert!(
            settings
                .blocked_on("https://news.example/")
                .contains(Category::Trackers)
        );
        assert_eq!(
            settings.site_rules(),
            [(
                "shop.example",
                SiteRule::LetsThrough([Category::Trackers].into_iter().collect())
            )]
        );

        settings.set_let_through("https://shop.example/", Category::Trackers, false);
        assert!(settings.site_rules().is_empty());
    }

    #[test]
    fn what_was_decided_for_a_site_is_forgotten_together() {
        let mut settings = Settings::default();
        settings.set_exempt("https://shop.example/", true);
        settings.set_let_through("https://shop.example/", Category::Ads, true);
        assert_eq!(settings.site_rules(), [("shop.example", SiteRule::Exempt)]);

        settings.forget_site("shop.example");
        assert!(settings.site_rules().is_empty());
        assert!(
            settings
                .blocked_on("https://shop.example/")
                .contains(Category::Ads)
        );
    }

    #[test]
    fn every_app_link_is_asked_about_until_the_user_says_otherwise() {
        let settings: Settings =
            serde_json::from_str(r#"{ "appearance": "dark" }"#).expect("settings that load");
        assert!(!settings.always_opens("mailto"));
        assert_eq!(settings.always_opened().count(), 0);
    }

    #[test]
    fn the_links_of_a_scheme_are_opened_without_asking_in_any_case() {
        let mut settings = Settings::default();
        settings.set_always_opens("ZoomMtg", true);
        assert!(settings.always_opens("zoommtg"));
        assert!(settings.always_opens("ZOOMMTG"));
        assert!(!settings.always_opens("mailto"));
        settings.set_always_opens("calculator", true);
        assert_eq!(
            settings.always_opened().collect::<Vec<_>>(),
            ["calculator", "zoommtg"]
        );

        let saved = serde_json::to_string(&settings).expect("settings that save");
        let loaded: Settings = serde_json::from_str(&saved).expect("settings that load");
        assert!(loaded.always_opens("zoommtg"));

        settings.set_always_opens("zoomMTG", false);
        assert!(!settings.always_opens("zoommtg"));
        assert_eq!(settings.always_opened().collect::<Vec<_>>(), ["calculator"]);
    }

    #[test]
    fn what_is_never_handed_to_the_system_is_never_opened_without_asking() {
        let mut settings = Settings::default();
        for scheme in ["javascript", "ms-msdt", "https", "c", "", "mailto:x", "a b"] {
            settings.set_always_opens(scheme, true);
            assert!(!settings.always_opens(scheme), "{scheme:?}");
        }
        assert_eq!(settings.always_opened().count(), 0);
        // Not from a file edited by hand either, where capitals are the
        // same as small letters.
        let settings: Settings = serde_json::from_str(
            r#"{ "app-links-always-opened": ["Calculator", "search-ms", "file", ""] }"#,
        )
        .expect("settings that load");
        assert_eq!(settings.always_opened().collect::<Vec<_>>(), ["calculator"]);
    }

    #[test]
    fn password_managers_keep_ids_alone_and_older_files_still_load() {
        let older: Settings = serde_json::from_str(
            r#"{ "password-managers": { "bitwarden": true, "one-password": true } }"#,
        )
        .expect("settings that load");
        assert_eq!(
            older.password_managers,
            PasswordManagers {
                one_password: None,
                bitwarden: true,
                save_to: None,
            }
        );
        // Where the user saved last is kept by its name.
        let mut saving = Settings::default();
        saving.password_managers.save_to = Some(crate::passwords::manager::ManagerId::Local);
        let written = serde_json::to_string(&saving).expect("settings that write");
        assert!(written.contains(r#""save-to":"local""#), "{written}");
        let read: Settings = serde_json::from_str(&written).expect("settings that load");
        assert_eq!(read.password_managers, saving.password_managers);
        let mut settings = Settings::default();
        settings.password_managers.one_password = Some(OnePasswordPlace {
            account: "ACCOUNT1".into(),
            vault: "v1".into(),
        });
        let origin = LoginOrigin::of("https://bank.example/login").expect("origin");
        settings.set_never_saves_on(&origin, true);
        let saved = serde_json::to_string(&settings).expect("settings that save");
        assert!(saved.contains(r#""one-password":{"account":"ACCOUNT1","vault":"v1"}"#));
        assert!(saved.contains(r#""never-save-passwords":["https://bank.example"]"#));
        let loaded: Settings = serde_json::from_str(&saved).expect("settings that load");
        assert_eq!(loaded, settings);
        assert!(loaded.never_saves_on(&origin));
        settings.set_never_saves_on(&origin, false);
        assert_eq!(settings.never_saved_on().count(), 0);
    }

    #[test]
    fn a_plain_search_goes_to_duckduckgo_until_the_user_chooses() {
        let search = crate::mods::Mods::shipped().search(Settings::default().search());
        assert_eq!(search.chosen().name, "DuckDuckGo");
    }

    #[test]
    fn a_mod_is_as_it_comes_until_the_user_turns_it_on_or_off() {
        let mut settings = Settings::default();
        assert_eq!(settings.mods_switched(), Switched::default());
        settings.set_mod_on("clean-links", false);
        settings.set_mod_on("clean-links", false);
        settings.set_mod_on("focus-timer", true);
        let saved = serde_json::to_string(&settings).expect("settings that save");
        let loaded: Settings = serde_json::from_str(&saved).expect("settings that load");
        let switched = loaded.mods_switched();
        assert!(switched.off.contains("clean-links") && !switched.on.contains("clean-links"));
        assert!(switched.on.contains("focus-timer"));
        settings.set_mod_on("clean-links", true);
        assert!(settings.mods_switched().off.is_empty());
        // A settings file of before the mods were turned on still loads.
        let before: Settings =
            serde_json::from_str(r#"{ "mods-off": ["kagi"] }"#).expect("settings that load");
        assert_eq!(before.mods_switched(), Switched::off(["kagi"]));
    }

    #[test]
    fn the_options_of_a_mod_are_kept_under_its_id() {
        let mut settings = Settings::default();
        settings.set_mod_option("focus-timer", "warnAt", Some(serde_json::json!(40)));
        let saved = serde_json::to_value(&settings).expect("settings that save");
        assert_eq!(
            saved["mods"],
            serde_json::json!({ "focus-timer": { "options": { "warnAt": 40 } } })
        );
        let loaded: Settings = serde_json::from_value(saved).expect("settings that load");
        assert_eq!(loaded.mods_switched().options["focus-timer"]["warnAt"], 40);
        // Taken back, the option follows the default, and nothing is left.
        settings.set_mod_option("focus-timer", "warnAt", None);
        assert!(settings.mods_switched().options.is_empty());
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn an_engine_of_the_user_is_kept_changed_and_taken_away() {
        let entry = |name: &str, bang: &str| EngineEntry {
            name: name.into(),
            bang: bang.into(),
            url: "https://kagi.com/search?q=%s".into(),
            suggestions: None,
            images: None,
        };
        let mut settings = Settings::default();
        settings.add_engine(entry("Kagi", "K"), None);
        settings.search = "k".into();
        // Given another bang, it stays the one searched.
        settings.add_engine(entry("Kagi", "kagi"), Some("k"));
        assert_eq!(settings.search(), "kagi");
        assert_eq!(settings.engine_entries().len(), 1);
        let written = serde_json::to_string(&settings).expect("settings that write");
        let read: Settings = serde_json::from_str(&written).expect("settings that load");
        assert_eq!(read, settings);
        settings.remove_engine("kagi");
        assert!(settings.engine_entries().is_empty());
        // One that cannot be followed is left out.
        settings.add_engine(
            EngineEntry {
                url: "ftp://nowhere".into(),
                ..entry("Broken", "x")
            },
            None,
        );
        assert_eq!(settings.engines_added().count(), 0);
        assert_eq!(settings.engine_entries().len(), 1);
    }
}
