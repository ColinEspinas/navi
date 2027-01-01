# What the browser does

Everything that works today, in detail. Windows only for now. For the short
version see the [README](../README.md); for how it is built, see
[architecture.md](architecture.md); for what sites are and are not told, see
[privacy.md](privacy.md). The words used here are defined in
[CONTEXT.md](../CONTEXT.md).

## Tabs and layouts

- Tabs in a sidebar that folds to a rail, with site icons and loading state.
  The icons are kept in the profile: after a restart, tabs asleep, favorites
  and web panels show theirs before their pages load. A site whose icon is
  not known shows a globe, wherever it is drawn.
  The row that opens a tab is the last of the list, under the tabs.
- The sidebar is made wider or narrower by its inner edge, between 180 and
  480 pixels; the pages follow it as it moves. Dragged near the rail it
  folds, and a double click on the edge gives it its own width again. The
  width is kept.
- Each normal window opens where it was left: on the same display, as
  large, maximized if it was. A display unplugged since, or a place off the
  screen, has it open in sight: in the middle of the main display, or
  moved and made smaller to fit its own.
- Four layouts: the tabs in a sidebar on the left or on the right, a tab
  strip over a bar with the address, or one compact row with both. With a
  sidebar, the address can have a bar of its own at the top. The layouts
  are mods: a mod can add one, with options shown under it in the settings,
  and its own order of what the sidebar holds.
- Hidden sidebar (Zen's compact mode, Arc's hidden sidebar): the option
  "Hide the sidebar" of the sidebar layouts gives the page the full width.
  Moving the pointer to the window's edge on the sidebar's side slides the
  sidebar in over the page, which is not resized; it slides away 300 ms
  after the pointer left it, but not while one of its menus, the command
  bar its address opened, a panel, a dialog or a drag is under way. The
  toggle sidebar key (`Ctrl+S` as in Arc, or `Ctrl+Shift+B`; `⌘S` on a
  Mac) shows and hides it at once; a page that saves with `Ctrl+S` keeps
  it. In the
  tab strip and the compact row, "Hide the top bar" does the same with the
  bar at the top, from the window's top edge. Under reduced motion it fades
  instead of sliding.
- `Ctrl+Tab` goes to the tab used before, and back again with a second
  press, as in Helium, Vivaldi and Firefox. Held, each `Tab` goes one tab
  further back in the order they were used, `Shift+Tab` one forward, and a
  list of those tabs in the middle of the window shows where it is;
  letting go of `Ctrl` goes there. Escape puts the list away, Enter goes at
  once, and a click on a row goes to it. Only the favorites and the tabs of
  the space shown are listed. Settings → General → Tabs can have it go to the next tab of
  the list instead; `Ctrl+Page Down` and `Ctrl+Page Up` always do, and so
  do `Alt+Shift+↓` and `Alt+Shift+↑`, as Arc's `Ctrl+Alt` arrows (`⌥⌘↓`
  and `⌥⌘↑` on a Mac, as in Arc). On a Mac it is Control-Tab, as in Safari
  and Chrome.
- The tabs are in the order the user gives them: a tab is dragged to another
  place among the others, in the sidebar or in the strip, and the others make
  room where it would land. Let go away from the tabs, it stays where it was,
  and so it does when Escape is pressed while it is carried. With more tabs
  than fit, the list scrolls under a tab carried near either end of it, the
  faster the nearer.
  `Ctrl+Shift+Page Up` and `Ctrl+Shift+Page Down` move the active tab one
  place from the keyboard.
- When the sidebar's list of tabs is scrolled so the active tab is out of
  view, a small pill stands over the edge it went past, with the tab's icon
  and an arrow towards it. A click on it glides the list back to the tab.
  It does not show while a tab or a link is carried over the list.
- A link dragged from a page or from another program, or a file, and let go
  on the tabs opens in a new tab where it was let go, and comes into view. A
  line shows where it would open while it is carried over them. On Windows
  that line does not show while the link comes from one of Navi's own pages:
  the window is not drawn again until it is let go.
- Pinned tabs: a tab is pinned from its menu or with `Ctrl+D`, and unpinned
  the same way. The pinned tabs come first. In the sidebar a hairline rules
  them off from the others; in the strip they are narrow and show their
  icons only. A pinned tab keeps the address it was pinned on. Closing it,
  from its close button, the keyboard, its menu or the middle button, does
  not take it away: it goes back to that address, asleep, where it is, and
  the next awake tab is shown. Its row in the sidebar has a pin, and the
  close button in its place while the tab is awake or somewhere else. Gone
  elsewhere, its menu offers "Back to pinned address" and "Pin this
  address". "Unpin and close" in its menu closes it for good; reopened,
  it comes back pinned where it was. "Unpin" makes it an ordinary tab. Its
  close button says "Back to pinned page" when hovered. Closing the other
  tabs leaves it as it is. A tab is moved among
  those of its kind only, and a new tab opens after the pinned ones. The
  pinned tabs come back at every start, for a user who starts without their
  other tabs too.
- Folders: the pinned tabs of a space can be put in folders, which hold
  folders too, and stand for bookmarks. "New folder" (in the command bar and
  the sidebar's menu) makes one after the pinned tabs of the space; "Move
  to" → "New folder" in a pinned tab's menu makes one where the tab stands,
  with it; "New folder with 3 tabs" in the menu of pinned tabs picked
  together makes one where the first stands, with all of them; and letting a
  pinned tab go onto another makes a folder of the two, where that one
  stood, the tab let go first. Each way, the new folder's name is changed at
  once in its row. A pinned tab dragged over the middle of a folder goes
  into it, at its end; between two rows it goes after the row above, first
  in an open folder; past the last pinned row it goes out of every folder,
  last. A tab that is not pinned is dragged there the same way, up past the
  hairline: it is pinned where it is let go, in the folder it is let go in,
  or in a new folder with the pinned tab it is let go onto; tabs picked with
  it come along. A private tab stays among the others. A pinned tab dragged
  down past the hairline is unpinned where it is let go, between two tabs,
  in a group, or in a new group with the tab it is let go onto. A folder's
  row is a
  heading, as in Arc and Ardia: its glyph a
  folder, closed or open, its name in the first ink and, at the row's end
  where a pinned tab's pin stands, a caret as large as the pin. A click opens or closes a
  folder: its glyph opens or closes, its caret turns down or back, and its
  tabs come and go as tabs open and close. Closed, its row ends with what
  its tabs have unread. A folder stays open or closed across starts. Its
  menu renames it or deletes it, which closes the tabs it holds after
  asking. A closed folder hides its tabs from the sidebar, the strip and the
  keys that go to the next tab, but the tab in view, which stays listed
  under it. In the sidebar each level is 16px further in, with no line down
  it; in the rail the levels close up. Its name is changed where it stands,
  the field in its place. Its glyph is a button of its own, a 24px box round
  it that the pointer fills a step past the row's hover, and a press
  further, the row not pressed with it: a click on it, or "Edit folder…" in
  its menu, opens its card 2px under it, and the button stays pressed while
  the card is open, a second click on it closing it. A click on the rest of
  the row opens or closes the folder at once; in the rail the glyph is the
  row. With the card open its name is changed in its row, as Rename does,
  and the card holds the folder glyph or one of the icons a space can have
  in its place, and a colour of the eight, which tints it, or none, all in
  view; Tab goes from the name to them and back, and a click on one leaves
  the keys in the name, typing going on. Each choice shows on the row as it
  is made: Enter or a press outside the card and the row keeps them, Escape
  puts back what was, name and all. The pointer on a folder, its row or its
  tabs, shows it whole: they are one card in fndn's inset, a shade lighter
  than the sidebar, with the corners of a card. In the rail, each folder at
  the top is such a card with the tabs it lists, the only mark there of what
  it holds; the card comes as the sidebar folds. The rows stay where they are
  then, as close to each other: only the cards are smaller, at the top and
  bottom, so that no two touch. A folder is dragged
  by its row, with all it holds: it closes as it is taken, so that a row
  alone is carried, and opens again where it is let go. It goes between two
  rows as a tab does, into an open folder too, or over the middle of a
  folder, at its end; over a tab's middle it only goes past, and it never
  goes among the rows of a split. Escape, or letting it go beside the
  sidebar, leaves it where it was. A group is dragged the same way among the
  tabs that are not pinned, never into another group; dragged up among the
  pinned tabs, or over the middle of a folder, it becomes a folder there,
  its tabs pinned. A folder dragged down past the hairline becomes a group
  there, its tabs unpinned: the folders in it go, their tabs in the group,
  and an empty one stays among the pinned tabs. "Unpin as group" in its
  menu does the same, before the other tabs. `Ctrl+D` with the pointer on
  the row of a folder or a group, or with the sidebar's keys on it, unpins
  the folder or pins the group, in place of the tab in view. A folder is not taken
  to another space, window or the favorites by dragging.
- How folders and groups move: a folder or a group opens as one wipe down
  through what it holds, each row uncovered where it stays, and closes as
  the same wipe back up (200ms, fndn's ease-out-strong); its glyph turns
  from closed to open in a 150ms crossfade, and its caret turns (200ms). One
  that is made opens its row where the tabs were while they step in a level;
  a tab that joins or leaves one travels to its new place and level, filled
  as the sidebar is so that it covers the rows it passes, while they make
  room (200ms, ease-out-strong); one ungrouped has its tabs step out as its
  row goes; its name is changed in place. A row dragged there lands as the
  drag has it. Under reduced motion the wipes and the travel are there at
  once.
- Drop target: while the pointer carrying a tab is over the middle of a row
  it would be let go onto (its middle 60%, wherever on the tab it was taken;
  the fifths at either end land it between rows), the row alone is washed,
  nothing moving, so that a tab carried past rows moves as before; once the
  pointer has rested there 350ms, the rows show what letting it go there
  makes, before it is made, and no words say it: onto a tab, the folder or
  the group of the two, its heading ("New folder" or "New group", faint),
  then the carried tab, first where it is held, then the tab, a level in;
  onto a folder or a group, the carried tab at its end; onto a tab of a
  group, the carried tab after it. What it makes or joins is washed with the
  accent as one card, and the tab under the pointer fades, its row being in
  the list. Let go, what the rows showed is made where it stands, with
  nothing moving. The heading opens as a row does (200ms), the rows step in
  (200ms), the wash and the carried tab fade over 100ms.
- Groups: the tabs that are not pinned can be put in named groups, which are
  their folders: a group's row is a folder's heading, and opens, closes and
  is renamed as a folder is. A group has no colour of its own: as a folder,
  its card, from a click on its glyph or "Edit group…" in its menu,
  gives it an icon and a colour, which stay when
  it is pinned. A group holds tabs only. It is made with "Move to" → "New
  group" in a tab's menu (and the command "New group with tab", which has no
  key), where the tab stands; with "Group 3 tabs" in the menu of tabs picked
  together, where the first stands, all of them in their order; by letting a
  tab go onto another, a group of the two where the second stood, the tab
  let go first; or with "New group" in the sidebar's menu, which opens a new
  tab in a new group after the others. Each way, its name ("New group" until
  then) is changed at once in its row. Let go onto a tab of a group, or a
  group's row, a tab joins that group; between two of its tabs it is in it;
  past its last row, at the top. A tab opened from a tab of a group joins
  it; one the user opens goes last, in none. "Remove from group" in a
  grouped tab's menu puts it right after its group. A group's menu has
  "Rename", "Edit group…", "Pin as folder", "Ungroup" (its tabs stay where they
  are, the group goes) and "Close group", which closes its tabs with no
  question, each to be reopened as a closed tab is, in its group when that
  still stands. A group stays while one tab is left, and goes with its last.
  Its tabs sleep, are archived and close as the others do. A tab pinned out
  of a group leaves it; "Pin as folder" pins all of its tabs and makes it a
  folder after the pinned tabs, with its name, its mark and as open as it
  was, a private tab of it staying among the others (a private window has no
  "Pin as folder"). A closed group hides its tabs from the sidebar, the strip
  and the keys, but the tab in view. Moving a tab with the keys carries a
  group of one tab along with it. Groups are saved with the session, with
  their marks, and a session saved before there were groups loads as it was.
- The sidebar's menu: the other button beside the rows (under the last
  one, or on the room that pushes the spaces down) asks for "New folder"
  and "New group".
- Live folders: a folder of a space that fills itself from a site's feed.
  "New live folder" (in the command bar, the space's menu and a folder's
  menu) asks for an address: a feed's, or a site's, whose page is read for
  the feeds its head names (`<link rel="alternate">` of RSS, Atom or JSON
  Feed). The address is checked before the folder is made, and the card
  says why it is no feed's. RSS 2.0 and 1.0, Atom and JSON Feed are read
  (`browser_core::feeds`), with their CDATA, entities, relative links and
  loosely written dates. The folder lists the newest 10 posts (5 or 25 by
  choice) over the pinned tabs, as rows like asleep tabs: the post's title,
  the icon of its site, and a dot while it is unread. A site no page gave
  an icon for has one fetched, once a run and without cookies: its
  `/favicon.ico`, else the icon its feed names (Atom `icon`, RSS `image`,
  JSON Feed `favicon` or `icon`), else the one its home page names in its
  head; a picture is then kept in the profile as a page's icon is. A click
  opens the post in a new tab of the space, at the end, and marks it read;
  a middle click opens it behind. A closed folder shows how many of
  its posts are unread.
  Its menu: "Mark all as read", "Refresh", "Edit feed" (its name, address,
  how often it is fetched and how many posts it lists), "Delete". The feeds
  are fetched a few seconds after the window opens when they are due, and
  every 15 min, 30 min (the default), 1 h or 6 h after, as each folder
  says, one after another; a spinner shows on the folder being fetched. A
  feed that cannot be fetched or read leaves the posts as they were and
  puts a warning on the folder, whose tooltip says why. What is listed and
  what was read stay across starts. A private window has none; the tab
  strip layouts do not show them yet.
- Private tabs: `Ctrl+Shift+N` opens a tab that leaves nothing behind.
  Where it goes is not added to the history, the session does not keep it,
  it is not reopened once closed, and what it decides about permissions is
  not kept. What sites store for it (cookies, their storage, the cache) is
  in memory only, apart from the other tabs', shared by the private tabs
  open at one time, asleep ones too, and gone when the last of them closes. What a private
  tab opens is private too. Sites are told and refused the same as
  everywhere, and what the blocker refuses a private tab is counted for
  its page only, not in the figures that are kept. A private tab wears a
  mark in place of its site's icon, and
  the address field says "Private". What is downloaded stays, and stays
  listed. It does not hide the user from the sites they visit, nor from
  their network.
- Private windows: "New private window" (`Alt+Shift+N`) opens another
  window of the browser whose every tab is private, as a private tab is, and
  marked so. Nothing of it is kept: the session it has is not saved, and it
  is not reopened at the next start. It closes with its last tab, and there
  may be as many as the user likes. What sites store for private tabs is
  shared by those of every window, and gone when the last of them closes.
  The browser quits when its last window closes. `Ctrl+Shift+N` stays the
  private tab's, so the window takes `Alt+Shift+N` (`⌥⇧⌘N` on a Mac).
- Several windows, as in Arc: `Ctrl+N` (`⌘N`) opens a normal window a
  step down and to the right of the one in front, as large, on the space it
  shows, with the command bar open for its first tab. Every normal window
  has the same spaces, pinned tabs, favorites and folders, and a change
  made in one shows in the others at once; each has its own tabs and shows
  a space of its own. A pinned tab or favorite runs in one window at a
  time: going to it in another moves its page there as it is, and the
  window it left goes back to the tab it was on before. All of them are
  saved, and the next start opens every window that was open where it was,
  the one in front last, each with its own tabs, or with the pinned tabs
  and favorites alone when "Reopen tabs" is off. `Ctrl+Shift+Q` quits,
  every window with it (`⌘Q` on a Mac).
- Moving a tab to another window: the tab menu's "Move to" has "New
  window" and the other windows of its kind, each named after its space and
  its tab in view ("Work: GitHub"); "Move tab to new window" in the
  command bar does the first. The page goes as it is, with its history,
  what was typed in it and its downloads; what it was asking is asked
  again in the window it goes to. A pinned tab or favorite, in every window
  already, is not offered other windows in its menu: going to it there
  brings it. Tabs picked together move together. The command bar finds
  the tabs of the other windows too ("Other window"), and choosing one
  brings its window forward on it.
- Dragging a tab out of its window: past the window's edge, the window
  under the pointer shows where the tab would land, with the line a link
  dragged there shows, and takes it when it is let go; let go over no
  window of the browser, it opens a new window there, the tab under the
  pointer as it was. A window partly behind another program's window takes
  the tab only where it shows. A pinned tab or favorite stays in its window, which `Escape`
  also brings a tab back to. A private tab goes only to a private window,
  or a new one.
- On a Mac, the menu bar's File menu has "New Window" and "New Private
  Window", and its Window menu "Move Tab to New Window" and the windows
  open.
- Spaces: the tabs of a window are in spaces, each with its own pinned tabs,
  its other tabs and its active tab, under a name and a mark: an icon and,
  if the user gives it one, a colour that tints it. A window shows one space
  at a time; the sidebar and the strip list its tabs alone, and a tab the
  user opens, or a link given to the browser, goes into it. The marks stand
  at the foot of the sidebar, the one of the space shown pressed, with a
  button that makes a space. When they do not all fit, the row keeps the
  first marks and the one of the space shown, and ends with a button that
  opens the menu of all the spaces. Folded to a rail, the sidebar keeps the
  mark of the space shown. With the tabs in a strip, the strip starts with that mark,
  which opens the menu of the spaces: each space to go to, the one shown
  chosen, then "New space", "Rename space" and "Delete space". A mark is
  pressed, a space chosen, or "Next space" and "Previous space"
  run from the command bar, to go to another space: its tabs come in from
  the side it is on, and only its active tab wakes. The space left keeps its
  pages as they were. "New space" and "Rename space" ask for a name, an icon
  and a colour; "Delete space" closes the space's tabs, asking first when it
  has some, and they can be reopened as any closed tab. A window keeps its
  last space. A tab goes to another space from its menu ("Move to"), or by being
  dragged onto that space's mark in the sidebar. A tab in a split asks, in
  a small menu, whether its split goes too (it arrives there whole, laid
  out as it was) or the tab alone; dragged with `Alt`, the split goes
  without asking. `Alt+Shift+Right` and
  `Alt+Shift+Left` (`⌥⌘→` and `⌥⌘←` on a Mac, as in Arc, or `⌃⌥→` and
  `⌃⌥←`) go to the next and previous space, as Arc's `Ctrl+Alt` arrows do;
  a page that has its own use for them, as a code editor, keeps them.
  `Alt+1` to `Alt+9` (`⌃1` to `⌃9` on a Mac) go to a space by its place, as
  in Arc. New, rename and delete have no key; a mod can give them some. A private window has no spaces: its
  tabs are one set. A session saved before there were spaces comes back as
  one space.
- Favorites: a grid of site icons at the top of the sidebar, above the
  pinned tabs, the same in every space; with the tabs in a strip, they
  start the strip after the mark of the space. Each is a tab of no space:
  going to another space leaves it open as it was, and it sleeps as any
  tab does. It keeps the address it was made a favorite on, as a pinned tab
  does: closing it, or middle-clicking its icon, sends it back there,
  asleep. Its name shows when the pointer rests on it; the one in view is
  filled, as the active row is. The grid takes as many icons in a row as
  the sidebar is wide for, eight at most. A tab becomes a favorite by
  being dragged into the grid (while a tab is dragged and there is no
  favorite yet, a place for one shows), from its menu ("Add to favorites")
  or with "Toggle favorite" in the command bar. A favorite is moved by
  dragging it within the grid, and stops being one by being dragged into
  the list, where it is let go, or from its menu ("Remove from
  favorites"), which puts it in the space shown after the pinned tabs. A
  private tab is never one, and a private window shows none.
- Unread counts, as Arc and Search show them: a pinned tab or a favorite
  whose page says in its title how much waits unread shows it. Read
  (`browser_core::unread`): a count in brackets first ("(3) WhatsApp",
  "(20+) Facebook", "[3] Inbox"), a dot first for something new with no
  number ("• Discord"), "3 unread" anywhere ("Inbox · 3 unread", "(12
  unread messages)"), a count in brackets last ("Telegram (3)"), and on
  Gmail, Yahoo Mail, Outlook, Fastmail and Proton Mail a count after the
  folder's name ("Inbox (1,234) - … - Gmail"). Not read, as a count could
  be something else there: a year ("Dune (2021)"), a number in brackets in
  the middle of a title on other sites ("Untitled document (1) - Google
  Docs"), "(1/3)", "(007)", zero. A pinned tab's row shows the count at its
  end, where the pin is, in a pill of the accent (the close button
  takes its place under the pointer), and its title without it, in the first
  ink; past 99 it is "99+", and the tooltip says it in full, "Inbox · 3
  unread". A favorite's tile has the pill in its top right corner. A closed
  folder adds up what its tabs have, as a live folder does its unread posts. Something new with no number is that same dot, and in the
  rail and the tab strip, where only the icon shows, a dot over its corner
  says there is something. A tab that is not pinned shows its title as it
  is, count and all. A tab asleep keeps the count its page told last,
  in full colour though its icon is faded: no page is loaded to know more, so it is as of
  when the tab last slept, and a pinned tab closed back to its pinned
  address forgets it. Site settings turn it off for a site.
- Web panels, as Vivaldi's and Edge's: a site kept at hand beside the
  page, whatever tab is in view. "Add this site as a panel" in the command
  bar, or the **+** under the panels, adds
  the page in view. The panels' icons stand in a narrow strip on the right
  of the page; pressing one opens its panel in a column beside the page
  (400 pixels wide until its edge is dragged, from 320 to 720, the width
  kept for every panel; a double click on the edge puts it back), and
  pressing it again puts it away. The column has the page's icon and
  title, **Back**, **Reload**, **Open in new tab** and **Close panel**.
  Put away, the panel's page stays as it was, and sleeps after the time
  tabs sleep after unless it plays sound. Each icon's menu moves it up or
  down, has it ask sites for their mobile version ("Use mobile version"),
  or removes it. A link the panel opens in a new tab opens as a tab of the
  window, and one followed with `Shift` held is peeked at over the tab in
  view; what a panel's page would ask the user (permissions, dialogs,
  sign-ins) is refused. The panels are kept in the profile, and the chat
  with Claude opens beside an open panel. A private window and a mini
  window show none.
- Notes: plain text written beside the page, kept in the profile and the
  same in every space and window. The notes button stands first in the
  panels' strip (it shows once there is a note or a panel), and `Ctrl+Shift+O`
  (`Cmd+Shift+O` on macOS), "Notes" in the command bar, opens and puts
  away the notes in the column the web panels use, at their width; one of
  the two is open at a time, and the chat with Claude opens beside them.
  The list has a search field (every word typed, in a note's text or its
  page's title or address) and the notes edited last first, each with its
  first line as title, a few words of the rest, when it was edited and the
  site it was taken on. "New note" (the pencil, or the command bar) opens
  an empty one, kept from its first letter; a note emptied is not kept.
  Light Markdown (`#` headings, `-` lists, `>` quotes, links) is written
  as text and shown plain in the list. What is typed is saved within half a
  second. "Add to notes", in the menu of a selection, puts the text quoted,
  with a link to the page, into the note open in the column, or into a new
  one; "Add page to notes", in the page's menu and the command bar, puts a
  link to the page the same way. A link in a note opens in a new tab when
  pressed with `Ctrl` (`Cmd` on macOS) held, or from the chips under the
  note, which name the sites linked to; with `Shift` held it is peeked at
  instead. Delete (the bin) offers **Undo** in the list for ten seconds.
  "Export notes" (the arrow in the list's head, or the command bar) writes
  every note in one Markdown file to the downloads folder. Clearing
  browsing data leaves the notes as they are. A mini window shows none,
  and its menus add nothing to the notes.
- Separate spaces: the card of a space (new, or its mark's "Rename space")
  has a switch, "Separate sign-ins": what sites store for that space's tabs
  (cookies, site data, the cache) is then its own, so a site can be signed
  in to with one account there and another elsewhere, as Arc's profiles and
  Firefox's containers do. Its tabs reload as the switch is turned on. Turned
  off again, the user is asked first, and the space's sign-ins and site data
  are deleted; so they are with the space. A tab moved into or out of a
  separate space reloads with the sign-ins of the space it goes to, and
  says so; one with a download under way is not moved. Saved passwords,
  history and the site permissions are the same in every space.
- Sites a space claims: the same card has "Sites to open here", sites typed
  with commas between them (`github.com, figma.com`), and a tab's menu has,
  under "Move to", "Always open github.com here" (and "Stop opening
  github.com here") when the window has other spaces. A link of a claimed site that another program
  hands over, and a new tab sent to one, open in the space that claims it;
  a site claims its subdomains, and when two spaces claim the same address,
  the one that names it most closely wins, then the first. A site is
  claimed by one space at a time: claiming it moves it. Links followed
  inside a page stay where they are, and private windows are never sent
  anywhere. This is Arc's "Air Traffic Control", made simpler.
- A tab's menu: the other button on a tab, in the sidebar or in the strip,
  opens the same kind of menu for that tab, which need not be the one in
  view. It holds what is done to a tab often: copy its address, duplicate
  it, rename it; pin or unpin it, add it to favorites, split it, take it
  out of its group, and "Move to", a sub-menu with the other spaces, the
  windows, a new group (a new folder for a pinned tab), each kind under
  its heading ("Spaces", "Windows", "Group" or "Folder"), and its site
  claimed for its space; mute it while its page plays, put it to sleep; close it, or close
  every other tab that is not pinned. What cannot be done to the tab is
  not shown. What is done now and then is in the command bar: reloading,
  capturing, sharing as a QR code, adding as a panel, installing as an
  app, keeping its site awake. The tab in view is duplicated with
  `Ctrl+Shift+K` too, as in Edge.
- A key for one tab acts on the tab pointed at, as in Arc: with the pointer
  on a tab's row in the sidebar, on a favorite or on a tab of the strip,
  the keys of "Close tab", "Duplicate tab", "Rename tab", "Pin or unpin
  tab", "Toggle favorite", "Put tab to sleep", "Mute or unmute tab",
  "Unsplit view", "Reload", "Reload without cache" and "Copy page address"
  act on that tab rather than the one in view. While the sidebar's rows
  have the keys, the row wearing the ring is the one pointed at. With the
  pointer elsewhere, and from the command bar or a menu, they act on the
  tab in view. The rules are in [keyboard.md](keyboard.md).
- Picking several tabs, as in Arc and Zen: a click with `Ctrl` held (`Cmd`
  on a Mac) on a tab's row in the sidebar, or on a tab of the strip, picks
  it, or lets it go again; the first tab picked is picked with the tab in
  view. A click with `Shift` held picks the tabs from the last one clicked
  to that one, in the order the list shows them, through the open folders;
  with `Ctrl` and `Shift`, those join the tabs picked already. Neither goes
  to the tab. The tabs picked are washed with the accent, the tab in view
  among them keeping its fill. A plain click on a tab lets them all go, and
  goes to it; so does Escape, and so does going to another space. A tab
  that closes, goes to another space, becomes a favorite or is hidden in a
  folder that closes is let go; the tab in view alone is no selection. The
  favorites are not picked. Nothing of it is kept. On a tab picked with
  others:
  - Its menu is about all of them: "Copy addresses" (one a line),
    "Duplicate", "Pin" (or "Unpin" when all are pinned), "Add to
    favorites", "Open in split view", "Group 3 tabs" (or "New folder with 3
    tabs" when all are pinned; neither when they are of both kinds), "Move
    to" each other space, "Mute" (or "Unmute" when all are muted), "Put to
    sleep", "Close 3 tabs". "Open in
    split view" shows two to four tabs of one kind in a split of their
    own, in their order; more are refused with a notice. A tab that is not
    picked has its own menu, as before.
  - The keys of "Close tab", "Duplicate tab", "Pin or unpin tab", "New
    group with tab", "Toggle favorite" (which adds them), "Put tab to sleep", "Mute or unmute tab",
    "Reload", "Reload without cache" and "Copy page address" act on all of
    them when the tab they would act on, pointed at or in view, is one of
    them. "Rename tab" and "Unsplit view" stay about that tab alone.
  - Dragged, it takes the others along: they turn faint, and the tab
    carried shows how many go. Let go among the tabs, they stand together
    where it lands, in their order: next to a pinned tab they are pinned,
    in its folder, and next to another they are unpinned (a private tab is
    never pinned, and stays where it was). Let go on a space's mark, they
    all go to that space; among the favorites, they all become favorites.
    Over the page area, two to four tabs of one kind are shown in a split
    of their own, the tinted frame covering the whole area while they are
    carried; more, or tabs of both kinds, are refused with a notice. A
    selection is not let go into one pane of a split.
- Renaming a tab, as in Arc and Zen: "Rename" in a tab's menu, a double
  click on its row, or the "Rename tab" command for the tab in view. In the
  sidebar the row becomes the field, the name all selected; Enter keeps it,
  Escape leaves it as it was, and a press elsewhere keeps it. A tab with no
  row to write in (a favorite, a tab of the strip, a sidebar folded or
  hidden) is named in a small card by where it was asked for. The name
  shows in place of the page's title in the sidebar, the strip, a
  favorite's tooltip, the list `Ctrl+Tab` goes through, the window's title
  and the command bar, which finds the tab by either. It stays as the tab
  goes elsewhere, sleeps, is pinned, closed and reopened, and is kept with
  the session. "Reset name" in the menu, or a name of nothing, gives the
  page's title back.
- The session is restored on start, with its spaces and the space that was
  shown; only the active tab of that space is loaded, the others stay asleep
  until used.
- Tabs go to sleep by themselves: a tab not seen for an hour has its page
  closed, which gives back the memory it held, and stays in its place, its
  name dimmed, until it is gone to and loads again. How long, or never, is
  set in Settings, under General. The tab in view never sleeps; a tab in a
  space left counts from when it was last seen. A tab stays awake while its
  page plays sound, uses the camera, the microphone or the screen, downloads,
  waits on the user for a dialog, a sign-in or a permission, or would ask
  before it is left, having been given something to lose: it is looked at
  again later. A tab known to sound (see Sound and video) stays awake
  without asking; otherwise the page is asked, as its tab is due, whether
  anything in it plays, in its frames from other sites too, and one that
  cannot be told about stays awake. A built-in page has nothing to give back
  and stays as it is. A private tab sleeps as the others do, and finds what
  sites stored for it as it wakes: that is kept while there is a private
  tab, awake or asleep. "Put tab to sleep", in the command bar or a tab's
  menu, puts one to sleep at once; the tab in view goes to the one after it
  first. One that would lose something stays awake, and says so.
- A site can be kept awake: "Keep tabs awake" in its site settings, or
  "Keep this site awake" in the command bar, for the site of the tab in
  view (run again, it lets the site sleep).
  Its tabs then never go to sleep by themselves, in any space or window;
  the user can still put one to sleep, and one asleep wakes as any other
  when it is gone to. It is kept with the site's other settings, in the
  profile; a private tab's site is not kept awake.
- Tabs are archived by themselves: a tab not seen for as long as Settings →
  General → "Archive tabs after" says (never, 12 hours, a day, a week or a
  month) is closed and kept in the archive. A new profile archives after a
  week, as Arc does after its 12 hours by default but less eagerly, since a
  tab archived is out of sight; a profile from before the setting existed
  keeps never, so no one's tabs close behind their back after an update.
  Time counts by the clock, so a tab left a week when the browser was shut
  goes at the next start. Pinned tabs, favorites, the active tab of each
  space, private tabs, and tabs that would stay awake rather than sleep
  (sound, a download, typed text, a dialog) are never archived; a page
  that cannot be asked waits, as for sleep. "Archived tabs" (in the command
  bar, the history page, or at `about:archive`) lists them by day, with
  the tabs closed by hand too, marked "Closed", searched by name or
  address. Each is restored, into the space it was in or the one shown if
  that space is gone, or forgotten; the whole archive is cleared at once,
  after asking. It keeps 30 days and 500 tabs at most.
- Peek: a link clicked with `Shift` held, a link the pointer rests on
  while `Shift` is pressed and held for a moment (as in Arc), or "Peek at
  link" in the page's menu, opens in a card over the page it is on, which stays in view around
  the card, dimmed. The card names the page and its site, and has a button
  that makes a tab of it (`Ctrl+O`) and one that closes it (Escape, or
  `Ctrl+W`); a press beside the card closes it too. A page in a peek that
  has its own use for Escape or `Ctrl+O` keeps it: the key is the browser's
  when the page made nothing of it. Kept, the peek becomes a tab next to
  the one it was over, with the page as it was: nothing loads again.
  While a peek is there it is the page in view: it has the keyboard, the
  address field shows its address, and back, forward, reload, zoom, find,
  print, the blocker's panel, what the page asks and its menu are its own.
  A link followed in it is followed in it, with `Shift` held too.
  The page under it takes neither the pointer nor the keys; what it asks
  waits until the peek is gone, as in a tab that is not in view. A tab has
  one peek at a time, which stays with it: another tab is in view without
  it, and it is there again when its tab is gone back to. Closing the tab
  closes its peek. A peek over a private tab is private. A peek is not
  kept with the session, nor reopened once closed; a page that says that
  what was done in it may be lost has the user asked before it closes, as
  in a tab.
- The address of the link under the pointer, or reached with Tab, is
  told in a small pill at the bottom left corner of the page, cut short
  when too long, without `https://`. It fades in as a tooltip does and out
  faster once the pointer leaves the link, and takes no pointer itself.
- Split view: two tabs to four in the page area, as in Arc, in a row, in a
  column, or four in a grid of two rows of two. "Open in split view" in a
  tab's menu shows that tab at the end of the split in view, or on the
  right of the tab in view; "Split with new tab" in the menu of the tab in
  view, or the "Split view" command (`Alt+Shift+V`), shows a new tab there,
  with the command bar open in it. The bar offers the tabs of the space
  that can go in that pane first ("Put in split view"; not the tabs
  already in the split, the favorites, nor the tabs of the other kind,
  pinned or not), and narrows them as the user types: choosing one puts
  it in the pane, and the new tab goes, leaving nothing to reopen. A tab
  of another split leaves it. Typing an address or a search opens it in
  the new tab as before. A tab dragged from the sidebar or the
  tab strip over the page joins the tabs in view, as in Arc and Zen, by
  the edge of the pane it is let go nearest: over a page alone, at its
  side from the left or the right, over or under it from the top or the
  bottom; over a pane of a split, beside that pane on that side, along
  the split's line (the left or right half of a pane in a row, the top or
  bottom of one in a column), or at that end of the split across it. A
  fourth tab let go across a line of three makes the grid. A tab of the
  split moves to where it is let go, and in a grid changes places with
  the pane it is let go on; a tab of another split leaves it. While it is
  carried, a tinted frame shows where its pane would be, gliding from
  place to place (only fading with reduced motion). Where it cannot join
  nothing is shown, and letting it go there says why: the split is full,
  a favorite can't be split, a tab of another space or of the other kind
  (pinned or not) can't join. Two open from the tab that
  was alone, and close back to one, in one move; each page is put in its
  place once its frame is there. A divider between each two panes resizes
  them, down to a size a page can still be read in, and a double click on
  it shares the room evenly again; in a grid one divider moves both
  columns and one both rows. One pane is the one the user is on, ringed:
  the keys, the address field, zoom, find, the commands and a peek are its
  own, and a press in another pane moves there. Going to any of its tabs
  shows them all; going to another tab leaves the split as it is. They
  stand together in the sidebar and the tab strip, framed as one, in the
  order of their panes. In the sidebar, a tab of the split dragged to
  another place among its rows moves its pane there, with its size; a tab
  of the space dragged in between two of them, or to either end of them
  leaning towards them, joins the split there, a tab of another split
  leaving it: the empty place where it would land opens inside the frame,
  and the frame closes up again when it is carried back out. A split that
  is full keeps its frame shut, and a tab let go over it lands before or
  after it, by the end nearer. A tab of the split dragged out of its rows
  leaves it, the others staying together while they are two or more; the
  tab the user is on stays the one they are on. Among the pinned tabs, the
  middle of a split's row still makes a folder, as any pinned row's does.
  A tab of a split that is closed and reopened goes back in it, beside the
  tab it stood by, or makes the split again with that tab when the split
  ended.
  With `Alt` (`⌥` on a Mac) held, the drag moves the whole split instead,
  as dragging in the tab strip and "Move tab earlier" and "Move tab later"
  do. "Remove from split view" in the menu of a tab of a split of
  three or more takes that tab out and leaves the others together, a grid
  becoming a row; "Unsplit view" in the menu of any, or the "Unsplit view"
  command (`Alt+Shift+U`), shows them one at a time again. Closing one,
  putting it to sleep or moving it to another space takes it out the same
  way. A split is of pinned tabs or of others, not both. It is kept with
  the session, with its arrangement and the share of each pane, unless one
  is private; a version that knows no grid shows one as a row. A private
  window splits its tabs too.

## The command bar, the new tab page and the history

- A command bar on Arc's chords (`Ctrl+T` for a new tab, `Ctrl+L` on the
  current address) that opens addresses, searches, switches to open tabs,
  returns to visited pages and runs the commands it is given the name of.
  Bangs such as `!w`, `!gh`, `!mdn` are resolved locally. A bang typed
  first becomes a chip with its engine's name once a space follows it;
  `Backspace` at the start of the text takes it away.
- The name of a site is completed as it is typed: `gi` becomes `github.com`,
  the rest of the name selected, and `Enter` goes there. The search for what
  was typed is the next row. Typing on goes over the rest, `Backspace` takes
  it away and puts the search first again, `Right` or `End` keeps it. The
  sites are those of the history gone to twice or more, the one gone to most
  first, at the address they were gone to (with `www.`, without encryption).
  A name typed whole, a pasted text and what follows the name of a site are
  not completed.
- Searching with an image: pasted in the command bar, or dropped on it, on
  the new tab page's field or on the address field, from the file manager,
  a page or another program. It stands in the field as a chip, with a way to
  take it away; words can be added where the engine takes both, and `Enter`
  searches. When the engine takes no image, the bar says so and lists those
  that do, for this search only. Google (Lens) and Bing are the engines Navi
  comes with that take one. A photo of a phone (HEIC) is read on a Mac.
- What was closed, in the command bar, as in Chrome and Arc: with nothing
  typed it lists first the windows closed while another stayed open
  ("Window · 4 tabs", its spaces' names beside it), then the
  last tabs closed in the window, three rows at most, each marked
  "Recently closed". What is typed finds
  them too, after the open tabs: a tab by its name, title or address, a
  window by "window" or its spaces' names. Choosing one reopens that one,
  where it was, as `Ctrl+Shift+T` reopens the last. A private window keeps
  none of its closed tabs, so none is ever offered.
- A command palette (`Ctrl+Shift+P`): the command bar listing every command
  with its chord, the browser's first, then those the mods give and the
  entries they add, each with its mod's name, found by its title, its
  words or its mod's name. A mod's command that no view of that mod runs
  in the window is listed disabled, "Not running".
- The command bar and the palette find the sections of the settings by
  name, and the settings people look for by theirs or by a few words
  ("keyboard", "theme", "dark mode", "clear on quit", "default browser",
  "claude helpers", "api key", "dns"): the row opens the settings on that section,
  scrolled to the card the setting is in. A mini window has the main
  window in front show them. The words are kept in one table,
  `crates/core/src/settings_sections.rs`.
- Search suggestions, off until the user turns them on in the settings: the
  command bar then lists, after its own rows, the searches that the chosen
  search engine suggests for what is typed (DuckDuckGo, Google and Wikipedia
  have some). What is typed is sent to that engine while it is typed, a
  moment after the last key, without the user's cookies, and without a
  trace in the cache. A search with a bang is sent to the site the bang
  names, once a space follows the bang, and only if that site gives
  suggestions at an address of its own. An address, a text with a path or
  a mail address in it and what is typed in a private tab are never sent. The searches already listed that still complete the text stay
  until the engine answers for it, so the list does not empty at each key.
- A new tab page with the sites visited most.
- A history page (`Ctrl+H`): the pages visited, the last first, searched by
  word and narrowed to a period. A row's menu removes its page, or forgets
  its whole site. It links to the archived tabs, and to clearing browsing
  data. Above, while nothing is searched, "Recently closed" lists the last
  five tabs closed in that window and the windows closed while another
  stayed open ("Window · 4 tabs", with its spaces' names),
  each reopened with a click.
- Reopening a closed window: a normal window closed while another window
  stays open is kept, ten at most, the tabs of the oldest going to the
  archive past that, and across a restart. `Ctrl+Shift+T` reopens what was
  closed last, a tab of the window or a window; the command bar and the
  history page list every closed window. A window comes back whole, where it
  was: its tabs, the space it showed. A window with no tab of its own is
  not kept: nothing of it is lost. With no normal window open, one asked
  for (a link from another program, "Open in space" of a mini window) is the
  last closed. Private, mini and app windows are never kept.
- Saved sessions, as in Vivaldi or OneTab: "Save tabs as session…" in the
  command bar saves the tabs of the space shown, or of every space when
  "All spaces" is chosen, under a name (the space's name and the day,
  "Space 1 · 18 Dec", to keep or type over), closing them after when "Close
  tabs after saving" is ticked. Pinned tabs, favorites, private tabs and
  built-in pages are not saved. "Open session…" lists the sessions, the
  last saved first, with their tab count and when they were saved, to open
  one in a new space (a space per space saved) or in the space shown, its
  tabs asleep but the first; or to delete one, after asking. `about:sessions`
  ("Saved sessions" in the command bar) shows them with their tabs, to open,
  rename or delete: "Rename" turns the card's title into a field, Enter or
  a click away keeps the name typed, Escape leaves it as it was. They are kept in the profile's `sessions.json`, written at
  once, and clearing browsing data leaves them, as bookmarks are left. A
  private window can open one among its tabs, but saves none.
- Clear browsing data (`Ctrl+Shift+Delete`, `Cmd+Shift+Backspace` on
  macOS, also from the command bar, Settings → Privacy and the history
  page): a dialog with a time range (the last hour, day, week, 4 weeks, all
  time) and what to clear: the history (with the archived tabs and what the
  address field completes from), cookies and site data, cached images and
  files (always all of them), the downloads list (not the files), site
  permissions. In a window with separate spaces, it clears what sites
  stored in every space or in one. It stays up until the engine is done,
  then says so over the page. What each deletes is in
  [privacy.md](privacy.md#clearing-browsing-data).
- Forget this site, from the command bar, a history row's menu or the site
  settings card: after asking, its history, permissions, site settings,
  cookies and site data go, in every space.
- Clear on quit, in Settings → Privacy, off unless turned on: the cookies
  and site data, the history, or both, cleared each time the browser quits,
  and at the next start if it did not get to.

## Blocking and privacy

- Ads and trackers are blocked from the first start: requests that EasyList
  and EasyPrivacy name are refused before they leave the computer, and the
  places they would have had in a page are hidden. Annoyances (cookie notices,
  newsletter prompts, social buttons) can be blocked too, and one more list
  followed for the sites of another language.
- The address field says how many requests were refused on the page. Its
  panel counts them by category and has switches for the site: block nothing
  here, or let one category through.
- The settings show what was refused over time: the total, the share of each
  category, the last 30 days and the sites refused most. The count is kept on
  the computer and names who was refused, never the pages visited. Starting
  it over asks first.
- Sites are told less than Chromium tells them when left as it comes. Every
  request says the user does not want their data sold or shared (Global
  Privacy Control). Third-party cookies are refused; a switch in the settings
  gives them back. What a link carries to say who followed it (`utm_source`,
  `fbclid`, `gclid` and the like) is taken out of the address before the
  page is asked for. WebRTC names no address of the local network, nothing is
  connected to or fetched ahead of the user, and the reports a site asks the
  browser to send it in the background are not sent. See [privacy.md](privacy.md)
  for what it rests on, what was watched working and what it leaves out.
- Always use secure connections, in the privacy settings, off unless the
  user turns it on. An address that starts with `http:` is always tried
  over HTTPS first; with this on, a site of the internet that cannot be
  reached that way is not loaded over HTTP. Its page says so, and its
  details let the user go on to it, which holds for that site until the
  browser quits. Devices of the local network (addresses in numbers, names
  of one word, `.local`, `.lan`, `.box` and the like) load either way.
- Secure DNS, in the privacy settings. Left on Automatic, names are looked
  up as Chromium does: through the network's name servers, over HTTPS when
  they are known to answer over it. Chosen, one server is always asked, over
  HTTPS: Cloudflare, Quad9, Mullvad, Google, or another whose address the
  user types, which is checked before it is taken. The network can then
  neither read nor change the names looked up; when the server cannot be
  reached, pages do not load rather than fall back to the network's servers.
  The choice holds at once, for the pages already open too.

## In a page

- Find in page (`Ctrl+F`): a bar over the page's corner that marks the text
  as it is typed, says how many times it is there and steps through the
  places (`Enter`, `F3` or `Ctrl+G`; with `Shift`, backwards). A page that
  has its own use for `Ctrl+F` or `Ctrl+G` keeps it.
- Full screen: a page that asks for the whole screen, as a video does, gets
  it: the window fills the screen and shows the page alone. Escape gives it
  back, and so does going to another tab. `F11` gives the screen to what is
  in view without the page asking, for as long as the user likes: the tabs
  change under it, the command bar and the find bar open over it, and
  `F11` gives the screen back, from a page that took it too.
- The page's menu: the other button of the pointer on a page opens the
  browser's own menu where the pointer is, with what can be done there. On a
  link: open it in a new tab, peek at it, download it, copy its address. On
  an image: search it on the engine for images, or on one picked when the
  user's takes none, open it, save it, copy it, copy its address. On selected text: copy it,
  or search for it. In a field: cut, copy, paste, select all. Elsewhere:
  back, forward, reload, print. Always: inspect what was pointed at in the
  developer tools.
- Spelling: a word the system's spelling checker does not know is
  underlined in the fields of a page, and the page's menu asked on it
  offers the words it may have been meant as, written in its place when
  chosen, and to add the word to the dictionary. The words are checked on
  the computer: none is sent anywhere. Spelling is checked in the languages
  of the system, or in English alone: see the languages below.
- Reader view: a page that has an article, as Readability judges it, gets
  a button in the address field; it, the **Reader view** command, or
  `Alt+Shift+R` (`⌘⌥R` on a Mac) shows the article alone over the page: its
  site, title, author and the minutes it takes to read, then its text and
  pictures. Its bar sets the font (sans or serif), the size, the width of
  the lines and the colours (light, sepia, dark, or as the browser is);
  what is set there is kept for every page. In a page too narrow for the
  bar's row (a split, a small window), the size stays in the bar and the
  rest goes into the menu of its "…" button. Escape, Close, the button or
  the command again leave it. The address and the history stay the page's,
  and going to another page leaves it too.
- Translate: a page in a language the user does not read (see the languages
  below) gets a quiet button in the address field, beside reader view's. It
  opens a small panel: **Translate** puts the page in the user's first
  language in place, keeping its links and layout, and **Show original**
  puts it back. Text comes translated as it scrolls into view, and so does
  what the page adds later. The first time from a language, its model
  downloads from Mozilla (about 25 MB from French), with the button's ring
  showing how far; after that it works offline. It is all done on the
  computer, with Firefox's engine and models: no text of the page is sent
  anywhere. Two languages that are not English go through English. The
  panel's switches keep, for the page's language on its site, **Always
  translate** (as it loads) or **Never translate** (the button goes); a
  private tab translates but keeps neither. The **Translate page** command
  does the same from the command bar, offered or not. The language is the
  one the page names, checked against its text, or the one its text plainly
  is. Settings > General > Translation turns the button off, lists the
  languages downloaded with their size and deletes them, and lists the
  sites' choices. See `docs/adr/0004-translation-on-device.md`.
- Restyle this site: the command opens a panel over the page's corner that
  changes how the site looks, without code. **Hide parts** picks parts of
  the page under the pointer, outlined with their name, and each click
  hides one, until **Done** or Escape; the hidden parts are listed, latest
  first, each with a button that shows it again. The colours can be the
  site's, dark, sepia or of more contrast, with a tint of eight hues; the
  font sans, serif or mono, at 70 % to 200 %. **Edit CSS** opens the
  site's stylesheet in the system's editor for CSS. Each change shows at
  once and is kept as a mod of the user's, `restyle-<site>`, which the
  panel's switch turns off, **Share** saves as a `.zip` in the downloads,
  and the bin deletes. A restyle covers the site's subdomains, as any
  mod's styles do.
- Capture: the **Capture page** command, or `Ctrl+Shift+S` (`⌘⇧S` on a
  Mac), lays a layer over the page, dimmed, with a
  crosshair: dragging over it marks an area, with its size in pixels beside
  it, which is captured when the button is let go. The bar at its top
  captures what of the page is in view, or the whole page from its top,
  cut at 16384 pixels; Escape or its close button leaves without a picture.
  A picture has the screen's pixels, at the page's zoom. It is shown in a
  card at the page's corner: **Save** keeps it as a PNG in the Downloads
  folder, listed with the downloads, then **Show** finds it in its folder;
  **Copy** puts it on the clipboard. Nothing is kept of a picture that is
  not saved, and one saved from a private tab is not listed.
- Share as QR code: the command shows the
  page's address as a QR code in a card at the page's corner, the address
  under it; **Save image** keeps it as a PNG in the Downloads folder. Only a
  web address (`http` or `https`) is shared so, and one too long for a
  code is told so.
- `Ctrl+Shift+C` copies the address of the page. That, and a page's new zoom,
  is told for a moment over the page's corner.
- `Ctrl+U` opens the source of the page, or of a file, in a tab next to it.
  The source is at an address of its own (`view-source:` before the page's),
  which the session restores and the history does not keep.
- The usual keys while a page has the keyboard: close, reopen, next and
  previous tab, tab by number, back, forward, reload, zoom, print, developer
  tools. A page that has its own use for `Ctrl+S`, `Ctrl+P`, `Ctrl+D`,
  `Ctrl+U`, `Ctrl+O`, `Ctrl+Shift+K`, `Ctrl+Shift+S`, Escape or the keys
  that find keeps it. Every key is listed in [keyboard.md](keyboard.md),
  with where it comes from.
  While a page loads, the button that reloads stops it instead; on a Mac
  `⌘.` stops it too. A PC has no key for it: Escape closes the peek.
- A PC gives with `Alt+Shift` what a Mac gives with `⌃⌥` (split view,
  picture in picture) and what Arc gives with `Ctrl+Alt` (the arrows that
  go from tab to tab and space to space): `Ctrl+Alt` is `AltGr` on many
  keyboards. On AZERTY the number row's keys give `Ctrl+1` to `Ctrl+9` as
  their digits.
- Everything works without a mouse. `F6` and `Shift+F6` give the keys to
  the next or previous area (the page, the sidebar's rows, the address);
  `Alt+Shift+T` (`⌘⌥S` on a Mac) gives them to the sidebar. There the
  arrows go from row to row, into and out of folders, Enter opens, Delete
  closes a tab, F2 renames, Shift+F10 or the menu key opens the row's menu.
  Tab goes through the controls of a built-in page, a panel or a card,
  which wear the focus ring. See [keyboard.md](keyboard.md).

## Sound and video

- A tab whose page sounds has a speaker beside its title in the sidebar;
  pressing it mutes the tab, and the speaker is struck through for as long
  as the tab is muted, sound or not. "Mute or unmute tab" in the command
  bar (`Ctrl+Shift+M`, `⌘⇧M` on a Mac, as in Arc) and "Mute" or "Unmute"
  in a tab's menu do the same. A page that has its own use for the key, as
  a call muting its microphone, keeps it. The page plays on, unaware: it is
  its sound that is not heard. A tab stays muted as it goes from page to
  page, and as it sleeps and wakes; not from one start to the next.
- What sounds is told two ways. Each document of a page, in every frame,
  says what its audio and video elements do, as they play, pause, end or
  change their volume. And Chromium says when a page begins to be heard,
  whatever plays it (Web Audio, a call, an element outside the document),
  though not when that ends: such a page, whose elements say nothing of
  sound, is looked in every three seconds until it is found silent. Pages
  in Chrome's style, as extensions need on Windows, are not told of by
  Chromium: what plays there outside the elements of the documents is seen
  only when the tab is due to sleep.
- At the foot of the sidebar, over the spaces, a row shows what plays in a
  tab out of view: its icon, what plays and by whom as the page names it
  (or the page's title and its site), a button that plays or pauses it and
  one that mutes the tab. The rest of the row goes to the tab, in whichever
  space it is. The row is for the tab where something last began to play,
  stays while what played is paused partway, and goes when the tab is gone
  to, when what played ends or when its page goes.
- Picture in picture: a page's own button works, and the video plays on in
  a window of its own over the others. "Picture in picture" in the command
  bar, or `Alt+Shift+P` (`⌃⌥P` on a Mac), does it for the page in view,
  with no button of the page: the largest
  video that plays, in the page or in a frame of the page's site (a video
  embedded from another site is out of reach). The command run again, or
  the window's own button, brings it back.
- "Picture in picture on leave", in Settings under General, off unless the
  user turns it on: a video that plays goes into picture in picture when
  its tab is left, and comes back when the tab is gone back to, as in Arc.
  A video the page put there itself is left there.
- The keys of the keyboard that play and pause, and the system's own media
  controls (on Windows, the panel that shows over the volume), work as in
  Chrome: Chromium tells the system what plays, with the title and the
  artist the page names, and hears those keys.

## What a page asks the user

- Permissions: a page that wants the camera, the microphone, the screen, the
  user's location, notifications or the clipboard has the user asked, in a
  prompt over the page's corner that does not stop them from going on with
  the page. Allowed or refused, the answer is kept for the site, in
  `permissions.json` in the profile; "Not now" refuses this once. Nothing is
  granted that the user did not allow. `Alt+Shift+A` brings the keys to the
  prompt, where Tab and the arrows go from one answer to the next, Enter
  gives it and Escape puts the question off. The settings list the sites
  with what was decided for each, and forget it for one site or for all of
  them: the site then asks again. Forgetting it for all of them asks first.
- Notifications: a page allowed to show notifications has them shown as
  the system's own, on Windows a toast with the page's title and text and
  the site under them. A newer one of the same site and tag takes the
  place of the one before, and one the page closes goes. A click on it
  brings the window and the tab forward, and the page hears the click. A
  site the user blocked shows none. The notifications of service workers,
  and every one on macOS, are still Chromium's own small window.
- Site settings: the glyph at the start of the address field (the lock, or
  the globe) opens a card for the site of the page in view, also run as
  "Site settings" from the command bar. It shows the page's zoom, which
  Chromium keeps for each host in the profile, with a button back to 100%;
  JavaScript on or off and pop-ups allowed or blocked, Chromium's own
  settings, set for the site's origins in every request context the pages
  use; autoplay, "Block sound" (Chromium's rule: what plays by itself
  starts muted) or "Block" (nothing starts before the user interacts with
  the page, by a script run in each document of the site); whether its
  tabs are kept awake (see the tabs that sleep); the unread count on its
  pinned tabs and favorites, on or off; and Ask, Allow
  or Block for notifications, the camera, the microphone and the location,
  the decisions the prompt keeps. A change to JavaScript, pop-ups or
  autoplay loads the page again. "Clear site data" asks once more in place,
  then clears the site's cookies, storage, caches and workers, in every
  space, and loads the page again once it is done; "Forget this site" goes
  further (see above). The choices are kept in `site-settings.json` in the profile;
  Settings → Privacy lists every site with settings of its own, unfolds
  each to change them, and resets one site or all of them.
- Signing in: a site that will not answer before the user says who they are
  (HTTP authentication), or a proxy on the way to it, has them asked for a
  name and a password, in a prompt over the same corner of the page. The
  header names who asks. The password is hidden as it is typed, and a line
  under it warns when it would be sent without encryption. The keys are in
  the prompt when it comes: Tab goes from the name to the password and on
  to the buttons, Enter signs in, Escape gives nothing, and `Alt+Shift+A`
  hands the keys to the page and back. The logins saved for the site are
  listed over the fields: a press, or Down, Up and Enter from a field,
  writes one in them, and the user signs in. Once the site takes what was
  given, it is offered to be saved as from a page (see Passwords). A proxy
  has no logins, and what it was given is not kept between runs.
- What a page says and asks through the browser (`alert`, `confirm`,
  `prompt`, and the question before a page with unsaved work is left or
  reloaded) is put to the user in a prompt of the browser's own, over that
  same corner, under the name of the site that speaks. The page waits, so
  the keys are in the prompt when it comes: Enter agrees, Escape does not,
  and a line to type in has what the page suggests selected. A page is not
  let to choose the words of the question before it is left. What a page in
  another tab says waits until the user goes to it. A tab whose page has
  unsaved work asks before it closes too, and comes into view to ask; a
  page that closes itself takes its tab with it. Closing the browser asks
  the same of every page: it goes once each has closed, and stays if the
  user stays on one, with the tabs of the pages that closed for it kept,
  to load again when gone to. Before that, a download still in progress
  has the user asked whether to quit all the same: it stops with the
  browser, and can be resumed from the downloads at the next start. A page that asks again can be stopped from asking, with a
  checkbox in its prompt: what it asks after that is answered for it, as
  not agreed to, until the tab loads a page anew.
- A link for another program (`mailto:`, a call, a meeting, an editor) is
  never opened behind the user's back. The browser asks first, in the same
  prompt, naming the program the system has for it and showing the link;
  with no program for it, it says so. The prompt offers to always open
  links of that kind (every `zoommtg:` link, say): ticked when the link is
  opened, those links open without asking from then on, until the choice is
  forgotten in the settings, under Privacy. A refusal is never remembered.
  A page that goes to such a link by itself is heard once, until it is
  loaded anew. Some schemes are never handed to the system, as those that
  reach into Windows itself. The program is named on Windows only so far.

## Passwords

Logins are kept in three places, each a row of the Passwords page
(`about:passwords`, the command "Passwords"): on this device, encrypted in
the profile, always there; and in the user's password manager, 1Password or
Bitwarden, or both, connected there and reached through the tool each
publishes for the command line, `op` and `bw`. Connect and Unlock open a dialog that
asks for what the manager needs, then for a code when the manager asks for
one: nothing goes through a terminal. The settings change only once the
user is signed in. The dialog closes with Escape, Cancel or its close
button, which stop the tool, and not with a click outside it.

The tools, and the agents for the chat, are found where the user's
terminal finds them. On macOS an application opened from the Dock or the
Finder is given only the system's folders, so Navi asks the user's login
shell (`$SHELL -ilc`) for its `PATH` once as it starts, away from the
window, and runs the tools with it: a `bw` installed through npm under nvm
finds its `node`. The shell has `NAVI_READING_PATH=1` set, for startup files
that would rather skip slow work then. A shell that fails or takes more
than five seconds leaves Navi's own `PATH`, with `/opt/homebrew/bin`,
`/usr/local/bin`, `~/.local/bin`, `~/.volta/bin`, `~/.asdf/shims` and
`~/.cargo/bin` after it. On Windows every program gets the user's `PATH`,
and Navi's own is used.

- 1Password: through `op`. The dialog asks for the account's sign-in
  address, email, Secret Key and password the first time, and for the
  password after that; the session `op` answers with stays in memory, goes
  to each run in `OP_SESSION`, and when it runs out 1Password shows as
  locked. With "Integrate with 1Password CLI" on in the 1Password app, the
  dialog waits for the app to approve instead (Windows Hello, Touch ID or
  the system's password). The user picks the account and the vault new
  logins go to; only their ids are kept, in `settings.json`. Nothing is
  asked as Navi starts.
- Bitwarden: through `bw`. The user signs in or unlocks on the Passwords
  page with their master password, which goes to the tool in a variable of
  its environment and is wiped once given. The session key `bw` answers
  with stays in memory until the user locks Bitwarden, disconnects it, or
  quits, and goes to each run in `BW_SESSION`, never on the command line.
  Bitwarden is fetched from its server on unlock and every ten minutes while
  unlocked. When Bitwarden asks for a code of two-step login, or the one it
  emails to sign in from a new device, the dialog asks for it and it goes
  to the tool on its input. An account with several two-step methods is
  not supported yet: the dialog says so. Logins that ask for the master
  password again are left out.
- On this device: `passwords.vault` in the profile, the logins as JSON
  sealed with XChaCha20-Poly1305 under a key of 256 random bits that the
  system keeps (the Credential Manager of the user's account on Windows,
  their keychain on macOS, under "Navi password store" and the profile's
  folder). The file is written whole, in one step, at each change. One that
  cannot be decrypted is set aside beside it (`passwords.vault.unreadable-…`),
  never overwritten, and the page offers to delete those copies. The file
  older versions kept is this one: its logins are there.
- A login on this device holds one or several websites, a name, a username,
  a password, the key of its one-time codes, a note, and the passwords it
  had before (the last 20, each with the day it was replaced). "Add login"
  makes one by hand, with a strong password if asked. Logins saved for one
  site are offered on another that Apple's list says shares its accounts
  (`vendor/password-manager-resources`), apart, both being encrypted.
- Asking who it is: a login on this device opens, and its passwords and
  codes are shown and copied, once the system confirmed the user (Touch ID,
  Apple Watch or the account's password on macOS, Windows Hello on
  Windows). That holds for five minutes, and ends sooner when the screen
  locks, the page is opened anew or the window closes; a login left open
  closes then, or hides what is secret if it has changes not saved. An
  export always asks. Filling does not ask. Where the system cannot ask,
  the browser does, in a dialog of its own.
- Password health: the passwords on this device found in a breach (see
  [privacy.md](privacy.md#passwords-found-in-breaches)), used for several
  sites that are not one account, or easy to guess (zxcvbn, 2 of 4 or
  less). "Change password" opens the page the site has for it, or the site.
  Each can be dismissed, and brought back.
- Deleted logins stay in Recently deleted for 30 days, to restore.
- "Move to…" saves a login in 1Password or Bitwarden, when one is unlocked,
  with its websites, note and key of codes, then puts it in Recently
  deleted. Earlier passwords are not moved.
- Not saved yet: passwords made for a site and not saved with a login are
  listed for 30 days, to save or discard.
- The list goes by site, the logins of one site together, or by the last
  used, known for the logins on this device. The search looks at names,
  usernames and every website.
- Importing: "Import…" says how to export logins from each browser and
  password manager, then reads the file chosen (a table of comma-separated
  values: Chrome, Edge, Arc, Firefox, Safari, Bitwarden, 1Password, Proton
  Pass, LastPass, Dashlane, Keeper). No other program's own files are read.
  It adds its logins to this device, with their names, notes and keys of
  one-time codes where the file has them. A login saved
  already under the same name for the same origin is left as it is. The
  page says what was added, and to delete the file.
- Exporting: "Export…" says first that the file holds every password on
  this device in the clear, then asks where to write it (`Passwords.csv`
  in the user's downloads folder by default), readable by the user alone on
  macOS. Its columns are Chrome's (`name`, `url`, `username`, `password`,
  `note`), which every other browser and password manager imports, then
  `totp`; Navi reads it back whole.
- One-time codes: a login on this device may hold the key a site gives to
  turn on two-step sign-in, as text in base 32 or as an `otpauth://totp/`
  address (SHA-1, SHA-256 or SHA-512, 6 to 8 digits, any period); codes
  counted by use (HOTP) and Steam's are not supported. The page shows the
  code of the moment and the seconds left, to copy. When the user goes into
  a field that asks for a code (`autocomplete="one-time-code"`, a field
  named like one, with no password in its form, and not a card's, or a row
  of 4 to 8 boxes of one character that says it is for one or takes digits
  and says nothing else), the list under it offers the codes ("Code for
  ada") of the logins of its origin that may have one; the
  one chosen has its code made, or asked of its manager (`op item get
  --otp`, `bw get totp`), and written in the field as typing would, or one
  digit a box in a row of boxes of one character. "Fill password" does the
  same in such a field.
- What Navi keeps in memory is what each manager lists without passwords:
  ids, titles, names and addresses. The password of a login is asked for as
  it is filled, given to the page, and dropped. Secrets go to the tools on
  their input or in their environment, never among their arguments.
- Filling: when the user goes into the name or password field of a login
  form with a press or a key, the list of logins for its origin opens under
  the field, each with its manager; choosing one fills both fields as typing
  would, so the page's scripts hear it. The field keeps the keyboard: Down
  and Up move through the list, Enter fills with the login highlighted,
  Escape closes it; with none highlighted, Enter is the page's. A locked
  manager has one row, "Unlock 1Password" or "Unlock Bitwarden": 1Password
  asks its app again; Bitwarden opens the Passwords page for the master
  password. Nothing is filled without the user choosing. A frame of another
  origin inside the page is filled only with the logins of its own origin.
  The command "Fill password" (`fill-password`, `Ctrl+Shift+L` as in
  Bitwarden) fills the field the user was last in with the one login there
  is, or opens the list. A page that has its own use for the key keeps it.
- Strong passwords: in an empty field for a new password (`autocomplete=
  "new-password"`, or a form that signs up or changes a password), the list
  offers one, shown whole, and "Suggest another". It has the form Safari's
  have: 20 characters, three groups of six with a capital and a digit, 71
  bits; or the strongest the site takes, from its `passwordrules`, then
  Apple's list of what sites ask (`vendor/password-manager-resources`), then
  its `pattern`, and always its `minlength` and `maxlength`. It is kept
  encrypted on this device before it is written in the page, in the field
  that asks for it again too, and as the user edits it there. One whose form
  failed, or that the user did not save, is offered as "Unsaved password" on
  the site for 30 days, then dropped; saving the login of the same name
  drops it too. None is offered in a private tab, on a site never
  saved on, or with "Offer to save passwords" off.
- A sign-in in two steps: the name is filled on the first page, and the
  password on the second. The name given is remembered for five minutes in
  its tab, for the logins of the same site: its login comes first in the
  second list, and what is saved has it.
- Logins match by the origin the browser saw the form at (scheme, host and
  port), never by what the page says it is. Those kept for other hosts of
  the same site (`accounts.example.com` for `example.com`, as the public
  suffix list says) are offered apart, and never filled but by the user's
  choice. A login kept for HTTPS is never offered on plain HTTP.
- Saving: when the user signs in, signs up or changes a password, and the
  site takes it, a prompt over the page's corner offers to save it in the manager, naming
  it ("1Password · Private"), with a choice between the two when both are
  connected. The site took it when the form goes from the page, or when the
  next page is no error (HTTP 400 and up) and does not ask for the same
  again; a password it refuses is not offered. The name and the password
  can be changed in the prompt first: a press puts the keys in it, or
  `Alt+Shift+A`; Enter saves, and Escape gives them back to the page. When
  the manager has a login under the same name for the
  origin, Navi asks it for the password, compares, and offers to update the
  login when it changed. A form with no name, as most that change a
  password, is about the login that has the current password typed there,
  then the one last filled on the site, then the only one. A login Navi just filled is never offered again.
  1Password items with a passkey are not updated: the user is told to
  update them in 1Password, as its tool would drop the passkey. The prompt
  saves on this device when no manager is connected, and offers the places
  in a row of their own when one is, the place last chosen first (kept in
  `settings.json` as `save-to`). "Never for this site" is kept in
  `settings.json` (the origin alone) and listed on the Passwords page. A
  private tab or window never offers to save, and may fill. Turning off
  "Offer to save passwords" stops the prompt.
- The Passwords page shows each manager and where it stands (not
  installed, with the steps to set it up; locked; the number of logins),
  connects and disconnects them, and lists the logins with their site,
  name and manager. Choosing one opens it in the manager: 1Password's
  link (`start.1password.com/open/i`), Bitwarden's web vault; a login on
  this device opens on the page. Navi shows and changes no password a
  manager keeps. The sites older versions were told never to save on are
  read from the file on this device and kept in `settings.json`.
- Chromium's own password manager is off: it never offers to save, fill or
  sign in by itself, and its `Login Data` file stays empty.
- No mod can reach the passwords. An extension of a password manager can
  be added (see Extensions), and then reads the pages as it does in Chrome.
- Passkeys: a page may ask for one, as in Chrome, and the questions about
  it are Chromium's own dialogs over the page. An extension that keeps
  passkeys, as password managers' do, answers the page in its place. On
  macOS the passkeys of the system (iCloud Keychain, and the managers turned
  on in System Settings) are not reached: the system keeps them for browsers
  Apple approved, and Navi is not one yet (see [Releasing](releasing.md)),
  so a site is told that this computer has no passkeys of its own. On
  Windows the system's own window (Windows Hello) asks; this is untested.
- Passkeys under a login field: a page may wait for a passkey while its name
  or password field is used (`mediation: "conditional"`). The list of logins
  then has the passkeys that can answer it first, each with where it is kept
  ("Passkey · Windows Hello"), and at its end "Use a passkey from another
  device", which opens Chromium's dialog for a phone or a security key. The
  passkey chosen is used by the system, which asks for the finger or the
  code. Passkeys found after a row is highlighted go under the logins, so
  that no row moves from under the pointer. "Fill password" fills no passkey
  by itself. It takes Navi's own CEF; with another, Chromium's popup lists
  them, over Navi's list.

## Addresses and cards

- Saved addresses hold a name, an organization, the street (in lines), the
  city, the region, the postal code, the country, a phone and an email.
  Saved cards hold the name on the card, its number and its expiry: never
  its security code, which is not read from forms either.
- Filling: when the user goes into a field of a form that asks for an
  address or a card, with a press or a key, the list of saved addresses or
  cards opens under it, its last row opening their page. Choosing one fills
  every field of that part of the form (a shipping and a billing address
  are two parts) as typing would, lists included, so the page's scripts
  hear it; a field that already holds something is left as it is, but
  for the one the user is in, and the security code is left to them. Down, Up, Enter and Escape work as in the
  login list. Typing in the field closes the list. A card number shows as
  "Visa •••• 4242" in the list: the number itself goes only into the page.
- Reading a form: the fields' `autocomplete` attributes first, which name
  what each asks for (`shipping street-address`, `cc-number`), then their
  name, id, label and placeholder, read as words in English, French,
  German and Spanish. A form is taken as an address
  only when it asks three parts of one (two when the page says so), and as
  a card only when it asks for a card number: a sign-in, a newsletter, a
  search or a coupon field brings no list.
- Saving: when the user sends a form with an address (a street and a city
  or postal code) or a card number, a prompt over the page's corner offers
  to save it ("Save this card?", "Save this address?"), or to update the
  one saved when it adds to it: the same card with a later expiry, the
  same street and postal code with a phone or an email more. A card is
  offered first, then the address. "Never for this site" is remembered
  for addresses and cards apart, and listed on their page. A private tab
  or window never offers to save, and may fill. "Offer to save addresses"
  and "Offer to save cards" on the page turn the prompt off.
- The page "Addresses and cards" (`about:autofill`, the command of that
  name, Settings > Privacy > Passwords and autofill, or the list's last
  row) lists, adds, changes and deletes them (deleting asks first). A card
  number shows in full only after Touch ID, the Mac's password or Windows
  Hello confirms it is the user, and changing a card asks the same; where
  the system cannot ask, the browser does in a dialog of its own, which
  stops a slip but not someone at a computer left unlocked.
- They are kept in `autofill.vault` in the profile, encrypted
  (XChaCha20-Poly1305) under a random key of their own that the system
  keeps for the user's account (the Credential Manager on Windows, the
  keychain on macOS), apart from the passwords' key. A file that cannot be
  decrypted is set aside and never overwritten, and the page says so.
- A form whose fields are in frames of their own, as some payment forms
  put each card field in a frame of the payment provider, is filled only
  in the frame of the field the user went into.

## Downloads

- Downloads: a file a page gives is saved in the Downloads folder, under a
  name that takes no other file's place. A tab opened for a file alone
  closes by itself.
- The list of downloads is one list, shown two ways, with the same rows:
  in a card that drops from the button beside the address, which shows how
  far the files have come; and on a page of its own (`about:downloads`,
  "Downloads", `Ctrl+J`, `⇧⌘J` on a Mac, as in Arc and Chrome; "See all
  downloads" in the card). Each row has the file's kind on a tile, its
  name, a bar while it comes, and the size and the time left, or how it
  ended, and the site it came from; the row opens the file with the
  program the system has for it, and its buttons pause, resume or stop it,
  show the file in its folder, fetch it again or take it out of the list.
  "Clear list" takes out every one that ended; the files stay. With six
  downloads or more, a field on the page narrows the list by name or site.
  The list is kept between runs, in
  `downloads.json` in the profile: the last hundred downloads, with where
  their files are and how they ended. Where one came from is kept only while
  it is needed: for one that ended without its file, and never for a private
  tab's. One the browser was closed on comes back as not finished, and one
  whose file was moved or deleted says so. A download whose connection
  broke says "Interrupted" and resumes where it stopped (Chromium also
  tries again by itself, asking the server for the rest). Quitting while a
  download runs asks first; what arrived is then kept beside the file, as
  `<name>.part`, and at the next start the download is listed as
  "Stopped" with Resume, which asks the server for the rest, with the
  user's cookies; a server that does not send parts sends the whole file
  again. A private tab's download keeps nothing and cannot be resumed. One
  that failed or was stopped can be downloaded again, from the start, in its
  place. A download is taken out of the list on
  its own, or all of them at once, there or in the settings; the files stay.

## When a page fails

- A page that stops working, because it crashed, ran out of memory or was
  ended from outside the browser, says so where it was, with a button that
  reloads it (`Ctrl+R` does the same). Its tab stays, and so do the others:
  each page runs apart from the browser. Going to another address brings the
  tab back too. What was typed in the page is lost.
- A page that could not be loaded says why where it would be, in the
  browser's own words: no connection, a site that was not found, that refused
  the connection or took too long to answer, a certificate that is not
  trusted, an address that is not allowed. A button tries again (`Ctrl+R`
  does the same). The address stays in the address field, to be corrected
  there, and nothing of it goes to the history. For a site whose
  certificate is not trusted, Details says what going on risks and has a
  button to go on all the same: the site, at that port, is then trusted
  until the browser quits, and the address field shows a red warning in
  place of the lock.

## Menus and text fields

- The menus are drawn by the browser, and keep the ways of the system all
  the same. One opens as the button comes up on Windows, and as it goes
  down elsewhere. The menu key or `Shift+F10` asks for the menu of where
  the user is in a page or in a text field: it is there at once, its first
  action under the highlight. In a menu the arrows move, Home and End go to
  the first and the last action, a letter goes to the next action that
  starts with it, Enter or Space takes the action and Escape closes the
  menu. An action with a caret opens a sub-menu beside it, when the pointer
  rests on it or Right is pressed; Left or Escape closes it. The pointer
  can cross other actions on its way to the sub-menu for a quarter of a
  second without closing it. A menu closes when the window is no longer the one in front, or is
  made another size.
- The browser's own text fields (the command bar, the find bar, the search
  of the history, what a prompt asks to be typed) have the menu of a field
  in a page: cut, copy, paste, select all. The field keeps the keys while
  its menu is open, and gets none of them: a key that is not the menu's
  closes the menu.

## Settings and appearance

- Settings (`Ctrl+,`), sorted in tabs: startup; the search engines; theme,
  motion and layout; the blocker, the cookies, the sites' settings, the history
  and clearing it, the list of downloads and forgetting it; the keyboard
  shortcuts. They are kept in `settings.json` in the profile.
- The search section lists every engine with its bang, what it can do
  (suggestions, images) and the mod that gives it, when one does. The engine
  searched is chosen there, and another for images. The user adds engines of
  their own: a name, a bang nobody has, a search address with `%s`, and the
  addresses for suggestions and for images on the same site. They can be
  changed, and removed with a moment to undo.
- Each section of the settings has an address: `about:settings` (General),
  `about:settings/search`,
  `about:settings/appearance`, `about:settings/privacy`, `about:settings/agents`,
  `about:settings/shortcuts` (`about:settings/general` too, whatever the
  case, with or without a slash at the end). Picking a section in the list
  sends the tab to its address, which the address field shows ("Settings ·
  Privacy") and the session keeps: the tab comes back on that section.
  Built-in pages have no history of their own, so Back and Forward do not
  go from section to section. Each section opens at its top.
- An `about:` address that names no page (`about:nothing`, a section the
  settings have not) shows "No such page", the address, and the pages
  there are, each with its address and a button that opens it. The engine
  is never sent it. `about:blank` (and `about:srcdoc`) stay the engine's.
- Chrome addresses typed by hand lead to the browser's own page where
  there is one: `chrome://settings` (and its `/privacy`, `/appearance`,
  `/shortcuts`), `chrome://history`, `chrome://downloads`,
  `chrome://password-manager`, `chrome://apps`, `chrome://newtab`. The
  engine's own pages that it shows in a browser that draws its own
  (`chrome://version`, `chrome://gpu`, `chrome://chrome-urls`…) open as
  they are; the engine refuses every other one, and the tab stays as it
  was.
- Keyboard shortcuts are changed in Settings → Shortcuts. Every command
  that can have a key is listed, in a card for what it acts on (Tabs,
  Spaces, Page, Window, Tools), with its keys; the commands the mods that
  are on give come after, under each mod's name. A field above finds a
  command by its name, its mod's name, or its keys typed as `ctrl+t`,
  `Ctrl Shift T`, `⇧⌘T` or only `ctrl+shift`. A command's keys are clicked
  (a pencil shows on them when pointed at), or reached with Tab and pressed
  with Enter or Space, and the box waits for a chord,
  showing the keys held as they are pressed: the chord becomes the
  command's one key. A chord another command has is held there and the
  row says "Already used by" that command: "Use anyway" (or Enter) takes it
  from that command, Escape leaves both as they were. A chord that would
  type (a key alone or with Shift, Ctrl with Alt, which is AltGr on many
  keyboards), one that edits text (copy, cut, paste, select all, undo,
  redo) or one the system takes (`Alt+F4`; `⌘Q`, `⌘H`, `⌘M` on a Mac) is
  refused with why; function keys may be pressed alone. On a Mac the box
  records Command (`⌘`). Escape, the box's cancel button or a click
  elsewhere leaves the keys as they were; Backspace, Delete or the box's
  other button leaves the command with none. A command whose keys were
  changed has a button that gives back the ones it had before, and "Reset
  all", at the bottom, asks first and gives back every one. Each change
  applies at once in every window, and is kept after a restart.
- Which keys a command has: the user's changes come first, then the mods'
  keys, then the ones the browser comes with. A command whose keys a mod
  set says "Set by the … mod" until the user changes them; reset, it has
  the mod's keys again, and "Reset all" leaves every mod's keys as they
  are. The changes are kept in `settings.json` under `keys`, in the form a
  mod writes them (`"ctrl-shift-y": "reader-view"`, `null` for a chord
  taken away); written by hand there, they may apply in a context only, or
  run a command with arguments (open an address, go to space 2). What forgets
  all of something (the history, the decisions about permissions, the list
  of downloads, the blocker's count) asks first, and says what is lost:
  none of it can be had back.
- Light and dark, following the system or the settings. Sites are told the
  same, so those with a dark version show it.
- Translucent window, off by default (Settings → Appearance): what is
  behind the window shows through its frame, blurred: the sidebar, the bar
  at the top, the gutters, and the bars of the small windows and of the
  installed apps. Pages, the browser's own among them, the command bar,
  menus and popups stay opaque, and so does a sidebar or a bar that hides
  and comes over the page. **Tint** says how much of the theme's colour
  covers it: Clear, Balanced or Subtle. The frame's text and icons are
  strengthened to read over any wallpaper (4.5:1 for text, 3:1 for icons),
  in the themes of mods too, whose ink may ask for more tint. A window is
  solid while it is not the active one, and while the system is asked for
  less transparency ("Reduce transparency" on a Mac, "Transparency effects"
  on Windows): the settings then say so. macOS, and Windows 11 22H2 or
  later (Mica); on Windows it has not been tried since the tint can be
  chosen.
- Languages: sites are told the languages the user listed in their system,
  in their order, and answer in them where they can; spelling is checked in
  the same. A choice in the settings has every site told English instead,
  which says nothing of the user, and spelling checked in English. What
  sites are told changes at the next start, spelling at once.

## Mods

- A mod is a folder of the profile's `mods` folder with a `mod.json`. It
  adds sites to search, each with its bang and, if the site has them at an
  address of its own, its suggestions, and how it is searched with an image;
  names of tracking parameters to take
  out of links; keys, given to commands or taken from them; styles: a
  stylesheet of its folder for each site it names, which that site's pages
  and frames take with their own; scripts: a script of its folder for
  each site it names, run in that site's pages once they are read; and
  themes: colours for the browser's own interface, by the names of fndn's
  colours, chosen in Settings → Appearance; views; layouts of the window;
  commands of its own; and entries of the command bar that run a command
  with arguments ("Open my mail").
- Keys apply anywhere, or only in a context: while a page has the keys,
  while a peek is open, or while the command bar is. A key can run a
  command with arguments (`open` an address, `select-tab` or `show-space`
  by place) or a mod's command, `<mod>.<command>`. The keys come from the
  browser, then the mods, then the user's changes, each over the one
  before.
- A mod's command is run by that mod's views in the window, those that
  listen for commands (`cx.onCommand`). When none runs, its row in the
  command bar is disabled, and a key for it says so over the page. The
  shipped focus timer has three: start, pause and reset.
- Views show at the top or the foot of the sidebar, in the new tab page,
  among the buttons of the address, over the window as a popover or a
  dialog that another view opens, and as the page of a tab at
  `about:mod/<mod>/<view>`.
- A layout is a file of a mod: where the sidebar is, what the bar at the
  top holds, what the sidebar holds in which order (the browser's own
  blocks and views of mods), options (switches and choices) that change
  those, and a theme and a font. A block whose mod is missing or off is left
  out, and the settings say which mod it needs.
- A view in the sidebar is a block under the tabs, drawn by a script of the
  mod's folder with the browser's own parts: rows like the tabs', text,
  buttons, switches, icons, keys, counts, rules, progress bars. It reads the
  window's tabs and spaces, keeps a small store in the profile, runs
  commands and opens addresses of the web, and has timers. It is drawn again
  when it asks, when the tabs it read change, and after its timers. Each
  script runs in QuickJS, apart from the pages, in 16 MiB and for 50 ms at a
  time, with no network and no files; one that goes wrong stops, its block
  says so, and its mod says why in the settings. The layouts with the tabs at
  the top show no sidebar views, nor does the rail. A view in the new tab
  page is the same, drawn under the sites, in every layout; a mod can add
  one there, one in the sidebar, or both, each with a script of its own.
- The search engines and the tracking parameters the browser comes with are
  shipped mods: part of the program, written as the user's are. So is a
  focus timer in the sidebar, which is off until the user turns it on.
  **Copy to change** puts a copy among the user's, scripts included, which
  stands in the shipped one's place from then on.
- The Mods section of the settings lists the user's mods and the shipped
  ones, each with what it adds and a switch. A mod that is off adds nothing.
- A restyle made in the restyle panel is a mod like the others, written by
  the browser: `restyle-<site>`, with a `mod.json` and `restyle.css`. It is
  listed, turned off, shared and left out in safe mode as any mod is. See
  [mods.md](mods.md#restyles).
- A mod declares options in its manifest: switches, numbers with bounds,
  choices and short texts. They show under the mod's row while it is on,
  are kept in the settings, and reach its views (`cx.options()`, drawn
  again when one changes) and its site scripts (`navi.options`). The focus
  timer's length and its bar are options.
- **Add mod**, on the Mods page or as the `add-mod` command, takes a link to
  a GitHub repository or folder, or to a `.zip`. The mod is fetched into
  memory within limits of size and number of files, its manifest is read,
  and a review shows what it adds, the sites its scripts run on, with a
  warning when it has scripts, the hosts its views connect to, and where it
  comes from, before anything is written. An id already taken is offered a free one or replacement, never
  overwritten. A mod added this way keeps its link and the digests of its
  files in `.source.json`: **Check for update** compares them and offers the
  update through the same review, naming files the user changed since. Its
  row also copies its link, to share it.
- The **Gallery** tab lists the public GitHub repositories with the topic
  `navi-mod`, with their previews and stars, only when it is opened; **Add**
  goes through the same review. GitHub's rate limits are said plainly.
- The browser watches the folder: a mod file saved in another program is
  followed within a second, without a restart or coming back to the
  window. Changed styles reach the pages already open at once; a changed
  site script runs from the next page loaded. The folder is also read at
  the start, when the window comes back to the front and when that section
  is shown.
- A manifest that cannot be followed changes nothing. Its mod goes on as it
  last read well, the settings say what is wrong under its name, and so
  does a `mod.error` beside the manifest until it is mended.
- A manifest can say which versions of Navi it is for, as `"navi":
  ">=0.2"`. A mod that needs a later Navi is refused with words that say
  so, not with a field this Navi does not know.
- Safe mode starts the browser with none of the user's mods and none of
  their key changes, so a bad mod cannot lock them out: hold Shift while
  it starts, start it with `--safe-mode`, or run **Restart in safe mode**
  from the command palette. Nothing in the settings changes. A quiet button
  beside the reload button, where an update shows, says so, and restarts
  normally.
- The mods folder holds what an author or an agent needs, written again at
  each start for the version that runs: `AGENTS.md`, the whole guide, and
  `navi.d.ts`, the TypeScript declarations of the view API with every
  command and icon named. `AGENTS.local.md` is left to the author.
- From a terminal, `navi check <folder>` reads a mod and runs each of its
  views once, and prints what is wrong or `ok`; `navi status` lists the
  profile's mods with their state and problems. Neither opens a window.
- [mods.md](mods.md) is the guide for writing one.

## Extensions

Chrome's extensions run in the pages, as in Chrome, on Windows and on
macOS, where our own CEF lets a page in Chrome's style sit in the window
(see [ADR 0006](adr/0006-own-cef-build-for-extensions-on-macos.md)).

- Added from the Chrome Web Store: its **Add to Chrome** button works,
  though the store says to switch to Chrome, and Chrome's own dialog asks
  the user and names what the extension may do. Nothing is saved to the
  downloads.
- Kept in the profile, and turned on, off or removed on Chrome's page of
  them, `chrome://extensions`, which the command **Extensions** opens.
- A button after back, forward and reload lists them with their icons. A
  row opens the extension's popup under the button, or its options in a
  tab when it has no popup; an extension that is off says so. A popup is
  as large as its page asks; one whose page gives no width, as
  Bitwarden's outside Chrome, is 380 pixels wide. The popup closes with
  `Escape`, a click elsewhere, or when the window moves. A tab or a page it
  opens, its options included, opens in a tab.
- An extension that set a preference of the browser, which then stands
  over the browser's own for as long as the extension is on, says
  **Overrides privacy** in the list; one that may set them says **Can
  change privacy**. See [privacy.md](privacy.md).
- In a private window, or a private tab, an extension runs only if it is
  allowed there on Chrome's page, and the list shows only those.
- A separate space is a profile of its own in Chromium, with extensions of
  its own: one added in another space does not run in its tabs, and one
  added there runs only there. Not yet watched.
- Watched working: uBlock Origin Lite (its popup, its rules refusing
  requests, its settings page) and Dark Reader (added from the store, its
  popup, its pages turned dark, its switch, its help opened in a tab).
- What does not work as in Chrome: the extension is not let into the page
  when its button is pressed (`activeTab`), so one that relies on it alone
  cannot act on the page from its popup; an extension that looks for the
  page only in windows of Chrome's "normal" kind finds none (Dark Reader's
  switch for one site says "about:"); the Web Store's page still says to
  switch to Chrome. An extension's own items in the page's menu were not
  checked.

## Agents and AI tools

- **Settings → Agents** holds all of it: the chat's agent, its API key and
  model, the saved prompts, the helpers, and the control of the browser by
  AI tools outside it.
- Coding agents, Claude Desktop and other MCP clients can control the browser
  through `navi mcp`: list, open, close and switch tabs, read a page as text
  with its elements numbered, click, type, choose, press keys, scroll, wait,
  take a screenshot, run the command bar's commands, switch spaces, and
  read, write and check the user's mods. [ai-tools.md](ai-tools.md) says
  how to set it up and lists the tools.
- Off until **Settings → Agents → Browser control** turns it on. The card
  shows what adds Navi to the chat's agent, with a Copy button: the line to
  run for Claude Code, Gemini CLI and Codex, the settings to add for
  opencode. It also lists the clients connected, and those allowed,
  each with **Forget**.
- A client's first call waits for the user: **"Claude Code wants to control
  the browser"**, **Allow** or **Don't allow**. While one acts, a bar at the
  bottom of the window says **"Claude is using the browser"**, and **Stop**
  ends its connection.
- Outside clients act in the window in front, and the chat in its own,
  unless they name a tab or a window of `list_windows`; never in a private
  tab. No tool reads
  cookies, passwords or the history, or changes the settings.
- `navi mcp` starts the browser when a tool is first called and it isn't
  running.
- **Chat** (Ctrl+E, Cmd+E on a Mac) opens a chat in a panel on
  the right of the page, and the panel's width is remembered. It runs on
  the user's own coding agent, the settings' default or another picked in
  its header for that chat alone
  (Claude Code, Gemini CLI, opencode or Codex, every one through
  the Agent Client Protocol), given the browser's tools, or on the user's
  Anthropic API key, kept by the system, with a choice of model. A
  question an agent's own tool asks has **Always allow** too, a failed
  turn **Try again**, and a block of code **Copy**. The field grows to eight lines: Enter sends, Shift+Enter starts a
  new line. A sent message can be saved as a prompt, and `/` offers the
  saved prompts again; the settings rename and delete them.
  Answers stream as Markdown and tool calls show as steps you can unfold.
  The agent asks with **Allow** and **Deny** before it pays, posts, sends or
  deletes. A mod it writes is linked to the Mods page. The page in view
  goes with a message unless its chip is turned off, and `@` adds other
  tabs. A private window has no chat. See [ai-tools.md](ai-tools.md#the-chat-in-the-browser).
- **Helpers**, each off until its switch in **Settings → Agents →
  Helpers** is on, run on an agent of their own, chosen in that card apart
  from the chat's (asked once through the Agent Client Protocol, with no
  tool), or on the API key (with Claude Haiku), and never for a private
  tab:
  - **Tidy tab titles**: a tab whose title is long or noisy ("(3) Inbox —
    name@example.com — Mailbox") gets a short name of up to 4 words, with a
    small sparkle beside it. Titles are sent a few at a time, after a page
    has settled, and an answer is kept in memory for the same title on the
    same site. A name the user gave is never replaced; **Reset name** brings
    the title back, and that tab is then left alone. Favorites, peeks and
    pages of the browser are not renamed.
  - **Tidy download names**: a finished file whose name says nothing
    (`IMG_2381.pdf`, `download.pdf`, `3f2a9c…`) is offered a clear name made
    from the page it came from. The downloads list shows it with **Rename**
    and **Keep name**; nothing is renamed until **Rename** is pressed.
  - **Summarize links**: a peek gets a **Summarize** button (and the command
    "Summarize peek"), which puts three short points about the page at the
    top of the card. The page's text is taken as reader view takes it.

## Starting the browser

- Started with the address of a page or the path of a file, as another
  program does to have a link opened, the browser opens it in a new tab.
  Started while it already runs on the same profile, it starts nothing new:
  the window that is there comes forward and opens what was given.
- Mini window, as Arc's Little Arc: while the browser runs, a link another
  program hands over opens in a small window of its own (900 by 650,
  centred on the screen the browser is on) that shows the page and a bar
  above it: the site's icon, the page's title and site, **Open in
  <space>** and the window's buttons. **Open in <space>** (or `Ctrl+O`, as
  for a peek) makes the page a tab of the space shown in the window in front,
  as it is, with its history and what was typed in it; on macOS its address
  opens there instead. Escape, when the page makes nothing of it, and
  `Ctrl+W` close the window. A link the page opens in a new tab, and the
  commands about tabs or the browser's own pages, go to the window in front.
  There may be several; none is kept for the next start. A site a space
  claims still opens in that space. **Settings → General → Startup → Links
  from other apps open in** chooses between **A small window** and **A new
  tab**: a new profile starts with the small window, a profile from before
  it with the new tab. "New mini window" in the command bar opens one on
  nothing yet, its command bar open; on a Mac `⌥⌘N` does, as Arc's. A PC
  has no key for it, as Arc there has no Little Arc and its key would hold
  `Ctrl+Alt`, which is `AltGr`; one can be given in the settings.
- On macOS the system gives links to the running browser the same way,
  whether they start it or come while it runs.
- Settings → General → Startup says whether Navi is the default browser,
  and offers to make it so. On macOS the system then asks the user. On
  Windows Navi lists itself among the browsers, for its user alone (it opens
  `http` and `https` links and `.htm`, `.html` and `.xhtml` files), and
  opens the system's settings at its page, where the user chooses it.

## Installed apps

- "Install this site as an app" in the command bar opens a card for the site of the tab: its icon, a
  **Name** field and **Separate sign-ins**, then **Install**. Private tabs
  and the browser's own pages cannot be installed. The name offered is the
  web app manifest's `name` (or `short_name`), else the page's title. The
  icon is the manifest's best (a square one of 256 pixels or more, the
  smallest such; else the largest), else the page's own icons, else the
  site's icon, else the site's initial on a tile; the page draws it at 256,
  48, 32 and 16 pixels, a small icon made larger by whole times its size so
  that it stays sharp.
- Installed, the app opens in a window of its own (1100 by 760), on the
  manifest's `start_url`, or the page it was installed from. Its bar has
  the app's icon and the page's title, Back, Forward and Reload, a menu
  (**Open in browser**, **App settings**, **Uninstall…**) and the window's
  buttons. The app keeps to its scope: the manifest's `scope`, else the
  origin it starts at. A link the user follows to another site opens in
  the window in front; a page of the same site out of the scope stays, the bar
  then naming the site. What the page opens in a new window opens in
  another window of the app within the scope, and in the window in front out
  of it. Commands about tabs and the browser's own pages go to the main
  window, as from a mini window; Escape does not close an app's window.
- On Windows each app gets a shortcut in the Start menu, in **Navi Apps**
  (**Navi Apps (profile for trying)** for a profile named by
  `BROWSER_PROFILE`), with its icon: it starts the browser with `--app
  <id>`. Started so while the browser runs, the app's window comes forward,
  or opens; when it does not run, the browser starts with the app's window
  alone. The app's windows carry the shortcut's AppUserModelID, so the
  taskbar groups them apart from the browser, under the app's icon, and
  pinning one pins the app. On macOS each app is a small application in
  `~/Applications/Navi Apps` that starts the browser the same way.
- **Separate sign-ins** gives the app cookies and site data of its own, as
  a separate space has; otherwise it shares the browser's, and is signed in
  wherever the browser is.
- The **Apps** page (`about:apps`, "Apps" in the command bar, **Settings →
  General → Apps**) lists the apps with their icon and site, **Open** and
  **Uninstall**. Uninstalling, after a question, closes the app's windows
  and deletes its shortcut, its icons and its own sign-ins.

## Updates

- An installed browser looks for a new version half a minute after it
  starts and every six hours, fetches it, and installs it the next time it
  starts, before anything of it runs. **Settings → General → Updates** says
  where it is, with **Check now** and, once a version is ready, **Restart
  now**; a notice says when one is ready.
- A version is followed only from a manifest signed with Navi's key, and
  installed only when its package has the digest the manifest names. When
  it cannot be installed, the one there is put back as it was, the reason
  is shown in the settings, and that version is not fetched again.
- The profile, the mods and the settings are never touched. A build made
  by hand, an application still in its disk image, or one in a folder it
  may not write to says so and does not update.

## What's new

- `about:whats-new` tells what each version changed, the newest first: the
  version and its date, what it is about in a line, then its features as
  cards and the smaller changes as a list, **Also new**. A card has a
  title, a few plain lines and, when there is one, a picture, across the
  page, beside its words, or two to a row. The versions before it are
  folded under **Earlier versions**, each opened by its row.
- A picture can be a clip. It plays while at least half of it is in view
  and the window is in use, and has a button to pause it. With less motion
  asked of the system it shows its first frame, and plays when asked to.
- The first start after an update tells "Updated to 0.2.0" over the page
  in view for ten seconds, with a **What's new** button that opens the
  page. It is told once, in the window in front, a second and a half after it
  opens, and stays as the user goes from tab to tab. A new profile is not
  told: the welcome covers it. The profile keeps the version that last ran
  on it in `last-version.json`; one that has none was last run by a
  version that kept none, and is told.
- "What's new" in the command palette shows the page, and so does **What's
  new** beside the version in **Settings → General → Updates**.
- The notes are `crates/app/assets/whats-new/releases.json`, the pictures
  beside it, built into the browser: see [releasing.md](releasing.md), and
  [whats-new-media.md](whats-new-media.md) for making them.

## Importing from another browser

- "Import from a browser", in the command palette or the general settings,
  opens a dialog with the profiles of the browsers found on the computer:
  Arc, Chrome, Edge, Brave, Vivaldi, Helium, Opera, Chromium, Firefox and
  Zen, on Windows and macOS. Each says what it has to bring, ticked, and
  the user unticks what they do not want. Passwords and cookies are never
  brought.
- From Arc: each space, with its name, its icon when it is one of Navi's or
  an emoji Navi knows, and its colour, becomes a new space, with its pinned
  tabs and folders as Arc had them, a split's tabs one after the other.
  Arc's favorites become favorites, after those already there, asleep;
  one already a favorite is not brought twice. Arc's history comes too.
- From a Chromium browser: each place its bookmarks are kept in (the
  bookmarks bar, other bookmarks, mobile bookmarks) becomes a closed folder
  of pinned tabs in the space shown, with its folders. The last 5,000 pages
  of its history come too.
- From Firefox or Zen: its bookmarks the same way (the toolbar, the menu,
  other bookmarks, mobile), without its tags, and its history.
- Only web addresses come: a bookmarklet or a browser's own page is left
  out. A pinned tab brought in is asleep, and costs nothing until it is
  gone to. The files are read from copies, so the other browser can be
  running. When it is done a notice says what came: "Imported 2 spaces, 31
  pinned tabs and 4812 pages of history".

## The welcome

- A new profile opens on the welcome, a page of the browser's own at
  `about:welcome`, in a tab of the window in front. A profile that has a
  `session.json` or a `settings.json` never shows it by itself; "Show
  welcome" in the command palette shows it again, from its first step.
- Three short steps, each skippable, with their markers at the top:
  **Import** lists the browsers found, Arc first, each with what it has
  and an **Import** button that brings all of it at once (as the import
  dialog does, without passwords or cookies), then says what came:
  "Imported 2 spaces, 1 favorite and 6 pinned tabs". **Default browser**
  offers **Make default**, the same as in the settings, or **Not now**; it
  is left out where the browser is already the default or the system
  cannot say. **Layout** has the layouts and the theme as small pictures
  of the window, and the option that hides the sidebar or the top bar:
  each is taken at once, around the page.
- The last step names the keys of the command bar and of a new tab, and
  Shift and a click for a peek. **Start browsing** opens a new tab: in the
  first space brought, when spaces came, where the space the welcome was
  in goes if it held nothing else.
- A step that comes fades in and rises 8 pixels into place over 250 ms;
  under reduced motion it only fades.

## Not built yet

Not built yet: Linux.
On macOS the menus are the system's own, as its users expect of every
application; on Windows and Linux they are the browser's, as they are in
the browsers of those systems.

Nothing is done yet against a site recognising the browser by what it can
read of the machine (fonts, canvas, screen, graphics card).
