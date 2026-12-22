# Using the browser from the keyboard

Everything the browser draws can be reached and used without a mouse. This
page lists the keys, then what was checked, surface by surface.

## The browser's keys

The keys the browser comes with (`crates/core/src/keymap.rs`). Where Arc has
a key for a command, it is Arc's; otherwise Search's, then Chrome's or
Edge's, then one of our own in the same pattern. Settings → Shortcuts
changes any of them; a change is kept by its chord, so a key the user gave
or took away stays theirs when the defaults move.

| Command | Windows, Linux | Mac | From |
| --- | --- | --- | --- |
| New tab (the command bar) | `Ctrl+T` | `⌘T` | Arc |
| Edit address | `Ctrl+L`, `Alt+D` | `⌘L` | Arc |
| Command palette | `Ctrl+Shift+P` | `⇧⌘P` | ours |
| Close tab | `Ctrl+W`, `Ctrl+F4` | `⌘W` | Arc |
| Reopen closed tab, or window | `Ctrl+Shift+T` | `⇧⌘T` | Arc |
| Last used tab, and back | `Ctrl+Tab`, `Ctrl+Shift+Tab` | `⌃Tab`, `⌃⇧Tab` | Arc |
| Next, previous tab | `Ctrl+Page Down`, `Ctrl+Page Up`, `Alt+Shift+↓`, `Alt+Shift+↑` | `⌥⌘↓`, `⌥⌘↑`, `⌃Page Down`, `⌃Page Up` | Arc (`Ctrl+Alt` arrows), Chrome |
| Tab 1 to 8, last tab | `Ctrl+1` to `Ctrl+8`, `Ctrl+9` | `⌘1` to `⌘8`, `⌘9` | Arc, Chrome |
| Space 1 to 9 | `Alt+1` to `Alt+9` | `⌃1` to `⌃9` | Arc |
| Next, previous space | `Alt+Shift+→`, `Alt+Shift+←` | `⌥⌘→`, `⌥⌘←`, `⌃⌥→`, `⌃⌥←` | Arc |
| Move tab earlier, later | `Ctrl+Shift+Page Up`, `Ctrl+Shift+Page Down` | the same with `⌃` | Chrome |
| Pin or unpin tab | `Ctrl+D` | `⌘D` | Arc |
| Duplicate tab | `Ctrl+Shift+K` | `⇧⌘K` | Edge |
| Mute or unmute tab | `Ctrl+Shift+M` | `⇧⌘M` | ours |
| Picture in picture | `Alt+Shift+P` | `⌃⌥P` | ours |
| Split view, unsplit view | `Alt+Shift+V`, `Alt+Shift+U` | `⌃⌥V`, `⌃⌥U` | ours |
| New window | `Ctrl+N` | `⌘N` | Arc, Chrome |
| New private tab | `Ctrl+Shift+N` | `⇧⌘N` | Arc, Chrome |
| New private window | `Alt+Shift+N` | `⌥⇧⌘N` | ours |
| New mini window | none | `⌥⌘N` | Arc (Little Arc) |
| Close window | none | `⇧⌘W` (the menu bar) | Chrome |
| Quit | `Ctrl+Shift+Q` | `⌘Q` (the menu bar) | Chrome on Linux |
| Toggle sidebar | `Ctrl+S`, `Ctrl+Shift+B` | `⌘S`, `⇧⌘B` | Arc, Search |
| Focus sidebar | `Alt+Shift+T` | `⌥⌘S` | Chrome |
| Focus next, previous area | `F6`, `Shift+F6` | `⌥⌘]`, `⌥⌘[`, `F6`, `⇧F6` | Chrome |
| Full screen | `F11` | `⌃⌘F` | Chrome |
| Back, forward | `Alt+←`, `Alt+→` | `⌘[`, `⌘]` | Arc |
| Reload, without the cache | `Ctrl+R`, `F5`; `Ctrl+Shift+R`, `Ctrl+F5` | `⌘R`; `⇧⌘R` | Arc, Chrome |
| Stop loading | none (`Esc` closes the peek) | `⌘.` | Safari, Arc |
| Zoom in, out, reset | `Ctrl+=`, `Ctrl+-`, `Ctrl+0` | `⌘=`, `⌘-`, `⌘0` | Arc |
| Find, next, previous | `Ctrl+F`; `F3`, `Ctrl+G`; `Shift+F3`, `Ctrl+Shift+G` | `⌘F`, `⌘G`, `⇧⌘G` | Arc, Chrome |
| Copy page address | `Ctrl+Shift+C` | `⇧⌘C` | Arc |
| Print | `Ctrl+P` | `⌘P` | Chrome |
| Capture page | `Ctrl+Shift+S` | `⇧⌘S` | Edge |
| Reader view | `Alt+Shift+R` | `⌥⌘R` | Chrome |
| Developer tools | `F12`, `Ctrl+Shift+I` | `⌥⌘I` | Chrome |
| View page source | `Ctrl+U` | `⌥⌘U` | Chrome |
| History | `Ctrl+H` | `⌘Y` | Arc |
| Downloads | `Ctrl+J` | `⇧⌘J` | Arc, Chrome |
| Clear browsing data | `Ctrl+Shift+Delete` | `⇧⌘Backspace` | Chrome |
| Settings | `Ctrl+,` | `⌘,` | Arc |
| Fill password | `Ctrl+Shift+L` | `⇧⌘L` | ours |
| Chat | `Ctrl+E` | `⌘E` | ours |
| Notes | `Ctrl+Shift+O` | `⇧⌘O` | ours |
| Go to page prompt | `Alt+Shift+A` | `⌃⇧A` | Chrome |
| Open a link in a peek | `Shift+Enter` on the link | `⇧Enter` on the link | Chrome (a window) |
| Keep peek as tab, close peek | `Ctrl+O`, `Esc` | `⌘O`, `Esc` | Arc |

The other commands have no key until one is given: the rare ones (put a
tab to sleep, rename a tab or a space, new space or folder, new group with
tab (Chrome and Edge have none for a new group), the archive,
the sessions, translate, install as an app, the QR code, move tab to new
window), the ones that
delete (delete space, forget site), and the pages that open from the
settings or the command bar (passwords, mods, apps, site settings).

Some chords are left alone on purpose:

- `Ctrl+K` and `Ctrl+B` are web applications' (search, bold). `Ctrl+S` is
  the sidebar's only when the page makes nothing of it: a page that saves
  with it keeps it. So do the find keys, `Ctrl+P`, `Ctrl+D`, `Ctrl+U`,
  `Ctrl+O`, `Ctrl+E`, `Escape`, `Ctrl+Shift+K`, `Ctrl+Shift+L`,
  `Ctrl+Shift+M`, `Ctrl+Shift+O`, `Ctrl+Shift+S` and the `Alt+Shift`
  arrows (an editor moves lines with them).
- The chords that edit (`Ctrl+A`, `C`, `X`, `V`, `Z`, `Y`,
  `Ctrl+Shift+Z`, and `Ctrl+Shift+V`, which pastes without the formatting)
  have no command, and cannot be given one.
- No key at a PC holds `Ctrl` and `Alt` together: that is `AltGr`, which
  types `@`, `€`, `[`, `{` on AZERTY and QWERTZ. What a Mac gives with
  `⌃⌥` a PC gives with `Alt+Shift`; Arc's split keys (`Ctrl+Shift+=`,
  `Ctrl+Shift+-`) are not taken, as `=` and `-` move from layout to layout
  (on AZERTY `-` is the key of `6`).
- `Ctrl+Shift+W` is left for closing a window, which `⇧⌘W` does on a Mac.
  No page receives `⌘Q` nor `⇧⌘W`: one that makes something of every key
  would keep its user from quitting.
- The system's keys: `Alt+F4`, `Alt+Tab`, the Windows key; `⌘Q`, `⌘H`,
  `⌘M`, `⌘Tab`, `⌘Space` on a Mac.

A key of the number row goes by its digit on any layout: on AZERTY, `Ctrl`
and the key of `& 1` is `Ctrl+1`, and `Ctrl+Shift` and it `Ctrl+Shift+1`,
in a page as in the browser's own window (on Windows the platform names
the key by its digit; on a Mac the layout's table of key equivalents
does, as for the system's menus, where `⌘` and `&` is `⌘1`). A digit of the
keypad held with `Alt` alone types a character by its code, and goes to no
space.

## The areas of the window

| Keys | What they do |
| --- | --- |
| `F6`, `Shift+F6` (also `⌘⌥]`, `⌘⌥[` on a Mac) | Keys to the next or previous area: the page, the sidebar's rows, the bar at the top, the address, the strip of the web panels |
| `Alt+Shift+T` (`⌘⌥S`) | Keys to the sidebar's rows |
| `Ctrl+L`, `Alt+D` | Edit the address |
| `Escape` | From the sidebar's rows, the bar at the top or the strip, back to the page |

The three commands are in Settings → Shortcuts, under Window, and can be
given other keys. On a Mac, `F6` works whatever the layout: `⌘⌥]` cannot be
typed where the brackets need `Shift` (French, German). A sidebar or a bar
at the top that hides comes out while it has the keys. In an app's window,
which has no address and no sidebar, `F6` does nothing.

In the bar at the top (the layouts with a tab strip, or the address at the
top), `Tab` goes through its tabs and its buttons. A tab of the strip wears
the ring inside its edge: `Enter` or `Space` shows it, `Delete` closes it,
and the keys stay in the bar. The strip of the web panels is the same: the
notes' button and a button for each panel.

## The sidebar's rows

The rows go in the order they are drawn: favorites, live folders and their
items, pinned tabs and folders, the other tabs and their groups, the new
tab row. A group's row takes the keys as a folder's does.

| Keys | What they do |
| --- | --- |
| `Up`, `Down`, `Home`, `End` | Previous, next, first, last row |
| `Enter` | Open the tab and give the keys to its page; open or close a folder |
| `Space` | Show the tab and stay on the rows; open or close a folder |
| `Right`, `Left` | Open a folder or go into it; close it or go out to it |
| `Delete` | Close the tab |
| `F2` | Rename the tab, folder, group or live folder |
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

The commands: Close tab, Duplicate tab, Rename tab, Pin or unpin tab, New
group with tab (a pinned tab goes in a new folder), Toggle favorite, Put
tab to sleep, Mute or unmute tab, Unsplit view, Reload,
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
when all are pinned, otherwise all pinned), New group with tab (all go in
one new group, or one new folder when the first is pinned; tabs of the
other kind stay where they are), Toggle favorite (all are added), Put tab to sleep, Mute or unmute tab (all are heard again when all
are muted, otherwise all muted), Reload, Reload without cache, Copy page
address (one address a line), and Split view, which puts them in a split of their own, in their order (four at most, all pinned or all not). The tab in view counts when the pointer is on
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

## Keys that edit text

Copy, cut, paste, select all, undo and redo belong to what edits text:
a page, whatever it is doing, or a text field of the browser (address,
command bar, find, a rename, notes, the chat, a field of the settings or of
a built-in page). No browser command takes them there.

## Menus

The menus the browser draws (on Windows and Linux) open with their first
action chosen. `Up`, `Down`, `Home` and `End` move, a letter goes to the
next action that starts with it, `Enter` or `Space` does it, `Escape` closes
the menu and gives the keys back to where they were. `Right` opens the
sub-menu of the action chosen, its first action chosen; `Left` or
`Escape` closes it, back to that action.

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

In the command bar, an image pasted and the engine a bang names stand before
the text as chips: `Backspace` at the start of the text takes away the one
next to it.

Nothing the keyboard does is animated into place: the ring, the scroll and
the rows move at once.

## What was checked

Checked on Windows on 2026-12-18, by posting keys to a test copy and
looking at the window; the find bar, the extensions popover, the bar at the
top, the strip of the web panels and the history list on a Mac, with a French layout, on
2026-12-21. **pass**: worked before; **fixed**: made to work in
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
| History: rows past those in view, row menu | yes, the list scrolls | yes, the menu shows | yes | | fixed |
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
| Downloads card (from the button) | yes | yes | yes | yes | fixed |
| Clear browsing data dialog | yes, inside it | yes | yes | back to the button | fixed |
| Space card | yes, its own keys | yes | yes | to the sidebar | pass |
| Save and open session cards | yes, inside them | yes | yes | yes | fixed (not seen: needs web tabs) |
| Live folder cards | yes, inside them | yes | yes | yes | fixed (fndn dialog; not seen) |
| Rename tab, folder (in the row) | field | field ring | Enter keeps | back to the row | fixed |
| Notes panel: tools, rows, links, source | yes | yes | yes | `F6` or `Ctrl+Shift+O` leaves | fixed |
| Notes panel with no notes | yes | yes | yes | | fixed (the keys went nowhere) |
| Chat panel: tools, suggestions, field | yes | yes | yes | Escape gives the page back | fixed |
| Chat: folded steps of an answer | yes | inset ring | opens, closes | | fixed |
| Find bar: field, previous, next, close | yes, inside it | yes | yes | closes, back to the page | fixed |
| Extensions popover: rows, manage | yes, inside it | yes | yes | back to the button | fixed |
| A mod's popover | yes, inside it | yes | yes | yes | fixed |
| Bar at the top: tabs, buttons (`F6`) | yes | yes | yes | back to the page | fixed |
| Peek card | opens with `Shift+Enter` on a link of the page, as `Shift` and a click; its commands have keys (`Ctrl+O`, `Esc`) | | | back to the link | pass (seen on a Mac) |
| Web panel strip (`F6`) | yes | yes | yes | back to the page | fixed |
| Sidebar rows | arrows, not Tab | inset ring | yes | yes | fixed |
| Context menus | `Shift+F10`, menu key | highlight | yes | yes | fixed |
| Keys whose control went away (another tab's page) | | | | given back | fixed |

## What is left

Nothing.
