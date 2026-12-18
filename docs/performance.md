# Performance

What was measured of the browser's speed and weight, how, what it gave
before and after the fixes of 2026-12-18, and what is left to do. The
numbers are from one machine: Windows 11, RTX 4090, a 165 Hz display, release
builds, CEF 158. Use them to compare runs on the same machine, not as targets.

## How to measure

Run a release build (`cargo build -p browser --release`) on a profile for
trying, never your own:

```powershell
$env:BROWSER_PROFILE = "C:\somewhere\profile"   # a throwaway folder
$env:BROWSER_LOG = "debug"
Start-Process navi-app.exe -RedirectStandardError run.log
```

Each log line begins with the seconds since the program began. What the
browser tells for measuring:

| Line | Level | Says |
|---|---|---|
| `start: the profile is open after N ms` | info | Then `the engine started`, `the main window was made`, `the first frame was drawn`, `the sidebar listed the tabs`, `the page in view loaded`: each step of a start, once. |
| `frames: N in S s, X ms each, the slowest Y ms` | debug | The frames a window drew, tallied about once a second while it draws: from the start of the shell's render to the end of its paint. A window with nothing changing draws none, so no line. |
| `session.json saved: N bytes in X ms` | debug | Each file of the profile written, its size and the time it took. A file is not written again with what it already holds. |

A seeded profile makes runs repeatable: write `session.json` (the format is
`SessionSnapshot` in `crates/core/src/session.rs`) with the tabs wanted, and
`settings.json` with `{"restore-tabs": true}`. The runs below used 34 tabs in
3 spaces, some pinned, a folder, a live folder on a local feed and 4
favorites, with every page served from a local server (`127.0.0.N:8931`, one
host per tab so each awake tab has a renderer of its own, as different sites
do); and one space of 300 tabs for the sidebar.

- **CPU** — `TotalProcessorTime` of the browser process and of its CEF
  children (the processes whose parent is the browser, found with
  `Win32_Process`), read 60 s apart, as a share of one core. Leave the
  window alone for 15 s first: the start and the live folder's first fetch
  draw for a moment. Measure it shown, then minimized (`ShowWindow`, 6).
- **Wakes** — context switches of each thread
  (`Win32_PerfRawData_PerfProc_Thread`, `ContextSwitchesPersec`), read a few
  seconds apart. Thread 0 of the process is the main thread.
- **Memory** — private bytes (`PrivateMemorySize64`) of the browser and of the
  whole tree, with 1, 10 and 30 tabs awake and after putting tabs to sleep.
- **Sidebar** — with the 300-tab profile, post `WM_MOUSEWHEEL` to the window
  over the tab list every 16 ms, then `WM_MOUSEMOVE` up and down its rows,
  and read the `frames:` lines.

Post input to the window with `PostMessage` rather than moving the real
pointer: hover, clicks, wheel and plain keys work. Modifier keys do not, as
the toolkit reads their state from the system, so switch tabs by clicking
rows. Delete the Credential Manager entries a profile for trying makes
(`<profile path>.Navi password store (profile for trying)` and
`... addresses and cards ...`) when done.

## Results

### Start

34 tabs restored, the page in view loading from the local server:

| Step | Time from launch |
|---|---|
| Profile open | 1 ms |
| Engine started | 480–670 ms |
| Main window made | 670–890 ms |
| First frame drawn | 690–900 ms |
| Sidebar listed the tabs | the same frame |
| Page in view loaded | 0.99–1.14 s |

Most of a start is the engine's (CefInitialize). The fixes below did not
change it.

### Idle CPU

60 s each, share of one core, the window showing 34 tabs and no page doing
anything:

| | Before | After |
|---|---|---|
| Shown, browser process | 3.2–3.5 % | 0.65 % |
| Shown, with CEF's processes | 3.2–3.6 % | 0.8 % |
| Minimized, browser process | 2.7–2.8 % | 0.5 % |
| Minimized, with CEF's processes | 2.7–2.9 % | 0.55 % |
| Frames drawn while idle | 0 | 0 |
| `WM_PAINT` to the window | 165 a second | 4 a second |

Nearly all of it was the main thread waking 500 to 1300 times a second to
draw nothing. GPUI's Windows platform has a thread that waits for each
vsync and then invalidates every window, minimized or not, so the window got
a `WM_PAINT` at the display's refresh rate and GPUI checked, every time,
that it had nothing to draw. Its vsync thread woke as often too.

Fixed in `vendor/gpui_platform_windows` (marked `PATCHED`): a window asks for
a frame when GPUI has one to draw (the toolkit's frame waker, which it calls
for every invalidation, animation frame and throttled frame), and the vsync
thread invalidates only the windows that asked. So that nothing that drew
before draws less:

- for a second after input the window draws at every vsync, as GPUI keeps
  presenting then, and while a touchpad gesture runs, as Direct Manipulation
  is read at each frame;
- a window shown again, restored or resized draws at once;
- four times a second every window shown is invalidated whatever it asked,
  so a frame asked for but lost, such as one asked during a nested message
  loop, is late rather than never;
- the vsync thread rests while no window shown wants a frame.

What is left, about half a percent of a core, is the main thread waking about
100 times a second: the engine's heartbeat (below) and Chromium's own work on
the browser's UI thread.

### Memory

Private bytes, final build (the fixes did not change memory):

| Tabs awake | Browser | Whole tree | Working set, tree | Processes |
|---|---|---|---|---|
| 1 | 122 MB | 264 MB | 404 MB | 6 |
| 10 | 132 MB | 538 MB | 1060 MB | 15 |
| 25 | 144 MB | 992 MB | 2165 MB | 30 |
| 30 | 150 MB | 1139 MB | 2556 MB | 35 |
| 5, after putting 25 to sleep | 144 MB | 416 MB | 751 MB | 10 |

Each awake tab on a site of its own costs about 29 MB private, a renderer
process; putting it to sleep gives it all back. The browser process keeps
about 20 MB of what it grew while the tabs were awake.

### Sidebar with 300 tabs

| | Before | After |
|---|---|---|
| Scrolling: time per frame | 6.2 ms | 2.6 ms |
| Scrolling: frames a second | 113 | 162 |
| Hovering rows: time per frame | 6.5 ms | 3.4 ms |

Every row of the list was built, laid out and painted at every frame, though
about 25 show. While the list is still, a row more than a screen away from
what is in view now keeps its room with nothing in it. Every row is drawn
again while rows come, go or are carried, while the list glides, and before
its room is known, so no row is caught still as it comes into view. With 30
tabs a frame took 0.6 to 1 ms before and after.

Also fixed: every tab with no icon made two strings at every frame to ask
the disk for an icon it had asked for already.

### Session saves

| | Saves | Size, time |
|---|---|---|
| Idle | none | |
| Start | 1 | 10 KB, 1.3–1.8 ms |
| Clicking through tabs | one every 2.5–3.3 s | 10 KB (34 tabs) to 55 KB (300 tabs), 1.2–1.9 ms |

The session is saved two seconds after a change, once for all the changes
made meanwhile, on the main thread. A file is now written only when what it
would hold differs from what was last written, or when it was changed or
removed since: many changes, such as a page loading, change nothing kept.

## Follow-ups

- **The engine's heartbeat.** `ENGINE_HEARTBEAT` pumps the engine every
  33 ms whether it asked or not, as cefclient does: about 0.1 ms each, a
  quarter of a percent of a core. A longer one while the window is minimized
  or no page loads is worth trying, with a check that nothing waits on it.
- **Chromium's wakes on the main thread.** The other wakes left, about 70 a
  second, come from the engine's own windows and timers on the browser's UI
  thread. Attributing them needs an ETW trace.
- **Accessibility tree at every frame.** When an assistive client is
  listening, GPUI sends AccessKit a tree update at every frame drawn; it
  showed in the hover profile. Worth measuring with a screen reader on.
- **A truly virtual tab list.** The rows far from view are empty now, but
  the list still makes an element, a drag offset and a presence for every
  tab at every frame: O(n), 2.6 ms at 300 tabs. A list that makes only the
  rows in view would keep larger sets flat.
- **Saving off the main thread.** Serializing and writing the session takes
  1–2 ms of the main thread, and pretty JSON is larger than needed. Writing
  on a background thread would take it off frames.
- **Renderer per site.** At about 29 MB a renderer, 30 awake tabs on 30 sites
  pass 1 GB. Sleeping after a shorter time by default, or Chromium's renderer
  process limit, would bound it.
- **The GPUI patch upstream.** The vsync change belongs in GPUI; until then,
  `vendor/gpui_platform_windows` is to be carried over at each GPUI update.

## Surprises

- The largest idle cost was not ours but the toolkit's, and was the same
  minimized: a minimized window was invalidated 165 times a second.
- Logging every frame cost the frames more than drawing them: writing a line
  to a redirected stderr takes a fraction of a millisecond. Frames are told
  as tallies for that reason.
- After scrolling the tab list without moving the pointer, the row's own
  hover (its close button) and the list's gliding highlight can stand on
  neighbouring rows until the pointer moves. It was so before these changes.
