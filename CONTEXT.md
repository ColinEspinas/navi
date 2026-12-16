# Browser

A desktop web browser with a minimal interface, driven from the keyboard, that its user can extend and reshape with mods.

## Language

### The window

**Shell**:
The browser's own interface: everything in the window that is not a page.
_Avoid_: chrome, UI, frontend

**Sidebar**:
The column of the shell that shows where the user is and lists their tabs.
_Avoid_: tab strip, tab bar, panel

**Rail**:
The sidebar folded to a narrow column of icons.
_Avoid_: collapsed sidebar, mini sidebar

**Layout**:
How the window is arranged: which side of the page the sidebar stands on.
_Avoid_: arrangement, position, side

**Command bar**:
The single field, shown over the page, through which the user goes anywhere: an address, a search, an open tab, a page visited before. A command named in it can be run from it too.
_Avoid_: omnibox, address bar, URL bar

**Command palette**:
The command bar opened to run a command: it lists the commands instead of places to go.
_Avoid_: launcher, action menu

**Page area**:
The part of the window where the active tab's page shows.
_Avoid_: content area, viewport, webview

### Tabs and pages

**Tab**:
A place the user keeps open: an address, a title and a position in the list. A tab exists whether or not its page is loaded.
_Avoid_: window, document

**Page**:
A loaded web document, held by the engine. A page belongs to exactly one tab; a tab has at most one page.
_Avoid_: webview, browser, web contents, view

**Awake tab**:
A tab the user has been to since the browser started: its page is loaded, or its built-in page is ready to show.

**Asleep tab**:
A tab not yet awake: it keeps its address and title and costs nothing until the user activates it.
_Avoid_: discarded tab, suspended tab, unloaded tab

**Active tab**:
The one tab whose page is shown. There is none when no tab is open.
_Avoid_: current tab, selected tab, focused tab

**Built-in page**:
A page the shell draws itself instead of the engine: the new tab page, the settings, the history page. A tab can be on one as on any address.
_Avoid_: internal page, about page, special page

**New tab page**:
The built-in page a tab starts on, before it has gone anywhere. It is also what the window shows when no tab is open.
_Avoid_: start page, home page, blank page

**Session**:
The user's tabs, their order, and which one is active. It is restored when the browser starts again.
_Avoid_: window state, workspace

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
A chord of the keymap. A page never receives it: the shell takes it first.

**Destination**:
Where typed text leads: an address to open, or a search for the text.

**Bang**:
A short prefix such as `!w` that sends a search to a particular search engine. The browser resolves it itself, without asking a search engine to.
_Avoid_: keyword search, shortcut

**Suggestion**:
One row the command bar offers for the text typed: go to its destination, switch to an open tab, return to a page visited before, or run a command.
_Avoid_: completion, result, autocomplete

**History**:
The pages the user visited, kept on their machine to make suggestions and to be found again.

**History page**:
The built-in page that lists the history, the last visit first, and where it is searched or cleared.
_Avoid_: history view, history list, recents

**Period**:
A stretch of days counted back from today, by which the history page narrows what it lists: today, yesterday, earlier this week.
_Avoid_: range, time filter

### Keeping things out

**Blocker**:
What keeps ads and trackers out of pages: it refuses the requests a page makes that the filter lists name.
_Avoid_: ad blocker, shield, content blocker

**Filter list**:
A published list of rules that name ads and trackers, such as EasyList. The blocker follows the lists the browser fetches and keeps in the profile.
_Avoid_: blocklist, rules, subscription

**Exempt site**:
A site the user told the blocker to leave alone: nothing is refused on its pages.
_Avoid_: allowlisted site, whitelisted site, trusted site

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

**Site mod**:
A mod that changes how a particular site looks or behaves.
_Avoid_: userscript, userstyle, boost
