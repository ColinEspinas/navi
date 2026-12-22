# Browser

A desktop web browser with a minimal interface, driven from the keyboard, that its user can extend and reshape with mods.

## Language

### The window

**Shell**:
The browser's own interface: everything in the window that is not a page.
_Avoid_: chrome, UI, frontend

**Window**:
A window of the browser that shows the spaces, one at a time, any of them. The spaces, their **Pinned tabs** and the **Favorites** are the same in every window; its other tabs are its own, opened in it or brought to it. A **Page** is in one window at a time: going to a pinned tab or a favorite another window shows brings it, with its page, to this one. A tab goes to another window from its menu, or dragged there; dragged out of every window, it opens in a new one. Closed while another window stays open, a window goes, whole, among what was closed: its own tabs, the space it showed, its splits and its place on the screen. `Ctrl+Shift+T`, the command bar or the history page's "Recently closed" bring it back as it was. The windows open when the browser quits open again at the next start, each where it was.
_Avoid_: main window, normal window, browser window, frame

**Private window**:
Another window of the same browser, opened by the user, in which every tab is a **Private tab**. Nothing of it is kept, and it closes with its last tab. The browser quits when its last window closes, whichever it is.
_Avoid_: incognito window, private mode, private browsing

**Mini window**:
A small window on one page, with a bar instead of the **Sidebar**: where a link another program hands over opens, unless the settings say a new tab or a **Space** claims its site. Its page can be opened in the **Window** last in front, as a tab of the space shown there; otherwise it goes when the window closes. Nothing of it is kept.
_Avoid_: Little Arc, popup, quick look

**Web panel**:
A site the user keeps at hand in a column beside the page, whatever **Tab** is in view: opened from its icon, in a strip of them on the right of the page. Its page is no tab's, and the **Session** knows nothing of it; the list of panels is kept in the profile.
_Avoid_: side panel, sidebar app, web app

**Installed app**:
A site the user installed to use as a program of its own: it has a shortcut in the system's list of programs, and opens in an app window, a **Mini window** of a kind with the app's icon and its own bar, kept apart by the taskbar. Its scope (its manifest's, or its site's origin) is what stays in the window; links the user follows to other sites open in the **Window** last in front. It shares the profile's sign-ins unless it was given its own. The list of apps is kept in the profile, apart from the **Session**.
_Avoid_: PWA, web app, site app

**Sidebar**:
The column of the shell that lists the tabs of the **Space** shown and, unless the layout puts it at the top, shows where they are. At its foot, the marks of the spaces.
_Avoid_: tab bar, panel, drawer

**Rail**:
The sidebar folded to a narrow column of icons. Of the marks of the spaces, it keeps the one of the space shown.
_Avoid_: collapsed sidebar, mini sidebar

**Hidden sidebar**:
The sidebar kept out of the way, as the layout may have it: the page has its room, and the sidebar slides in over the page while the pointer is at its edge of the window, or over it. A layout without a sidebar may hide the **Top bar** the same way.
_Avoid_: compact mode (the name of a layout), auto-hide, collapsed sidebar

**Layout**:
How the window is arranged: whether the tabs are listed in a sidebar, on which side of the page, or run along the top of the window, and where the address field is.
_Avoid_: arrangement, position, mode

**Tab strip**:
The tabs as a row along the top of the window, in the layouts that have no sidebar.
_Avoid_: tab bar, tabs row

**Top bar**:
What runs along the top of the window: the window's own buttons, and with them what the layout puts there of the address field and the tab strip.
_Avoid_: title bar, toolbar, header

**Address field**:
The pill that shows where the user is. Pressing it opens the command bar on that address: nothing is typed in the field itself. It is in the sidebar or in the top bar, as the layout has it.
_Avoid_: address bar, URL bar, omnibox

**Command bar**:
The single field, shown over the page, through which the user goes anywhere: an address, a search, an open tab, a page visited before. A command named in it can be run from it too.
_Avoid_: omnibox, address bar, URL bar

**Command palette**:
The command bar opened to run a command: it lists the commands instead of places to go.
_Avoid_: launcher, action menu

**Page area**:
The part of the window where the active tab's page shows, with those of the other tabs of its **Split** beside it.
_Avoid_: content area, viewport, webview

### Tabs and pages

**Tab**:
A place the user keeps open: an address, a title and a position in the list. A tab exists whether or not its page is loaded. The user may give it a **Tab name** of their own.
_Avoid_: window, document

**Tab name**:
A name the user gave a **Tab**, listed in place of its page's title until they take it back. It stays with the tab as it goes elsewhere, sleeps, is pinned or closed and reopened, and the **Session** keeps it.
_Avoid_: custom title, alias, label

**Page**:
A loaded web document, held by the engine. A page belongs to exactly one tab, or to one **Peek**; a tab has at most one page.
_Avoid_: webview, browser, web contents, view

**Awake tab**:
A tab the user has been to since the browser started: its page is loaded, or its built-in page is ready to show.

**Asleep tab**:
A tab not awake: not yet been to since the browser started, or put back to sleep, by the user or after going unseen for as long as the settings allow. It keeps its address and title and costs nothing until the user activates it.
_Avoid_: discarded tab, suspended tab, unloaded tab

**Active tab**:
The one tab the user is on: its page is shown, and in a **Split** it is the **Focused side**, the one the keys, the address field and the commands are about. There is none when no tab is open, nor when the browser started with its pinned tabs alone and the user has not gone to one yet.
_Avoid_: current tab, selected tab, focused tab

**Tab selection**:
The tabs of the **Space** shown that the user picked together in the **Sidebar** or the **Tab strip**, with `Ctrl` or `Shift` and a click, to act on at once: a tab's menu, a key's command about one tab and a drag of one of them are about all of them. It is the window's, not kept, and starts with the **Active tab**; the active tab alone is none. It is not the active tab, which stays one.
_Avoid_: multi-select, selected tabs (for the active one), highlighted tabs

**Private tab**:
A tab that leaves nothing behind: its visits are not in the **History**, the **Session** does not keep it, and what sites store for it is kept apart from the other tabs' and gone when the last private tab closes. What it opens is private too. It is never a **Pinned tab**.
_Avoid_: incognito tab, guest

**Peek**:
A page shown in a card over the page of the active tab, which stays in view around it, dimmed. A link is opened in one to be looked at without leaving the tab. A peek is closed, or kept: kept, it becomes a tab next to the one it was over. A tab has one peek at a time. A peek is not a tab: it is not in the list, and the **Session** does not keep it. Over a **Private tab** it is private too.
_Avoid_: preview, popup, modal, overlay, little window

**Split**:
Two to four tabs of one space shown together in the page area, in a row, a column, or four in a grid of two rows of two, each in its share of it, with dividers between them that resize them. Going to any of them shows them all; going to another tab leaves the split as it is. Its tabs stay next to each other in the list, and are all pinned or none. A tab joins it at an edge of the page area; one that leaves it, closed, put to sleep or moved to another space, leaves the others together while they are two or more. The **Session** keeps it, unless one of its tabs is private.
_Avoid_: split screen, tiling, tab group

**Focused side**:
The tab of a **Split** the user is on: the **Active tab**, ringed in the page area. Pressing in another side makes that one the focused side. A **Peek** opens over it.
_Avoid_: active pane, current side

**Pinned tab**:
A tab the user chose to keep at hand, with a **Pinned address** to come back to. Each space has its own. The pinned tabs come before the others in the list, in **Folders** or not, and come back each time the browser starts, whether or not the rest of the session does. One that is not open costs nothing: it is asleep until it is gone to. Closing it does not take it away: it goes back to its pinned address, asleep, where it is. Pinned tabs in folders are what other browsers call bookmarks.
_Avoid_: favourite, bookmark, sticky tab

**Favorite**:
A tab of no **Space**, shown as a site icon in a grid above the **Pinned tabs**, the same in every space and every **Window**. Going to another space leaves it open as it was: it is the **Active tab** of whichever space it was gone to from. Like a pinned tab it has a **Pinned address** and goes back to it, asleep, when it is closed. A **Private tab** is never one. The **Session** keeps them apart from the spaces.
_Avoid_: essential, pinned tab (it is not one), bookmark, shortcut

**Archive**:
The tabs that were closed, by the user or by the browser because they went unseen for the time the settings say, kept for 30 days and 500 tabs at most to be restored into their space. **Pinned tabs**, **Favorites**, private tabs and the active tab of a space are never closed for it. It is not the **History**: it keeps tabs, not every page visited, and clearing the history empties it too.
_Avoid_: recently closed, trash, tab graveyard

**Pinned address**:
The address a **Pinned tab** was pinned on, which it goes back to when it is closed. The tab can go elsewhere meanwhile; the user can then take it back, or make where it is its pinned address.
_Avoid_: saved URL, home address

**Unread count**:
How much waits unread in the page of a **Pinned tab** or a **Favorite**, as the page's title tells it ("(3) Inbox"), or only that something new waits: shown at the end of its row or on its tile, and taken out of the title shown there. Asleep, a tab keeps the count its page told last.
_Avoid_: badge, notification count, unread badge

**Folder**:
A named group of a space's **Pinned tabs**, among them in their order, which can hold other folders. It is open or closed, and stays as the user left it: a closed folder hides its tabs from the lists, but the one in view. Deleting a folder closes the tabs it holds. A folder holds only pinned tabs; the other tabs are in **Groups**.
_Avoid_: bookmark folder, tab group, collection

**Group**:
A named group of a space's tabs that are not pinned, among them in their order: the **Folder** of those tabs, drawn and opened, closed and renamed as a folder is. It holds tabs only, never another group, and is never empty: it goes with its last tab, and stays while one is left. Its tabs are tabs like the others, archived and closed as they are; closing the group closes them, each to be reopened. Pinning a group, from its menu or by letting it go among the **Pinned tabs**, makes it a folder, with its name; unpinning a folder that holds tabs makes it a group.
_Avoid_: tab group (in code and docs), stack, cluster

**Live folder**:
A folder of a space that fills itself from a site's feed (RSS, Atom or JSON Feed): it lists the newest **Feed items** of the feed, fetched again every so often, over the **Pinned tabs**. It holds no tab, and is not among the pinned tabs' **Folders**: opening an item opens a tab of the space. A private window has none.
_Avoid_: RSS folder, smart folder, subscription

**Feed item**:
A post a **Live folder** lists, read from its feed: a title, an address, a date, and whether the user read it. It is read once opened from the folder, or marked read with the others; what was read stays read when the feed is fetched again.
_Avoid_: article, entry (in the interface), story

**Import**:
Bringing what another browser on the computer keeps into this one: its spaces and pinned tabs, its **Favorites**, its bookmarks as **Folders** of pinned tabs in a space, and its **History**. Never its passwords or cookies. What is brought is added; nothing is replaced.
_Avoid_: migration, sync

**Muted tab**:
A tab whose sound the user turned off: its page plays on and is not heard, from page to page and as it sleeps and wakes, until the user turns it back on. It is marked in the list whether its page sounds or not.
_Avoid_: silenced tab, quiet tab

**Media row**:
The row at the foot of the **Sidebar** that shows what plays in a tab out of view, with buttons to play or pause it and to mute the tab. It is for the tab where something last began to play.
_Avoid_: mini player, now playing, media controls

**Picture in picture**:
A video of a page shown in a small window of its own, over the other windows, while the page goes on behind. A page asks for it, or the user does with the command; with the setting on, a video that plays goes there when its tab is left.
_Avoid_: PiP window, floating video, popout

**Reader view**:
A page's article shown alone over the page, set for reading: its title, author, text and pictures, in the font, size, width and colours the user chose, which hold for every page. It is offered for a page that has an article. The address and the history stay the page's; leaving the page leaves it.
_Avoid_: reader mode, reading mode, distraction-free view

**Translation**:
A page's text put in the user's first language in place, on the computer, by the **Translator**, keeping the page's links and layout. It goes on as the page shows more of its text; showing the original ends it, and so does leaving the page. A page in a language the user does not read offers it in the address field.
_Avoid_: translate mode, machine translation

**Translator**:
A page of the browser's own, never shown, one for each window, that runs the translation engine with the **Language models** and answers what a page being translated gives it. It loads nothing from the network.
_Avoid_: translation worker, translation service

**Language model**:
What the engine needs to translate from one language into another: a few files Mozilla publishes for Firefox, downloaded once, the first time the user translates from that language, and kept in the **Profile** until deleted in the settings. Two languages neither of which is English take two, through English.
_Avoid_: language pack, dictionary, translation model

**Stopped page**:
A page that no longer works though its tab is open: something went wrong in it, it ran out of memory, or it was ended from outside the browser. It shows nothing until it loads again; the page area says what happened in its place.
_Avoid_: crashed tab, sad tab, dead page

**Failed page**:
A page that could not be loaded though its tab is open on its address: there was no connection, its site was not found, refused the connection, took too long to answer or could not be trusted, or the address is not one the browser goes to. It shows nothing until it loads; the page area says why in its place. A load that was given up, stopped or turned into a download, is not one.
_Avoid_: error page, unreachable page, net error

**Built-in page**:
A page the shell draws itself instead of the engine: the new tab page, the settings, the history page. A tab can be on one as on any address. Each section of the settings is at an address of its own (`about:settings/privacy`); an `about:` address that names no page shows "No such page", never the engine's blank page.
_Avoid_: internal page, about page, special page

**New tab page**:
The built-in page a tab starts on, before it has gone anywhere. It is also what the window shows when no tab is open.
_Avoid_: start page, home page, blank page

**Welcome**:
The **Built-in page** a new **Profile** opens on, once: a few short steps, each skippable, to **Import** from another browser, make this the default browser, and pick a **Layout** and a theme. It ends on a new tab. A command shows it again.
_Avoid_: onboarding, first-run wizard, setup assistant, tour

**What's new**:
The **Built-in page** that tells what each **Release** changed, the newest first, from the **Release notes**. The first start after an **Update** offers it in a **Notice**; it never opens by itself.
_Avoid_: changelog, release page, update tour

**Release notes**:
What a **Release** changed, written before it is published: for each change a title, one plain line, and a picture when there is one. They are a file of the repository, built into the browser.
_Avoid_: changelog, patch notes

**Session**:
The user's spaces and their tabs, and the windows that show them. What every window shares: the spaces, their pinned tabs and **Folders**, and the **Favorites**. What each **Window** has of its own: where it is on the screen, the space it shows, and in each space its own tabs, their order, and the tab active there. It is restored when the browser starts again.
_Avoid_: window state, workspace

**Saved session**:
Tabs the user saved under a name to open again later: those of the **Space** shown or of every space, each set under its space's name and mark. Opening one makes new spaces of it, or adds its tabs to the space shown; the saved session stays until deleted. **Pinned tabs**, **Favorites** and private tabs are never in one. It is not the **Session**, which the browser keeps by itself, nor the **Archive**.
_Avoid_: tab group, workspace, snapshot, collection

**Space**:
A set of tabs under a name and a mark: its pinned tabs, which every **Window** shows, and in each window the tabs of its own opened there, and the tab active there. A window shows one space at a time, and its lists show that space's tabs alone; a tab the user opens goes into it, in that window. Two windows may show the same space. Going to another space leaves the pages of the one left as they are. Deleting a space closes its tabs, in every window; the last space is kept. A **Private window** has no spaces: its tabs are one set.
_Avoid_: workspace, profile, tab group, container

**Space mark**:
What a space is known by at a glance: an icon chosen among a few, tinted with the colour the user gave the space if they gave it one. The marks of the spaces stand at the foot of the sidebar, and go from one space to another.
_Avoid_: space icon, emoji, avatar

**Separate space**:
A space whose tabs keep what sites store for them (cookies, site data, the cache) in a storage of their own, apart from every other space: a site can be signed in to there with another account. Its storage goes with the space, and with the switch that made it separate. Saved passwords, the history and site permissions are the same in every space. The other spaces share the profile's storage.
_Avoid_: container, profile, isolated space, sandboxed space

**Claimed site**:
A **Site** a space asks to have: a link of it that another program hands over, or a new tab sent to it, opens in that space. A site claims its subdomains too. One space claims a site at a time; links followed inside a page, and a **Private window**, are left where they are.
_Avoid_: route, rule, air traffic control, redirect

**Site**:
The host of an address, without a leading `www.`: what the user recognises a page by.
_Avoid_: domain, origin, hostname

### Getting around

**Command**:
Something the browser can be told to do, by name, whatever asks for it: a key, a button, later a mod.
_Avoid_: action, shortcut

**Chord**:
One key pressed with its modifiers, such as Ctrl+Shift+T.
_Avoid_: shortcut, hotkey, keybinding, accelerator

**Keymap**:
Which chord runs which command.
_Avoid_: keybindings, shortcuts

**Reserved chord**:
A chord of the keymap that a page never receives: the shell takes it first. Most chords of the keymap are reserved.

**Page-first chord**:
A chord of the keymap that pages use too, such as the one that finds: a page that has the keyboard receives it, and the shell takes it only when the page made nothing of it.
_Avoid_: fallback shortcut, soft shortcut

**Destination**:
Where typed text leads: an address to open, or a search for the text.

**Bang**:
A short prefix such as `!w` that sends a search to a particular search engine. The browser resolves it itself, without asking a search engine to.
_Avoid_: keyword search, shortcut

**Suggestion**:
One row the command bar offers for the text typed: go to its destination, switch to an open tab, reopen a tab or a **Window** that was closed, return to a page visited before, or run a command.
_Avoid_: completion, result, autocomplete

**Search suggestion**:
A suggestion that is a search the chosen search engine proposes for the text typed. Asking for them sends the engine what is typed before the user chose to search for it: it is done only for a user who turned it on, and never from a private tab.
_Avoid_: autocomplete, query completion, remote suggestion

**History**:
The pages the user visited, kept on their machine to make suggestions and to be found again.

**History page**:
The built-in page that lists the history, the last visit first, and where it is searched or cleared.
_Avoid_: history view, history list, recents

**Period**:
A stretch of days counted back from today, by which the history page narrows what it lists: today, yesterday, earlier this week.
_Avoid_: range, time filter

**Find bar**:
The bar that floats over a corner of the page while the user looks for a text in it: it holds the text and says how many times it was found.
_Avoid_: search bar, find box, find toolbar

**Notice**:
A few words told for a moment over a corner of the page about what was just done: the page's new zoom, that its address was copied, or that a download began or ended. When what was done closed the tab it is told over, it is told over what is in view in its place, a **Built-in page** among them. One with something to do about it has a button for it and one that closes it; one about the window, as that it was updated, is told over whatever is in view.
_Avoid_: toast, badge, snackbar

**Capture**:
A picture of a **Page**, of an area the user drew over it, of what of it is in view, or of all of it, shown in a card over the page's corner until it is saved, copied or put away. Only a saved one is kept, as a file listed with the downloads.
_Avoid_: screenshot, snapshot, screen grab

**Download**:
A file a **Page** gives to keep, from the moment it is asked for until it is saved, stopped by the user, or broken. It belongs to the page that asked for it, which outlives its **Tab** until the download has ended.
_Avoid_: transfer, save, fetch

### Keeping things out

**Blocker**:
What keeps ads, trackers and annoyances out of pages: it refuses the requests a page makes that the filter lists name, and hides the parts of a page they name.
_Avoid_: ad blocker, shield, content blocker

**Category**:
A kind of thing the blocker keeps out: ads, trackers, or annoyances (cookie notices, newsletter prompts, social buttons). The user chooses which categories are blocked, everywhere and on each site.
_Avoid_: type, level, mode

**Filter list**:
A published list of rules that name what belongs to one category, such as EasyList for ads. The blocker follows the lists of the blocked categories, which the browser fetches and keeps in the profile.
_Avoid_: blocklist, rules, subscription

**Refusal**:
One request the blocker did not let a page make: the category it was refused for, and the site it was going to.
_Avoid_: block, hit, blocked request

**Hidden part**:
A part of a page the blocker keeps from showing because the filter lists name it: the empty place of a refused ad, a notice the page carries itself. Nothing is refused for it: it stays in the page, which does not display it.
_Avoid_: cosmetic filter, element hiding, hidden element

**Exempt site**:
A site the user told the blocker to leave alone: nothing is refused on its pages.
_Avoid_: allowlisted site, whitelisted site, trusted site

**Let through**:
What a category is on a site where the user told the blocker not to refuse it, while it stays blocked elsewhere.
_Avoid_: allowed, unblocked, exception

**Tracking parameter**:
A name and a value in an address, after its `?`, that the page does not need in order to be shown and that say which click or which person arrives, such as `fbclid` or `utm_source`. The browser takes the ones it knows out of the address a tab is sent to from another site.
_Avoid_: tracker, query string, UTM, campaign parameter

**Third-party cookie**:
A cookie of a site that is only a part of the page of another site: a frame, an image, a script in it. With it, that site knows the user again in the pages of every site it is part of. They are refused unless the user says otherwise.
_Avoid_: cross-site cookie, tracking cookie

**Permission**:
Something a page may do only when the user allows it for its site: use the camera or the microphone, know where the user is, show notifications, read the clipboard, record the screen. The user is asked when a page wants one, and what they decide, allowed or refused, holds for the site until they have it forgotten.
_Avoid_: grant, consent, site setting, content setting

**Permission prompt**:
What asks the user, over a corner of the **Page** that wants a **Permission**, whether to allow it, refuse it, or put the answer off. It leaves the page usable, and goes with the page.
_Avoid_: permission dialog, permission popup, permission bubble

**Sign-in prompt**:
What asks the user for a name and a password, over a corner of the **Page**, when a server will not answer the page before they say who they are. It names who asks, has the keys when it comes, and goes with the page. What is given to it is kept nowhere.
_Avoid_: login dialog, auth dialog, credentials popup, password prompt

**Saved login**:
A name and a password the user had the browser keep for the origin of a **Page**: the scheme, host and port it saw, never what a page says it is. It is offered under the login fields of pages of that origin, and filled only when the user chooses it. Those kept for other hosts of the same **Site** are offered apart, and never filled by themselves. They are kept in the **Profile**, encrypted under a key the system keeps for the user's account.
_Avoid_: credential, password entry, autofill entry, vault item

**Password prompt**:
What offers, over a corner of the **Page** the user just signed in to, to save the password, or to update the one saved under the same name. The user may say never for that site. A **Private tab** never offers.
_Avoid_: save password bubble, password infobar

**Login list**:
The list of **Saved logins** the browser opens under the login field the user went into, to fill the form with the one they choose.
_Avoid_: autofill dropdown, suggestions popup

**Password source**:
Somewhere the logins offered on a page come from: the browser's own store of **Saved logins**, or a password manager the user turned on in the settings, read through its command-line tool. The user unlocks a manager themselves; the browser never knows its master password.
_Avoid_: password provider, vault, integration

**Saved address**:
A name, street, city, postal code and the rest of a postal address, with a phone and an email, the user had the browser keep to fill forms. Kept in the **Profile**, encrypted under a key of its own the system keeps for the user's account, as the **Saved cards** are.
_Avoid_: autofill profile, contact, address entry

**Saved card**:
The name on a payment card, its number and its expiry, the user had the browser keep to fill forms. Never its security code. Its number shows as the last four digits, and in full only once the system confirms it is the user.
_Avoid_: credit card entry, payment method, wallet

**Autofill list**:
The list of **Saved addresses** or **Saved cards** the browser opens under a field of a form that asks for one, to fill every field of that part of the form with the one the user chooses. Its last row opens their page.
_Avoid_: autofill dropdown, address suggestions, login list

**Autofill prompt**:
What offers, over a corner of the **Page** the user just sent a form from, to save the address or the card in it, or to update the one saved it adds to. The user may say never for that site. A **Private tab** never offers.
_Avoid_: save card bubble, password prompt

**Browsing data**:
What the browser keeps of where the user went, and what sites stored in it: the **History** and the **Archive**, cookies and site data, the cache, the list of downloads, the decisions about **Permissions**. Clearing it deletes what was ticked of it over a time range, in every space or in one.
_Avoid_: private data, cache, traces

**Forgetting a site**:
Deleting all the browser keeps of one **Site**, in every space: its **History**, its **Permissions** and settings, its cookies and site data. It is asked first, and cannot be undone.
_Avoid_: forget about this site, delete site, clear site

**Dialog**:
What a **Page** says to the user or asks them through the browser, waiting for the answer before anything else in it goes on: a notice to read, a question answered yes or no, a line of text to give, or whether to leave it while what was done in it may be lost.
_Avoid_: alert, popup, modal, message box

**Dialog prompt**:
What puts a **Dialog** to the user, over a corner of the **Page** that waits on it, under the name of the site that speaks. It has the keys when it comes, and goes with the page. It also puts the browser's own question about an **App link**.
_Avoid_: alert box, JavaScript dialog, popup

**App link**:
An address that is not a **Page**'s but another program's of the system, as the mail program's for `mailto:`. A page may follow one; it is handed to the system only once the user agreed in a **Dialog prompt**, and some never are. The user may agree once for every app link of one scheme, as every `zoommtg:` link, until they have it forgotten.
_Avoid_: external protocol, deep link, custom scheme, protocol handler

### What it runs on and keeps

**Engine**:
The part that loads, runs and draws web pages. The shell asks it for pages and is told what happens in them.
_Avoid_: backend, webview, renderer

**Profile**:
Everything the browser keeps for its user between two runs: the session, the history, the settings, the filter lists, and the engine's cookies and site data.
_Avoid_: user data, config

**Settings**:
What the user has chosen about how the browser looks and behaves. They are part of the profile, and the settings page is where they are changed.
_Avoid_: preferences, options, config

### Extending it

**Mod**:
A change to the browser made by its user or shared by someone else: to its looks, its layout, its keys or its behaviour.
_Avoid_: extension, plugin, add-on

**Shipped mod**:
A mod the browser comes with. It is part of the program: the user turns it off, or changes it in a copy of their own that stands in its place. One that shows itself, as a **Mod view** does, is off until the user turns it on.
_Avoid_: built-in mod, default mod, core mod, system mod

**View**:
A part of the shell a mod draws: its script says what the view shows, with parts the browser draws as its own (rows, text, buttons, switches), and what it does when they are used. A view reaches only what the browser lends it.
_Avoid_: widget, panel, component

**Mod view**:
The **View** a mod adds to the **Sidebar**, under the tabs. Each window runs its own, reading that window's tabs; the views of one mod share what it keeps. A layout without a sidebar shows none, nor does the **Rail**.
_Avoid_: sidebar widget, block, applet

**Site mod**:
A mod that changes how a particular site looks or behaves.
_Avoid_: userscript, userstyle, boost

**Chat**:
The conversation with Claude in a panel on the right of the **Page area**. It runs on the user's own Claude Code and acts in its window through the browser's tools. The page in view and the tabs named with `@` go with a message. A **Private window** has no chat.
_Avoid_: assistant, copilot, sidekick, AI panel

**Shared tab**:
A **Tab** whose page went with a message of the **Chat**: read as the tools read it, and listed under the message. Never a **Private tab**.
_Avoid_: context, attachment

**Restyle**:
A **Site mod** made without code, in the restyle panel over the page: the parts of the site the user hid, its colours, its font and size, and CSS of their own. The browser writes it into the user's mods folder at each change, as the mod `restyle-<site>`, which is listed, turned off and shared as any mod is. A part it hides is the user's choice, never a **Hidden part**, which is the blocker's.
_Avoid_: boost, theme, skin, user style

### Keeping it current

**Release**:
A version of the browser as it is published, with a package for each system and a manifest that says so, signed by Navi.
_Avoid_: build (a build is made from any change; a release is one that is published)

**Update**:
A release that is newer than the browser installed, taking its place. It is installed when the browser starts, never while it runs, and never touches the profile or the user's mods.
_Avoid_: upgrade, patch
