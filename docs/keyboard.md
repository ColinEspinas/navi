# Using the browser from the keyboard

Everything the browser draws can be reached and used without a mouse. This
page lists the keys, then what was checked, surface by surface.

## The areas of the window

| Keys | What they do |
| --- | --- |
| `F6`, `Shift+F6` (`⌘⌥]`, `⌘⌥[` on a Mac) | Keys to the next or previous area: the page, the sidebar's rows, the address |
| `Alt+Shift+T` (`⌘⌥S`) | Keys to the sidebar's rows |
| `Ctrl+L`, `Alt+D` | Edit the address |
| `Escape` | From the sidebar's rows, back to the page |

The three commands are in Settings → Shortcuts, under Window, and can be
given other keys. A sidebar that hides comes out while it has the keys. In
an app's window, which has no address and no sidebar, `F6` does nothing.

## The sidebar's rows

The rows go in the order they are drawn: favorites, live folders and their
items, pinned tabs and folders, the other tabs, the new tab row.

| Keys | What they do |
| --- | --- |
| `Up`, `Down`, `Home`, `End` | Previous, next, first, last row |
| `Enter` | Open the tab and give the keys to its page; open or close a folder |
| `Space` | Show the tab and stay on the rows; open or close a folder |
| `Right`, `Left` | Open a folder or go into it; close it or go out to it |
| `Delete` | Close the tab |
| `F2` | Rename the tab, folder or live folder |
| `Shift+F10`, the menu key | The row's menu |
| `Tab`, `Shift+Tab` | The sidebar's buttons (the spaces, new space, the sidebar's toggle) |

The row with the keys wears the ring inside its edge, and the list scrolls
to it. The ring shows while the keys lead: it goes when the pointer moves,
and comes back when the keys go over the rows again (any key of the table
above), not for the key of a command.

## The tab a key acts on

The keys of the commands about one tab act on the tab the user points at,
rather than the one in view:

| Where the user points | The tab the key acts on |
| --- | --- |
| The sidebar's rows have the keys, one wearing the ring | That row's tab; on a folder's row, the tab in view |
| Otherwise, the pointer on a tab's row in the sidebar, a favorite or a tab of the strip | That tab |
| Anywhere else | The tab in view |

The commands: Close tab, Duplicate tab, Rename tab, Pin or unpin tab,
Toggle favorite, Put tab to sleep, Mute or unmute tab, Unsplit view, Reload,
Reload without cache, Copy page address. On the tab in view itself they do
what they always did: `Ctrl+W` closes a peek over it first.

The others act on the tab in view or the window wherever the pointer is:
new tab, back and forward, stop, zoom, find, print, the peek's commands,
split view (it splits the tab in view with a new tab), and moving the tab
one place, whose row would leave the pointer on the tab that took its
place. Chosen from the command bar or a menu, every command acts on the tab
in view.

When the tab a key acts on is one of the tabs picked together (with `Ctrl`
or `Shift` and a click, see [features.md](features.md)), the key acts on
all of them: Close tab, Duplicate tab, Pin or unpin tab (all are unpinned
when all are pinned, otherwise all pinned), Toggle favorite (all are
added), Put tab to sleep, Mute or unmute tab (all are heard again when all
are muted, otherwise all muted), Reload, Reload without cache, Copy page
address (one address a line). The tab in view counts when the pointer is on
no tab: with tabs picked, among them the one in view, `Ctrl+W` closes them
all. Rename tab and Unsplit view stay about the one tab. A peek over the
tab in view is what the keys are about first: `Ctrl+W` and Escape close it.

`Escape` lets the tabs picked go, before anything else it does but closing
a peek: from a page that made nothing of it, from a built-in page, and from
the sidebar's rows, which keep the keys (a second `Escape` leaves them). The
tabs stop looking picked at once.

The tab under the pointer is the one drawn under it as the key is pressed:
rows that moved under a pointer left still (a tab closed above, or pinned
away) give the key to the row now there, so `Ctrl+W` pressed again closes
the next tab once the rows have closed up; a row still fading out as its
tab closes takes nothing. On Windows a page is a
window of its own: a pointer on the page is on no tab.

## Menus

The menus the browser draws (on Windows and Linux) open with their first
action chosen. `Up`, `Down`, `Home` and `End` move, a letter goes to the
next action that starts with it, `Enter` or `Space` does it, `Escape` closes
the menu and gives the keys back to where they were. No menu has a submenu.

## Controls

`Tab` and `Shift+Tab` go through the controls of the part of the window that
has the keys (a built-in page, a panel, a card, a dialog) in the order they
are drawn, and around. The control with the keys wears fndn's focus ring,
only when it got them from the keyboard. `Enter` or `Space` press a button,
a switch, a checkbox or a link. A group of choices (segmented controls,
tabs, the settings' sections, the appearance pictures) is one stop, and the
arrows choose in it. `Escape` closes a popover or a dialog and gives the
keys back to the control that opened it. A control out of sight is
scrolled into view.

Nothing the keyboard does is animated into place: the ring, the scroll and
the rows move at once.

## What was checked

Checked on Windows on 2026-12-18, by posting keys to a test copy and
looking at the window. **pass**: worked before; **fixed**: made to work in
this pass; **left**: still needs the pointer or more work.

| Surface | Tab reaches every control | Ring shows | Enter/Space | Escape returns | Status |
| --- | --- | --- | --- | --- | --- |
| Settings → General, Privacy | yes | yes | yes | n/a | fixed |
| Settings → section list | one stop, arrows choose | yes | n/a | n/a | fixed |
| Settings → Appearance pictures | one stop, arrows choose | yes | n/a | n/a | fixed |
| Settings → Shortcuts, the keys of a command | yes | yes | Enter records | back to the keys | fixed |
| Settings, long sections | scrolls to the control | yes | | | fixed |
| History: buttons, search, range | yes | yes | yes | | fixed |
| History: row titles, recently closed | yes | yes | yes | | fixed |
| Downloads page: names | yes | yes | yes | | fixed |
| Archived tabs: names | yes | yes | yes | | fixed |
| Passwords: saved logins | yes | yes | yes | | fixed |
| Apps, Sessions, Mods pages (buttons, fields, switches) | yes | yes | yes | | fixed (fndn controls; not seen) |
| Welcome page | yes | yes | yes | | fixed |
| New tab page: field, sites | yes | yes | yes | | fixed (not seen) |
| No such page | yes | yes | yes | | fixed (fndn buttons; not seen) |
| Site settings card | yes | yes | yes | yes | fixed |
| Blocker panel | yes | yes | yes | yes | fixed |
| Translate panel | yes | yes | yes | yes | fixed (not seen: needs a page in another language) |
| Downloads panel | yes | yes | yes | yes | fixed |
| Clear browsing data dialog | yes, inside it | yes | yes | back to the button | fixed |
| Space card | yes, its own keys | yes | yes | to the sidebar | pass |
| Save and open session cards | yes, inside them | yes | yes | yes | fixed (not seen: needs web tabs) |
| Live folder cards | yes, inside them | yes | yes | yes | fixed (fndn dialog; not seen) |
| Rename tab, folder (in the row) | field | field ring | Enter keeps | back to the row | fixed |
| Notes panel: tools, rows, links, source | yes | yes | yes | `F6` or `Ctrl+Shift+O` leaves | fixed |
| Notes panel with no notes | yes | yes | yes | | fixed (the keys went nowhere) |
| Chat panel: tools, suggestions, field | yes | yes | yes | Escape gives the page back | fixed |
| Chat: folded steps of an answer | no | | | | left |
| Peek card | its commands have keys (`Ctrl+O`, `Esc`) | | | | pass |
| Web panel strip | no: notes have `Ctrl+Shift+O` | | | | left |
| Sidebar rows | arrows, not Tab | inset ring | yes | yes | fixed |
| Context menus | `Shift+F10`, menu key | highlight | yes | yes | fixed |
| Keys whose control went away (another tab's page) | | | | given back | fixed |

## What is left

- The folded steps of a chat answer open only with the pointer.
- The web panel strip beside the page is not one of the areas `F6` goes
  through; a panel's tile needs the pointer.
- A peek opens from the pointer only (`Shift` and a click on a link).
- The history list is drawn a part at a time: `Tab` goes through the rows
  drawn, and the list does not scroll on its own to the next ones.
