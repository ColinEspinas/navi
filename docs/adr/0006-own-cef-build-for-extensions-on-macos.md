# Pages are embedded the same way on both systems, with a CEF we build

Extensions from the Chrome Web Store run only in pages made in CEF's
**Chrome style**: under the hood a Chrome tab, with Chrome's browser layer,
which is what runs extensions. Pages made in CEF's **Alloy style** have only
the rendering engine and, in CEF 158, run none.

On Windows each page is a Chrome-style browser that CEF puts inside a child
window Navi gives it (`CefWindowInfo::SetAsChild`, `win32::page_window`):
the page is part of Navi's window, so moving, focus, typing and painting are
the system's own work. On macOS CEF cannot do this: a Chrome-style browser
cannot be made inside an `NSView`. That is [CEF issue
3294](https://github.com/chromiumembedded/cef/issues/3294): its Windows and
Linux parts were finished in 2023; the last word, in May 2024, is that the
native-parent mode is fully supported **with Alloy style**; nothing on macOS
since. So macOS pages are Alloy style and run no extensions
(`engine::EXTENSIONS = cfg!(windows)`), and issues #7 and #4 come from that.

Decided 2026-12-18/19, on the user's "the best solution, no matter the
cost": **we build CEF ourselves and patch it so a Chrome-style browser can be
made inside an `NSView`**, finishing issue 3294 for macOS. Then both systems
embed pages the same way, with extensions, and the rest of the browser does
not change: it only knows the engine's interface.

## What the others do

- **Chrome, Edge, Brave, Vivaldi, Helium**: forks of Chromium using
  Chromium's own interface framework (Views); on a Mac the page is a view
  inside the browser's window, not a window of its own.
- **Arc**: Chromium built from source by its makers, whose page views are put
  straight into Arc's Swift interface. Its own layer over Chromium, its own
  build, a team for it.
- **Electron**: Chromium's content layer, not CEF; pages are views in the
  window; its own partial extension support.
- **Apps on CEF** (Spotify, Steam, OBS): embedded Alloy pages or off-screen
  drawing, and no extensions. No CEF-based browser with its own interface is
  known to run extensions on macOS.

Every browser that runs extensions on a Mac builds Chromium itself and shows
pages as views inside its window. That is what this decision does too, with
CEF kept as the layer over Chromium.

## Considered options

- **Alloy pages on macOS, as before.** Works, but no extensions on the Mac.
  Kept only until the patched CEF lands.
- **Drawing pages off-screen** (CEF's windowless mode, the shell drawing the
  page as an image): would let the shell draw over pages on every system,
  but a windowless browser is Alloy style, so no extensions. Set aside on
  2026-12-18, when extensions were judged worth more.
- **CEF's Views framework**: a Chrome-style browser in a `CefBrowserView`
  inside a borderless `CefWindow` that CEF makes, attached to Navi's window
  and kept over the page area. This is how CEF itself supports Chrome style
  on macOS. A spike built it on Windows first, where it can be tested
  (2026-12-18, behind `NAVI_PAGES=views`; the branch is deleted). It works:
  pages show, follow the page area on resize, minimise and sidebar toggles,
  switch with tabs, take typing; Navi's keys work from a page; the shell's
  overlays show above pages once the shell draws in a layer window of its
  own. But against the embedded method it is worse in every way that
  matters:
  - moving the window costs 7.4 ms a move against 1.5 ms (worst 30 ms
    against 3.7 ms), since each page is a window moved with Navi's;
  - a page that takes the keyboard is the active window, so Navi's window
    looks inactive unless the activation messages are hidden from GPUI and
    forwarded; places that activate the window can pull Navi in front of the
    user's other apps;
  - the stacking order of pages, the shell's layer and popups needs fixing
    after the system re-stacks windows, edge case after edge case;
  - Chromium draws nothing until its window is shown (a show-while-hidden
    workaround) and stops drawing a page window other apps cover.
  On a Mac it would cost less (child `NSWindow`s follow their parent, and a
  key window can differ from the main one), but it would still be a window
  per page beside Navi's, a GPUI patch for a see-through layer, and focus
  work no other browser needs. Rejected: it trades a solid method for a
  fragile one, and on Windows it is plainly worse.
- **Our own layer over Chromium, as Arc does.** The cleanest pages, but it
  rewrites what CEF gives (downloads, permissions, popups, cookies,
  profiles) and extensions would still need Chrome's browser layer, which
  CEF's Chrome style already brings. Rejected: months of work for what a CEF
  patch gives.
- **A fork of Chrome, as Helium and Brave are.** Brings Chrome's interface,
  so GPUI and fndn would go: it would not be Navi. Rejected.
- **Waiting for CEF to finish issue 3294.** Costs nothing, but nothing has
  moved since 2024.

## The plan

1. **Build CEF 158 unchanged from source** on each system, to prove the
   pipeline. Done on Windows on 2026-12-19: CEF 158.0.7 (branch 8127,
   commit 8900448, Chromium 158.0.8127.108), built with
   `is_official_build=true chrome_pgo_phase=0 symbol_level=1` (no PGO yet),
   packaged with `make_distrib.py --minimal`; Navi built against it with
   `CEF_PATH` and ran. The macOS build is next, on the user's MacBook.
2. **Write the patch for macOS**: let a Chrome-style browser be created with
   `SetAsChild(NSView*, rect)`, as it is on Windows and Linux, where CEF
   hosts it as a Views widget parented to the native window (a child widget,
   `TYPE_CONTROL`). On macOS Views widgets are bridged to Cocoa
   (`remote_cocoa`); the child has to be an `NSView` inside Navi's view, not
   a window. Expect first-responder and key-window work. The patch is kept as
   a patch file in CEF's style, rebased at each update, and offered upstream.
3. **Switch macOS to Chrome style**: `engine::EXTENSIONS` true on both
   systems, the Mac's page code made like Windows', the extension button,
   popup and store install working there. Close #7 and #4 then.
4. **Ship our CEF**: CI builds Navi against our CEF (with PGO on) instead of
   the official download; build machines are the user's Windows PC and
   MacBook, as self-hosted runners.
5. Later, each when the user decides: H.264/AAC (their patent licence is
   undecided) and Helium-style privacy patches, now possible since we build
   the engine.

## Consequences

Each Chromium update (every four weeks, and urgent security fixes) means
rebuilding CEF on both systems and rebasing our patches: hours of machine
time on the user's machines, and some work when Chromium changes what a
patch touches. A source checkout is about 100 GB and a build about 150 GB
more. Until step 3 lands, macOS stays Alloy style without extensions.
Nothing outside `crates/engine` changes for any of it.
