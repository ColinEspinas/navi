# Several windows: the plan

A working note, to be deleted once several windows are built: what was
decided is in [ADR 0005](adr/0005-several-windows-share-spaces-and-pinned-tabs.md)
and the words in [CONTEXT.md](../CONTEXT.md). This note maps the change onto
the code as it is at `342d533`, and orders the work.

## Where things stand

- `Browser` (`crates/app/src/browser.rs`) is what all windows share: the
  profile, the settings, the history, the archive, the keymap, the mods,
  the downloads, the icons, the apps, the saved sessions, the notes, the
  AI tools. It keeps `windows: Vec<OpenWindow>`, each a `WindowHandle<Shell>`
  and a `WindowKind`: `Main`, `Private`, `Mini`, `App(id)`.
  `Browser::main_window` finds the one `Main`; `open_window` refuses
  nothing, but nothing asks for a second `Main`.
- Each window is a `Shell` (`crates/app/src/shell.rs`), which owns a whole
  `Session` (`crates/core/src/session.rs`): every space, its pinned tabs,
  its folders, its live folders, its other tabs, its splits, the
  favorites, the space shown, the closed tabs. Only the main window's is
  saved (`Shell::save` → `Profile::save_session`, with its
  `WindowPlacement`), and only it loads `session.json`.
- Each `Shell` has its own `Pages` (`crates/app/src/pages.rs`), which makes
  the engine's pages for its session's tabs in its own `HostWindow`.
  `Shell::settle` is the one place the pages, the keyboard and the saved
  profile follow the session.
- A page already goes from one window to another: a mini window's "Open in
  space" (`shell/mini.rs`, `open_in_space` and `take_tab`) does
  `Session::take_out` in the mini window, `Pages::release`, and in the main
  window `Pages::adopt` (→ `Engine::move_page` → `Op::Move` in
  `crates/engine/src/backend.rs` → `platform::adopt`) and
  `Session::take_in`. On Windows `adopt` hides the page's window and
  `SetParent`s it to the other host (`crates/engine/src/win32.rs`); the page
  keeps its document, history and what was typed. On macOS the window it
  leaves drops its `NativeView` of the page's holder, and the one it goes
  to embeds the holder once it is in no view (`PageView::Held` until
  then).
  An app's window moves no page: "Open in browser" opens its address in a
  tab of the main window and leaves the app's page where it is
  (`open_app_page_in_browser` in `shell/installed_app.rs`).
- Tab ids are drawn from one `TabIds` for every window, so a tab keeps its
  id, and its `PageId`, from window to window.
- Events of a page reach the window that has it: `browser::window_of` asks
  each shell `has_page_of(tab)`, which follows `Pages` after a release and
  an adoption.
- Every window already takes links and files dragged onto it from the
  system (`crates/app/src/link_drop.rs`: an OLE `IDropTarget` on Windows,
  `registerForDraggedTypes` on macOS), and finds where they land from the
  lists of tabs it drew last (`keep_list`, `landing`).
- **Private windows exist already** (`WindowKind::Private`, "New private
  window", `Alt+Shift+N`): a `Session::private`, no spaces, nothing kept.
  This plan keeps them as they are and keeps them apart from the shared
  part.

## Who has what

### What the session holds

| What | Today | After |
| --- | --- | --- |
| The spaces: order, name, mark, colour, separate storage, claimed sites | each window's `Session` | shared |
| A space's pinned tabs: id, address, title, tab name, pinned address, when seen | each window's `Session` | shared |
| A space's folders (`outline`) and live folders, with their feed items and what was read | each window's `Session` | shared |
| A split of pinned tabs (it is a row of the shared list) | each window's `Session` | shared |
| The favorites, in their order | each window's `Session` | shared |
| The counters ids are drawn from (`last_space`, `last_folder`) | each window's `Session` | shared |
| The space shown | the window's | the window's |
| In each space, the tabs not pinned, their order, their splits | the window's | the window's |
| In each space, the active tab (a pinned tab, a favorite or one of its own) | the window's | the window's |
| What a tab is doing now: awake, loading, progress, back and forward, stopped, failed | the window's | the window's, and for a pinned tab or a favorite only in the window that holds its page |
| Peeks, closed tabs (`closed`, 25 kept), `left`, `in_view_last` | the window's | the window's |
| Where the window is on the screen | `Shell::placement`, main window only | every window's |

"Shared" means: held by `Browser` as what is in force, with a copy in each
window's `Session` (see the next part).

### What the shell and the browser hold

Already the browser's, and still: everything in `Browser` today. New in
`Browser`: the shared part and its revision; which window holds the page of
each pinned tab and favorite; the order the windows were last in front; the
closed windows (in place of `put_aside.closed_window`, one); what each open
window last gave of itself to be saved.

Still the window's, untouched: the command bar, the find bar, the built-in
pages' entities, the menus, the dialogs and cards, the sidebar's folding,
keys and drag state, `compact`, `switching` (the order of recent tabs, per
window as Ctrl+Tab is), the notice, the panels (blocking, site, downloads,
restyle), the chat, the notes panel, the web panels (their pages are the
window's, their list the profile's), the mod views, the translator page,
`hovering`, `frames`, `split_view`, `settings_scroll`.

The window's, and goes with a tab that moves to another window (today
`take_tab` carries only the page; a page moved from a mini window seldom
has any of this):

- `downloading` (the downloads begun in the tab), so closing the window it
  left does not stop them, and `Pages::downloading`/`outliving`;
- `asking` and `waiting` (a permission, a sign-in or a dialog the page waits
  on): the request ids move, and the window it goes to makes its prompt
  again; the prompt last shown is dropped;
- `patience`, `app_links` (what the page asked and how often);
- `reading` (whether its page has an article, and shows it in reader view);
- `translating` (its language, whether it is translated): the window it
  goes to opens its own translator and the page's script is answered from
  there;
- `media` (what plays in it, for the media row);
- `logins` and `forms` (what is offered over its page), `capturing`,
  `restyling` when open for it: closed rather than carried;
- in `Browser`, `private_pages` (by window) for a private tab.

Each of these modules gets a `let_go(tab) -> Option<…>` and a
`take_in(tab, …)`, gathered by the shell into one `Carried` per tab. They are
small and each is tested where it lives.

## The shared part and its copies

The decision (ADR 0005) is that each window keeps its `Session`, with all
its methods, and the shared part is a copy kept level. In
`browser_core`:

- `session/shared.rs`: `Shared`, the shared part as a value: the spaces
  with their pinned tabs (the kept fields of `Tab` only), outlines, live
  folders, splits of pinned tabs, the favorites, the counters. `PartialEq`.
- `Session::shared(&self) -> Shared`: what this window's copy says.
- `Session::follow(&mut self, shared: &Shared)`: makes the copy say what
  `shared` says, by tab id: pinned tabs and favorites added, removed,
  moved, renamed, re-addressed; spaces added, renamed, deleted; folders and
  live folders replaced. It never touches the window's own tabs, but for
  what a change of the shared part means for them: the tabs of a space
  deleted elsewhere are closed (told in `left`, as a delete here tells),
  and the window shows another space; a tab of its own that a pinned split
  claimed cannot be (splits are all pinned or none). It never touches what
  a tab it holds the page of is doing now. A pinned tab it does not hold
  is asleep in it.
- `Session::give_up(&mut self, tab) -> bool`: a pinned tab or favorite this
  window holds goes to sleep here, its peek closes, and if it was the
  active tab of its space the window goes to the tab of that space it was
  on before (the shell passes its `switching` order), or to none: the new
  tab page, as with no tab open. It is what `take_out` is for a tab of the
  window's own, which goes with the tab; a pinned tab stays in the list.
- `Session::take_in_at(&mut self, tab, space, position)`: `take_in` at a
  place, for a tab let go at a spot of a list; `take_in` stays for "Move to
  window", after the tabs of the space shown.

In `Browser`: `shared: Shared`, `revision: u64`, `holders: HashMap<TabId,
WindowId>`. In `Shell::settle`, before `Pages::sync`:

1. **Claim.** The pinned tabs and favorites the window's session wants
   awake that another window holds are claimed:
   `Browser::claim(window, tabs)` has each holder `give_up` the tab,
   `Pages::release` its page and settle, and hands the `Released` pages
   back for this window to `adopt`. On macOS, until pages move, the holder
   closes the page and this window opens it again.
2. **Publish.** If `self.session.shared() != browser.shared`, the window
   gives it to the browser (`Browser::publish`), which bumps the revision
   and, before returning, has every other window `follow` it and settle.
   Following never publishes: a window that just followed has the
   browser's value.
3. The rest of `settle` as today.

Single-threaded, every change goes through one window's `settle` before
the next input, an engine event or an AI tool's call is taken: two windows
never change the shared part at once. A change made to the copy and not
settled would stay in that window until its next settle; the tests of
`follow` and one test per kind of shared change guard against forgetting
one (below, step 2).

The pure rule of who holds what is in `browser_core::windows` (new):
`Holders`, with `claim(window, wanted) -> Vec<(TabId, WindowKey)>` and
`release_window(window)`, tested without a window. `WindowKey` is a plain
number the app maps to its `WindowId`.

Points this settles:

- Two windows on the same space each have their own active tab there. A
  pinned tab active in window A, gone to in window B, moves to B; A shows
  the tab of that space it was on before it.
- A pinned split shown in B moves all its pages to B.
- A favorite is the active tab of the space it was gone to from, in the
  window it was gone to in.
- Deleting a space asks first with the count of its tabs in every window,
  since they all close.
- Live folders are fetched by one window only, the one last in front
  (today each window fetches its own session's: `shell/live_folders.rs`).
  What it fetched reaches the others as a shared change.
- A private window has no shared part (`Session::private`): it neither
  publishes nor follows.
- A mini window and an app's window neither: today they hold a
  `Session::drawing_from` with one space; they keep it and are left out of
  `publish`.

## Saving and restoring

`session.json` keeps every open window. So that an older build reads it,
the window that was in front is written as today: its tabs and those of
the shared part together in `spaces`, `shown`, `favorites`, `window`. The
others are beside it, in a new field:

```json
{
  "spaces": [ … pinned tabs and the front window's own, as today … ],
  "shown": 0,
  "favorites": [ … ],
  "window": { "x": 0, "y": 0, "width": 1280, "height": 820 },
  "other_windows": [
    {
      "window": { … },
      "shown": 1,
      "spaces": [ { "tabs": [ … its own … ], "active": 2, "active_pinned": null,
                    "active_favorite": null, "splits": [ … ] } ]
    }
  ],
  "closed_windows": [ … the same, with "closed_at" … ]
}
```

A window's space refers to its active pinned tab by its position among the
pinned tabs saved (`active_pinned`), as `active_favorite` does today. An
older file has no `other_windows`: one window, as before.

In `browser_core::session`: `WindowSnapshot`, `SessionSnapshot::windows()`
(the front one and the others, each as a `Session` to restore from), and
`SessionSnapshot::of_windows(shared, windows)`. The order is the order the
windows were last in front, the front one first.

In the app, saving changes hands: a window cannot be read by the browser
while it is the one being updated, so each normal window gives the browser
its `WindowSnapshot` and placement when it settles with a change (where
`Shell::save` writes the session today), and `Browser` writes the file on
the debounce the shell has now (`schedule_save`). `Profile::save_session`
takes the shared part and the windows. As the browser quits
(`browser::quit` closes each window), each closing window gives its last
snapshot, and `Browser::ending` writes once, all of them as open. Closing
the last window is a quit.

At start, `browser::start` reads the file once and opens a window for each,
the front one last so it ends in front, each with
`window_placement::opening` at its own place (a display gone has it in the
middle of the main one). With the setting to reopen tabs off, only the
front window opens, with the pinned tabs and favorites (see the questions).
`Shell::new` for a `Normal` window gets its session from the browser
instead of loading the profile: `Session::restore_from(shared, own,
tab_ids)`. The welcome (`welcoming::greet`) is for the first window of a
new profile only.

## Closing, and what was closed

- `ClosedWindow` (`crates/core/src/closed_window.rs`) keeps the window's
  `WindowSnapshot` (its own tabs, the space shown, its splits, its active
  tab in each space, its placement) and `closed_at`; not the pinned tabs
  nor the favorites, which stay. `tab_count` counts its own tabs; its label
  stays "Window · 3 tabs", its spaces' names beside it.
- `Browser` keeps `closed_windows: Vec<ClosedWindow>`, the last closed
  last, ten at most; one pushed past ten has its tabs put in the archive,
  so none is lost unseen. They are saved in `session.json` and come back
  in the list after a restart (as Chrome's do). `put_aside.closed_window`
  goes.
- `Ctrl+Shift+T` reopens whichever was closed last: the window's own last
  closed tab or the last closed window. `ClosedTab` gets `closed_at` for
  it. The choice is a pure function, `closed_window::next_to_reopen(tab,
  window) -> Reopen`. The command bar and the history page list every
  closed window, then the window's closed tabs, as today with one.
- A reopened window opens at its place with its tabs; a pinned tab it had
  active that another window now holds is not taken from there: it opens
  on the tab of its own it was on before in that space.
- The last normal window closed while a private, mini or app window stays
  open is kept the same way, and a link another program hands over then
  reopens it, as the main window is reopened today (`browser::launched`).

## Opening windows, commands and keys

- `WindowKind::Main` becomes `WindowKind::Normal`. `Browser::main_window`
  becomes `Browser::front_window`: the normal window last in front. The
  order is kept in `Browser::windows`, moved as `Shell`'s
  `observe_window_activation` sees a window come forward. Its users today:
  `browser::launched`, `open_in_main_window`, `run_in_main_window`,
  `main_space_name`, `put_aside.rs`, `shell/agent.rs`
  (`is_agents_window`), `shell/installed_app.rs`, `shell/mini.rs`,
  `shell/settings_places.rs`, `agent/driver.rs`, `agent/service.rs`. Each
  means "the window the user is in, of those with tabs": the front one.
- `Command::NewWindow` (`ctrl-n`, `cmd-n`, both free), in the `Window`
  group: opens a normal window on the space shown in the window it was
  given in, a step down and to the right of it, as large, with the command
  bar open on a new tab as a new private window opens. From a mini or app
  window: on the front window's space. Its mod name is `new-window`.
- `Command::MoveTabToNewWindow`, its key aimed as the others
  (`crate::aimed_tab`). In the tab menu (`crates/app/src/tab_menu.rs`),
  in the "Move to" sub-menu, after the spaces, a group of its own: "New
  window", then the other windows, each named after the space it shows and
  its active tab ("Work: GitHub", under a "Windows" heading). A pinned tab or a favorite moved so shows in
  that window, as when it is gone to there; the list does not change. A
  tab of a private window moves only among private windows, which list
  each other.
- The command bar's "switch to tab": a tab of another window brings that
  window forward on it; a pinned tab or favorite that another window holds
  comes to this one, as when its row is pressed.
- Keys: GPUI gives a key to the window that has it, whose `Shell::run`
  runs it; a page's key comes back as a page event, to the window that has
  the page (`browser::window_of`). After a move, `Pages::adopt` makes the
  window that took it the one asked, and its `settle` gives the page the
  keyboard (`Engine::focus_page`) when it is in view.
- Links from other programs (`browser::launched`), "Open in space" of a mini
  window, the links an app's window lets out and the settings asked from a
  mini window go to the front window. A claimed site opens in its space
  there, as now in the main window.

## Moving a tab from one window to another

One function, `browser::move_tabs(browser, from, tabs, to)`, `to` being a
window and a place in it (`Landing`: a position in a list, a side of a
pane of the page area, or "after the tabs of the space shown"), or a new
window (`NewWindow { at: Option<Point> }`). It generalises today's
`open_in_space`/`take_tab`:

1. In the window left, for each tab: one of its own is taken out
   (`Session::take_out`); a pinned tab or favorite is given up
   (`Session::give_up`). Its page is released (`Pages::release`) where
   pages move and it has started, and what goes with it is gathered
   (`Carried`). The window settles: a page that does not move closes there.
2. In the window it goes to, deferred (the two windows cannot be updated
   one inside the other's update): `Pages::adopt`, then
   `Session::take_in_at` for one of the window's own, at its landing, in
   the space it shows; a pinned tab is gone to there (its space shown),
   with `Session::drop_into_split` when it was let go on the page area; what
   was carried is taken in. The window comes forward and settles.
3. A new window opens with `open_window(Normal, …)` and step 2 runs in its
   `Shell::new`: the tab is its active one, in the space it was in.

A window left with no tab of its own stays open: it still shows the
pinned tabs.

## Dragging tabs between windows

### How

1. **In the window it starts in**, nothing changes: the drag is GPUI's
   (`crates/app/src/tab_drag.rs`), the tab under the pointer, the others
   making room.
2. **The pointer leaves the window.** On Windows, GPUI captured the mouse
   at the press (`SetCapture` in `vendor/gpui_platform_windows/src/events.rs`,
   `handle_mouse_down_msg`), so the window keeps hearing it outside its
   frame; on macOS AppKit sends the window the drags that began in it. Once
   the pointer is past the window's edge (by `REACH`, as for a list), the
   shell turns the drag into a carry across windows: it draws the tab's
   place empty in its own list, as it does for a tab carried to a space
   mark, and gives the browser, at each move, what is carried (the tab
   ids, the window, whether pinned, favorite or private) and where the
   pointer is on the screen (the window's origin plus the pointer in it).
3. **The browser finds the window under the pointer**: the first window of
   the screen, front to back, whose frame holds it. On Windows `EnumWindows`
   gives the top-level windows in that order; on macOS
   `NSWindow.windowNumberAtPoint:belowWindowWithWindowNumber:`. The preview
   (below) is skipped. A window of another program in front of ours hides
   it: the pointer is then over no window of the browser. This is a pure
   function over the frames and their order,
   `browser_core::windows::under(point, frames)`, fed by a small platform
   helper in the app's `system.rs`.
4. **The window under the pointer shows where the tab would land.**
   `Shell::tab_over(Option<TabOver>)`, as `links_over` does for links: its
   lists draw the gap where the tab would go, found from the lists it drew
   last (`link_drop::keep_list`, `landing`), and over its page area the
   tinted frame of `split_drop.rs`. It is drawn as any frame: no loop of the
   system's holds the windows up. A pinned tab or favorite carried over
   another window makes no gap: its row is lit where it is already, and the
   page area takes it as a tab of the window's would be taken. A normal tab
   over a private window, or the reverse, and any tab over a mini or app
   window: nothing is drawn, and letting go there puts it back.
5. **Outside every window, a preview follows the pointer**: a small window
   without frame, which never takes the keyboard nor the pointer (the
   window that started the drag holds it), showing the tab as the list
   drew it (`tab_face`). GPUI opens it (`WindowKind::PopUp`, `focus: false`,
   out of the taskbar); it is moved with `SetWindowPos` on Windows and
   `setFrameTopLeftPoint:` on macOS, GPUI having no call to move a window.
   It hides over a window of the browser, which draws the tab itself.
6. **Let go**: over a window, `move_tabs` to that window at the landing;
   outside, `move_tabs` to a new window placed so the tab is under the
   pointer where it was taken in its own row, as large as the window left,
   kept on the screen (`window_placement`). Escape, which the window left
   still hears, ends the carry: the tab goes back, the preview closes, the
   window hovered forgets its gap.

A selection of several tabs, when there is one, is carried the same way:
`TabOver` and `move_tabs` take a list from the start.

### Why this way

- **The system's drag and drop** (OLE `DoDragDrop`; `NSDraggingSession`):
  every window takes links that way already, and the system would find the
  window under the pointer. But `DoDragDrop` runs its own loop until the
  drop, and while it runs GPUI draws no window (`link_drop.rs` says as much
  of a drag that starts in a page): no gap would open in the window
  hovered, and the window left would freeze with the tab out of its list.
  Any other program would be offered the tab. And macOS would need its own
  path. It is not used for tabs; links and files keep it.
- **Chrome's way**, the tab becoming a window at once that the system then
  moves: on Windows the system's move loop is as modal as `DoDragDrop`, and
  a window would be made at each pull out of a list.
- **Following the pointer from the window it left** needs nothing but what
  GPUI does already (the capture) and two small platform calls (the order
  of the windows, moving the preview), and keeps every window drawing.

## AI tools and mods

- The tools (`docs/ai-tools.md`, `crates/app/src/agent`) act "in the main
  window when none is named" (`driver.rs`, `NO_WINDOW`): they act in the
  front window. Tab ids are the browser's, whichever window: `list_tabs`
  lists the tabs of every normal window with a `window` number and whether
  it is in front; a tool given a tab acts in the window that has it, and a
  tool that opens or switches spaces acts in the front window, or in the
  one named by an optional `window`. A new tool, `list_windows` (number,
  space shown, active tab, in front), and `move_tab` (to a window or a new
  one). The chat keeps acting in its own window; private windows stay out
  of reach.
- Mods (`docs/mods.md`): a view runs in each window as now, and
  `cx.tabs()` gives the window's: the pinned tabs and favorites with its own
  tabs, a pinned tab another window holds marked `asleep` as any other.
  `cx.spaces()` is the same in every window, `shown` per window. The
  commands `new-window` and `move-tab-to-new-window` are added to the
  names a mod's keys can run. The store is shared already.

## macOS

- `crates/app` is only checked for macOS here (`cargo check` for the target
  from Windows); what follows needs a Mac to be seen working.
- **Moving a page**: `PAGES_MOVE` is false in `crates/engine/src/mac.rs`.
  There the application puts each page's holder (an `NSView`) in its
  window itself (`Pages::attach_views`, GPUI's `NativeView`), so moving one
  is taking the holder out of the old window and attaching it in the new;
  Chromium moves a page's view between windows in its own tab drags, but
  CEF's view under the holder has to be seen surviving it. Until it is,
  `Pages::release` gives nothing on macOS and the tab is opened again on
  its address in its new window (what the mini window does there today).
  This is the one change that turns a move into a reload, and it touches
  pinned tabs most: going to one held by another window would reload it.
- `Cmd+N` is the keymap's command, as the other chords: no key binding in
  `app_menu.rs`, which would run it twice. The menu bar gets a "File" menu
  ("New Window ⌘N", "New Private Window ⌥⇧⌘N"), its items running the
  command in the front window and showing the chord. The "Window" menu
  should list the windows: check whether GPUI makes the menu named "Window"
  the application's `windowsMenu`, which AppKit fills by itself; set it in
  `app_menu.rs` if not. "New Window" in the Dock's menu is for later.
- A drag outside the window: AppKit sends `mouseDragged:` to the window it
  began in, wherever the pointer goes, so the carry works as on Windows;
  the window under the pointer is found with `windowNumberAtPoint:`. The
  preview is an `NSWindow` GPUI opens, moved with `setFrameTopLeftPoint:`.
- Screen coordinates: `window_placement.rs` already says how they differ
  (the whole desktop on Windows, the window's display on macOS, from the
  bottom on macOS for AppKit's calls).

## Private windows, later

Private windows exist; this keeps them as they are: their session is not
shared, they are never saved, their tabs move only among private windows,
and a private tab dragged out of every window opens a new private window.
Should a private window later be given spaces of its own, `Shared` stays
the normal windows' and a private window would hold a `Session` of its own
kind, which `publish` and `follow` leave alone as they do now.

## Steps

Each leaves master working and testable. The steps that touch only
`browser_core` change nothing the user sees.

0. **Spikes, on a branch that is not merged** (see the risks): moving a
   page between two normal windows on Windows, and the carry of a tab out
   of a window. Their findings are written here before step 4.
1. **Core: who holds what.** `browser_core::windows`: `Holders` (`claim`,
   `release_window`, `holder_of`), `under(point, frames)`. Tests:
   `windows::tests::a_tab_claimed_by_a_second_window_is_taken_from_the_first`,
   `a_window_that_closes_holds_nothing`,
   `the_window_under_the_pointer_is_the_frontmost_whose_frame_holds_it`,
   `a_window_of_another_program_in_front_hides_the_one_behind`.
2. **Core: the shared part.** `session/shared.rs`: `Shared`,
   `Session::shared`, `Session::follow`, `Session::give_up`,
   `Session::take_in_at`. Not used yet. Tests, one per kind of shared
   change, each made in one session and followed by another:
   `a_tab_pinned_in_one_window_is_pinned_in_the_other`,
   `a_tab_unpinned_in_one_window_leaves_the_others`,
   `pinned_tabs_moved_or_renamed_follow`,
   `a_folder_made_moved_or_deleted_follows`,
   `a_live_folder_and_what_was_read_follow`,
   `a_favorite_added_or_removed_follows`,
   `a_space_added_renamed_or_marked_follows`,
   `a_space_deleted_closes_its_tabs_in_the_others_and_shows_another`,
   `a_separate_space_and_its_claimed_sites_follow`,
   `a_pinned_split_follows`,
   `following_never_touches_the_windows_own_tabs`,
   `following_keeps_what_a_held_pinned_tab_is_doing`,
   `a_pinned_tab_given_up_sleeps_and_the_tab_before_takes_its_place`,
   `a_favorite_given_up_leaves_the_space_on_the_tab_before`,
   `a_tab_taken_in_at_a_position_lands_there`,
   `a_private_session_has_nothing_to_share`.
3. **Core: saving several windows and closing one.** `WindowSnapshot`,
   `SessionSnapshot::of_windows`, `SessionSnapshot::windows`,
   `ClosedWindow` on a `WindowSnapshot`, `ClosedTab::closed_at`,
   `closed_window::next_to_reopen`. Tests:
   `a_file_of_one_window_reads_as_one_window`,
   `the_front_window_is_written_as_before_and_the_others_beside`,
   `an_older_reader_finds_the_front_window_whole` (the new file read as a
   `SessionSnapshot` without `other_windows`),
   `each_window_comes_back_on_its_space_and_its_active_tab`,
   `an_active_pinned_tab_is_saved_by_its_position`,
   `a_closed_window_keeps_its_own_tabs_and_not_the_pinned_ones`,
   `ctrl_shift_t_reopens_what_was_closed_last_tab_or_window`,
   `the_eleventh_closed_window_sends_the_oldest_to_the_archive`.
4. **App: the main window becomes a window.** `WindowKind::Normal`,
   `Browser::front_window` and the order of the windows, every user of
   `main_window` moved to it; `Browser` holds the shared part, the holders
   and each window's last snapshot, and writes `session.json`;
   `Shell::new` takes its session from the browser; `Shell::settle`
   claims and publishes (with one window, nothing to follow). The user
   sees no change. Checked by hand: start, quit, start again, with the
   test profile; an older `session.json` opens as before.
5. **App: `Ctrl+N`.** `Command::NewWindow` in `browser_core::command` and
   the keymap (`ctrl-n`, `cmd-n`; test in `keymap.rs` beside
   `NewPrivateWindow`'s), the new window's placement
   (`window_placement::tests::a_new_window_opens_down_and_right_of_the_one_in_front`,
   `a_new_window_stays_on_the_screen`), following between windows, pinned
   tabs and favorites moving with their page when gone to, live folders
   fetched by the front window, every window saved and opened again at
   start. From here several windows work.
6. **App: closing one of several.** The closed windows in `Browser` and
   the profile, `Ctrl+Shift+T`, the command bar's and the history page's
   rows, the last normal window kept while another kind stays, quitting
   from any window keeping them all.
7. **App: moving tabs.** `browser::move_tabs`, `Carried` and each
   module's part of it, `Command::MoveTabToNewWindow`, the tab menu's two
   items (`tab_menu::tests::the_other_windows_are_offered_by_name`,
   `a_private_tab_is_offered_only_private_windows`), the command bar's
   switch to a tab of another window. `open_in_space` and `take_tab` of
   the mini window become calls of `move_tabs`.
8. **App: dragging tabs between windows, on Windows.** The carry out of
   the window in `tab_drag.rs`, `Shell::tab_over` and the gap and frame in
   the window hovered, the preview window, the drop outside. Tests of the
   pure parts in `tab_drag.rs`:
   `a_tab_carried_past_the_edge_of_the_window_leaves_its_list`,
   `a_tab_from_another_window_lands_where_the_pointer_is`,
   `a_pinned_tab_from_another_window_makes_no_gap`; in
   `window_placement`: `a_window_made_by_a_drop_has_the_tab_under_the_pointer`.
9. **App: macOS.** The menu bar's items, the windows menu, the carry's
   platform calls (checked for the target), then, on a Mac, the holder
   view moved between windows and `PAGES_MOVE` true.
10. **AI tools and mods.** `list_windows`, `move_tab`, the `window`
    argument, `cx.tabs()` and the two command names; `docs/ai-tools.md`
    and `docs/mods.md`.
11. **Docs.** `docs/features.md` (the windows, reopening a closed window,
    every "main window"), `docs/keyboard.md` (`Ctrl+N`), `docs/architecture.md`
    (the shared part and `settle`), this note deleted.

Steps 1 to 3 can be done side by side; 4 needs 2 and 3; 6, 7 and 10 can go
side by side after 5; 8 needs 7.

## Risks, and how to take them down early

1. **A page moved between two normal windows on Windows** (spike, before
   step 4). It works from a mini window today, but has not been tried back
   and forth, nor in what follows. On a branch, open a second normal window
   and move the active tab's page between the two with a debug command;
   check: a `<select>`'s list and a page's own popup open where the page is
   now; the file chooser belongs to the new window; typing with an input
   method; a page in full screen and one in picture in picture; files
   dragged into the page; the developer tools; a page that loads while it
   moves; a page waiting on a dialog or a permission; moving to a window
   on another display with another scale (does the page take the new
   scale, or must the engine tell it: `notify_screen_info_changed`,
   `was_resized`); closing the window it left right after. Should CEF keep
   a page's first window as its owner somewhere (`NotifyMoveOrResizeStarted`
   is sent for which window?), the engine may have to tell the page it
   moved; at worst a page is opened again on its address, as on macOS.
2. **The carry outside the window** (spike, before step 8). On a branch:
   that GPUI keeps its drag alive while the pointer is outside the window
   and the button is let go there (and what it calls then: the drag ends
   with no drop, which the shell must see as a drop outside); that the
   drag, which GPUI keeps for the whole application, is neither drawn by
   the window hovered nor taken there by an element's `on_drop`; that opening
   the preview window does not take the capture nor the keyboard from the
   window carrying; that the window hovered draws its gap at the rate of
   the pointer (the vendored platform's patch draws a window only when it
   wants a frame: the window hovered must ask for one at each move it is
   told of); that Escape is heard; that the window's origin plus the
   pointer in it is where the pointer is on the screen (the frame or the
   client area, logical or device pixels, on a display with another
   scale). Fallbacks, from least to most: no preview outside the windows
   (the pointer alone); should the capture be lost, the cursor read on a
   timer (`GetCursorPos`, `NSEvent.mouseLocation`) while the button is
   down.
3. **The copies of the shared part going apart.** One test per kind of
   shared change (step 2), and in debug builds `Shell::settle` checks after
   following that `session.shared() == browser.shared` and logs where it
   does not.
4. **GPUI updating one window from another's update.** `publish` has the
   other windows follow from inside the publishing window's `settle`;
   updating another window there is allowed, but that window must not
   reach back into the first (as `browser::window_of` does by reading
   every shell). Followers do not publish, and anything that would read
   every window (`window_of`, saving) is deferred with `cx.defer`. A
   double update panics at once, so this shows in the first test by hand.
5. **macOS page moves**, which need a Mac: until then a tab that changes
   windows reloads there. Said in the ADR's consequences.
6. **What goes with a tab** (prompts, downloads, translation): a prompt
   left behind leaves a page waiting for ever. Each module's `let_go`
   comes with its test, and a page moved with a pending dialog is in
   spike 1.

## Questions for the user

Settled here by choice, to be said back if wrong: a window left with no
tab of its own stays open; a pinned tab carried to another window keeps
its place in the list; closed windows are kept across a restart, ten at
most, their tabs going to the archive past that; choosing a tab of another
window in the command bar brings that window forward rather than moving
the tab.

Answered:

1. **With "Reopen tabs" off**, the next start opens every window that was
   open, each with the pinned tabs and favorites on its space (answered
   2026-12-18; built so in step 6).
2. **On macOS**, pages move live between windows too: `PAGES_MOVE` is to be
   true there, with no reload fallback (answered 2026-12-18). Untried on a
   Mac: the holder `NSView` must be taken out of the old window and
   attached in the new, and the old window's late drop of its
   `NativeView` must not take the view out of the new one. See risk 5 and
   step 9; built, untried on a Mac.

## Where it stands (2026-12-18)

- Steps 1 to 7 are done, each in its own commit. Seen working on Windows
  with a throwaway profile: start, quit and start again with two windows;
  `Ctrl+N`; a pinned tab gone to in a second window takes its page from the
  first, live; closing one of two windows, then `Ctrl+Shift+T` reopening it
  where it was; `Ctrl+Shift+Q` keeping both for the next start; "Move tab to
  new window" moving a live page with no reload; the command bar finding a
  tab of another window and that window going to it.
- Covered by tests only: what goes with a moved page (prompts asked again,
  downloads, translation), moving to an existing window from the tab menu,
  tabs picked together moving, private windows moving among themselves.
- Changed from the plan: the tab menu has no flat "Move to window ▸" list.
  The menu became short with a "Move to" sub-menu (master, f171320), and
  "New window" and the other windows ("Work: GitHub", under a "Windows" heading) are a group
  of their own in it, after the spaces. A quit key was needed on Windows to
  keep every window (closing them one by one keeps only the last):
  `Command::Quit`, `Ctrl+Shift+Q`, `⌘Q` staying the menu bar's on a Mac.
- Steps 8 to 11 are done.
  - Step 8, dragging: seen with events posted to the windows (not the real
    mouse) on Windows: a tab carried out of a window showing its landing
    line in the window under it and joining it there, live; one let go over
    no window opening a new window where it was let go; a favorite staying
    put; dragging inside a window unchanged. The window under the pointer
    was found by the windows' frames for that test, as the test windows
    were behind another program's; `WindowFromPoint`, the drag past the
    window's edge with the real mouse (its capture) and `Escape` during a
    carry out are untried. Changed from the plan: no preview window
    outside the windows (the carried tab is drawn in its own window only),
    and the window hovered shows the link line, not a gap.
  - Found while testing it: with several windows the keyboard went back and
    forth between them for ever, each focus request bringing its window
    to the front. The engine now drops a request from a window behind
    another.
  - Step 9: the File menu (New Window, New Private Window) and Move Tab to
    New Window in the Window menu, which GPUI makes the windows menu; each
    shows the keymap's keys. Checked for the target only, never run on a
    Mac, nor the carry there.
- `PAGES_MOVE` is true on macOS too (risk 5): `Engine::page_view` says
  `PageView::Held` while a page's holder is still in a view, and the
  window the page moved to asks for another frame until the window it
  left has dropped its `NativeView` and so taken the holder out. Checked
  for the target only: a move on a Mac, the page showing in the new window
  and nothing blank in either, is untried. This note goes once it is.
