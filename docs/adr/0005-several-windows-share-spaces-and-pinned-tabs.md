# Several windows, as Arc has them: the spaces and pinned tabs shared, the other tabs the window's

Until now the browser had one window of tabs, the main window, beside the
mini window, the windows of installed apps and private windows. It now has
as many as the user opens (`Ctrl+N`, `Cmd+N`), and they follow Arc:

- **Every window shows any space.** The spaces, their pinned tabs and
  folders, and the favorites are the profile's, the same in every window. A
  tab that is not pinned belongs to the window it was opened in, or was
  brought to.
- **A page is in one window at a time.** Going to a pinned tab or a
  favorite that another window shows brings it to this window, its page
  with it, as it is: the list of pinned tabs and favorites does not change.
  The other window shows the tab it was on before in that space.
- **Closing one of several windows keeps it.** It goes to what was closed,
  whole: its own tabs, the space it showed, its splits, where it was on the
  screen. `Ctrl+Shift+T` reopens it as it reopens a tab, whichever was
  closed last. Quitting keeps every window open, and each opens again at
  the next start, where it was.
- **Tabs go from window to window.** "Move to new window" and "Move to
  window" in a tab's menu, and dragging a tab out of a window: let go over
  another window's sidebar or tab strip it goes there, at that spot; over
  its page area it joins the tabs in view as a tab let go there would; let
  go outside any window it becomes a new window where it was let go.

**How it is built.** The session stays the window's, with the API it has:
each window's `Session` holds its own tabs and a copy of what all windows
share (the spaces, the pinned tabs, the folders, the favorites). The
browser holds the shared part that is in force. A window that changed it
gives it to the browser when it settles, and the browser has every other
window follow before anything else happens: the shell runs on one thread,
so no two windows change it at once. Which window holds the page of a
pinned tab or a favorite is decided by the browser alone, as a window
settles, and the page goes from one window to the other as a mini window's
page goes to a window today (`Pages::release`, `Pages::adopt`,
`Engine::move_page`: on Windows the page's window is given another parent).

A tab dragged out of its window is followed by the window it left: the
system keeps giving that window the pointer until the button is let go
(GPUI captures it on Windows; AppKit does so for a drag). The browser finds
the window under the pointer, front to back, and has it draw where the tab
would land, from its own lists; outside every window a small window of the
tab follows the pointer. Nothing of the system's drag and drop is used for
tabs.

## Considered options

- **Chrome's model**: each window has its own tabs, pinned tabs included,
  and its own spaces. Simple to build, since a window is what it is today,
  but a pinned tab or a favorite would exist once per window, and pinning
  is how the user keeps a site at hand everywhere. Arc's users, who are
  this browser's first, expect the pinned tabs and favorites to be the
  same everywhere.
- **One space per window**: each space has a window of its own, and a
  window shows that space only. It reads well on a large screen, but two
  windows on the same space are then impossible, and going to another
  space means going to another window: the space marks at the foot of the
  sidebar would become a list of windows.
- **One session for the profile, windows as one of its dimensions**: the
  truest model, with no copy. Refused for now: the list of a space's tabs
  would be in two places (the shared pinned tabs, the window's others), so
  `Session::tabs` could no longer give one slice (123 places read it), and
  the session module with its splits, folders and favorites (some 8,400
  lines with their tests) would be rewritten in one step that leaves
  nothing working in between. The copy
  keeps every method and every test; what it costs is one rule, that only
  `Shell::settle` gives the shared part to the browser, and the tests of
  following it.
- **The system's drag and drop for tabs** (OLE's `DoDragDrop` on Windows,
  `NSDraggingSession` on macOS): every window of the browser already takes
  links that way. Refused for tabs: on Windows `DoDragDrop` runs a loop of
  its own until the drop, during which GPUI draws no window, so neither the
  window left nor the one hovered could show where the tab would land; any
  other program could take the tab; and macOS would need a second
  mechanism.
- **Chrome's drag, where the tab becomes a window at once and the system
  moves it**: the most direct, but on Windows the system's move loop is
  modal too, and a window would be made, and perhaps unmade, at each pull
  out of the list.

## Consequences

Each window keeps a copy of the shared part, kept level after each change:
a change that does not go through `Shell::settle` would stay in its window
until the next one, which the tests of following guard against. A window
that shows a space shows pinned tabs another window holds the page of: they
look asleep there, and going to one moves its page. On macOS a page cannot
move from one window to another yet (`PAGES_MOVE` is false): until it can,
a tab that moves is loaded again on its address in its new window, losing
its history and what was typed in it. The session file keeps every window;
an older build that reads it finds the window that was in front, as it was
written before. Private windows, mini windows and the windows of installed
apps are as they were: none shares tabs, none is kept.
