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
   `CEF_PATH` and ran. Done on macOS the same day, on the user's MacBook
   (arm64, Xcode 27.3): the same version and flags, 3 h 32 min on 10 cores,
   from a checkout without Chromium's history (31 GB). Two things differ
   there: Xcode 26 and later need the Metal Toolchain installed apart
   (`xcodebuild -downloadComponent MetalToolchain`), and the distribution
   has no `Resources` folder to flatten, the framework holds them. Navi
   built against it and ran: pages, a video, sites see Chrome 158.
2. **Write the patch for macOS**: let a Chrome-style browser be created with
   `SetAsChild(NSView*, rect)`, as it is on Windows and Linux, where CEF
   hosts it as a Views widget parented to the native window (a child widget,
   `TYPE_CONTROL`). On macOS Views widgets are bridged to Cocoa
   (`remote_cocoa`); the child has to be an `NSView` inside Navi's view, not
   a window. Expect first-responder and key-window work. The patch is kept as
   a patch file in CEF's style, rebased at each update, and offered upstream.
   What it is to be is in "The patch for macOS" below.
3. **Switch macOS to Chrome style**: `engine::EXTENSIONS` true on both
   systems, the Mac's page code made like Windows', the extension button,
   popup and store install working there. Close #7 and #4 then.
4. **Ship our CEF**: CI builds Navi against our CEF (with PGO on) instead of
   the official download; build machines are the user's Windows PC and
   MacBook, as self-hosted runners. Since 2026-12-20 the macOS job does:
   it takes the archive of a release of the fork
   (`cef.lock.json` and `scripts/fetch-cef.py`, see `docs/releasing.md`). That first
   archive was built on the MacBook by hand, without PGO. The second, of
   the same day, is built as what is shipped is to be: see "How our CEF is
   built" below. Windows takes ours since 2026-12-21, an archive of the
   same release built on the Windows PC from the same commit.
5. Later, when the user decides: Helium-style privacy patches, now
   possible since we build the engine.

## How our CEF is built

Decided on 2026-12-20, after a look at what Helium, Ardia, ungoogled
Chromium, Thorium and Cromite build with. The recipe is in the fork, in
the `navi` folder of the branch: `recipe.json` holds the arguments given
to GN, and `build.py` builds, packs and publishes on every system
(`navi/README.md` there says how, and how CEF and Chromium are followed).
The arguments, on a Mac:

```
is_official_build=true chrome_pgo_phase=2 symbol_level=1
proprietary_codecs=true ffmpeg_branding=Chrome
enable_mse_mpeg2ts_stream_parser=true
enable_swiftshader=false enable_swiftshader_vulkan=false
translate_genders=false enable_remoting=false
```

- **As Chrome is optimised.** An official build with ThinLTO and the
  profiles Chromium publishes for its own releases (`chrome_pgo_phase=2`).
  The profiles are not in a checkout by default: Chromium's is fetched
  with `tools/update_pgo_profiles.py`, V8's with
  `v8/tools/builtins-pgo/download_profiles.py`. Tuning for one processor,
  as Thorium does, was left out: its gains are disputed and it leaves
  older machines behind.
- **H.264, AAC and what follows them** (HEVC through the system's hardware
  decoder, MPEG-2 TS, HLS), decoded by the ffmpeg that is built in, as
  Helium, Ardia, ungoogled Chromium and Thorium do. The user's choice:
  the H.264 pool asks nothing for the first 100,000 units a year, the AAC
  licence is not settled, and it is to be looked at again as the browser
  grows. Widevine still plays nothing: Google signs the browsers it
  licenses, and this is not one.
- **No SwiftShader**, 15 MB: WebGL and WebGPU run on the GPU, and have no
  software fallback where there is none or it is refused, which Chrome is
  itself retiring. Neither Chromium nor CEF builds a Mac bundle without it
  as they come, so the fork carries a second patch,
  `build_swiftshader_optional`.
- **One file of strings a language**, not four (`translate_genders`): the
  three more held no string.

What it gave on the MacBook, Navi built the same way against each:

| | First archive | Second |
|---|---|---|
| The framework | 348 MB | 325 MB |
| The archive the build takes | 142 MB | 136 MB |
| Navi.app | 381 MB | 358 MB |
| Memory at rest, one page (`phys_footprint` of every process) | 260 MB | 260 MB |
| Speedometer 3.1, mean of four runs taken in turn | 38.9 | 44.4 |

Tried with a page of its own: H.264 plays, AAC decodes, HEVC, MP3, VP9,
AV1 and Opus are said playable, WebGL is on ANGLE's Metal renderer and
WebGPU gives an adapter. Speedometer was served from the machine itself
and run with the windows that are covered kept awake, while the machine
was in use: each run varies by three or four points, and the second
archive was ahead in each of the four pairs, by 14 % on the whole.

On Windows (x64, built on the PC with the same recipe, SwiftShader kept:
the patch that makes it optional is for a Mac bundle), `libcef.dll` is
304.9 MB against 302.5 MB as published, the 2.4 MB being the codecs; the
archive is 182 MB, and the packaged program 466 MB. An H.264 file with AAC
sound plays in Navi's own package, through its sandboxed launcher. Its
speed was not measured: Speedometer wants the window in front, and the
PC was in use.

What is left of the size on a Mac is the binary (248 MB), the strings of 55
languages (44 MB), `resources.pak` (22 MB, most of it the pages of
Chrome's own interface, which Helium's patches cut down) and ICU's data
(10 MB).

## The patch for macOS

Studied on 2026-12-19 in the sources of Chromium 158 and CEF 8127.

**The gap is in Chromium, not in CEF.** On Windows a Views widget can be a
child of a native window, and CEF only uses that. On macOS every Views
widget owns an `NSWindow`, a `TYPE_CONTROL` one too, and a child widget is a
child window (`ui/views/widget/native_widget_mac.mm`). Nothing lets a widget
live in a view of someone else's window. No patch, fork or pull request
doing it was found, and CEF's maintainer has written nothing on the macOS
side of issue 3294 since 2022.

**One page is one widget, whatever we do.** CEF's documentation
(`cef_types_runtime.h`): "a Chrome style Window can host at most one Chrome
style BrowserView". A window of Navi's cannot be one window of CEF's
holding all its pages: each page that runs extensions is a `Browser` of
Chrome's with a widget of its own, on every system. To an extension, then,
each page is a window of one tab. Extensions that manage tabs and windows
see that; Navi's mods and spaces are its own answer there.

**Navi's side is ready.** GPUI's `NativeView` shows an `NSView` beneath the
shell's drawing, with rules for the pointer and the keys. The engine has
only to hand over an `NSView`, as it does in Alloy style today.

**Decided: an embedded bridge.** Chromium already has a seam for a widget
whose Cocoa side is somewhere else. For installed web apps the window is in
another process: the browser keeps a window never shown as its handle (a
"doppelganger" in Chrome's words) and drives the real one through an
interface of 56 calls (`remote_cocoa`'s `NativeWidgetNSWindow`), which has
one implementation today, owning an `NSWindow`. The patch adds a second:
one that puts the widget's content view in the parent `NSView`, answers
what is asked of a window with what a view can do (place, size, show,
hide), takes activation from the host's window, and says where it is on
screen so Chrome's dialogs and bubbles are placed by it. CEF then passes
the `NSView` of `SetAsChild` to the widget as it passes the `HWND` on
Windows, and its two guards for macOS go.

Set aside:

- **Moving the content view out of Chrome's window, the window kept as a
  placeholder**, as Chrome does in immersive fullscreen. Chromium's own
  code marks it fragile: private AppKit classes, a list of bugs worked
  around.
- **Chrome's window as a child window over a placeholder view**, the
  maintainer's idea of 2022: it is above the shell, and it is the window
  per page this record already rejected.
- **Extensions in Alloy style**: CEF removed them in M128.

**Audit of who reaches past the seam.** About 75 places outside tests take
a widget's `NSWindow` directly. About 45 are parts of Chrome Navi never
runs (app windows, AppleScript, the share menu, fullscreen toolbars, Chrome's
own frame); CEF has a widget class of its own. Some 15 to 20 need an
answer, each a small one:

- six in `native_widget_mac.mm`: the native view and window, stacking,
  repainting, activating on a focus request;
- the one lookup from a view to its widget
  (`NativeWidgetMacNSWindowHost::GetFromNativeView`), which already has a
  case for fullscreen;
- `WebContentsViewMac::GetTopLevelNativeWindow`, which answers the window
  the page's view is in, Navi's: 43 places of Chrome's dialogs and
  extensions go by it, and it is to answer the doppelganger, as for an
  installed web app;
- in CEF, two helpers of `view_util_mac.mm` and where the key commands are
  set up;
- menus run by Chrome's views, the watch for a click outside a bubble, one
  utility of `platform_util_mac.mm`.

None is a blocker. Three things help: a content view outside its window is
already known to Views (`kMovedContentNSView`), a page's view is attached
under whatever the widget's native view is, and whether a widget is active
is told through the interface.

Not shown by the audit, only by building: focus, input methods, dragging,
accessibility. To try first: whether the path of installed web apps can be
used whole, with the embedded bridge as the "application" that hosts
widgets, which would leave the core widget code almost untouched.

**Done on 2026-12-19, on the MacBook.** The patch exists as one commit on
CEF 8127 (`mac: Add Chrome style support with a native parent`): about 50
lines in CEF, and `views_widget_mac_embedded_3294.patch`, 311 lines added in
seven files of Chromium. In `cefclient --use-native` a page in Chrome's
style behaves as one in Alloy's: clicks, typing, Tab, Cmd+A, the keyboard
leaving for a field of the window and coming back, the window resized and
moved, select lists, Chrome's menu, a dialog of the page. In Navi, on the
branch `feature/mac-extensions`: tabs, switching and closing them, the
shell over a page, an extension added from the Chrome Web Store through
Chrome's own dialog, listed by the extensions button, its popup shown under
it. What the audit foresaw is what the patch answers; one thing it did not:
with a parent CEF made the widget without its own native widget class,
which Chrome's style then wrote past; and a page that asked for the whole
screen had Chrome put the handle window there, which the bridge now refuses.
Also tried, and working: two windows, a tab moved from one to another with
its page as it was, a video on the whole screen, printing, the page's
developer tools, a dead key, the emoji picker under the caret, dragging
inside a page, what assistive tools are told of a page, fifteen starts in a
row. Not tried: an input method with a list of candidates (none is set up
on the MacBook), a file dragged in from the Finder (a drag cannot be
simulated from there), VoiceOver itself. The patch is on our fork of CEF
(`github.com/ColinEspinas/cef`, branch `navi-8127`: upstream's 8127 and our
commit); nothing is sent to CEF's own repository until the user says so.

## The patch for printing

Written on 2026-12-22 and in the fork's `navi-8127`; on macOS from the release
`navi-158.0.7-5`. What it changes most is on Windows, whose archive is still to
be built with it: until `cef.lock.json` names one, the dialog holds up the
browser there.

Printing opens the system's own dialog, and not Chrome's preview: the engine
starts Chromium with `--disable-print-preview`, which needs no patch. On Windows, Chromium opened it on the
browser's main thread, where it runs a message loop of its own until it is
closed. Here that thread was inside `do_message_loop_work`, called by the
engine's `pump`: nothing the pages told was heard and nothing asked of them
was done, in any window, from the moment the default printer was looked up
(slow for one on the network) until the dialog closed. The keys that go
through a page, such as the one that opens the palette, were among them.

Chromium can ask for the dialog in a process of its own, the print backend
service (`EnableOopPrintDrivers`): it does by default on macOS and Linux, and
in its own tests on Windows. `win_system_print_dialog_oop` makes it the
default on Windows too. It is a patch and not a switch the engine gives,
because the switch alone is worse than the freeze: on Windows a page that
prints while another has the dialog then ends the browser, on a `CHECK`. The
patch has that page's print cancelled. It also ignores a print asked for
again while the first waits for its dialog, on every system: it made the
first fail, and opened the dialog again after it.

The dialog still belongs to its window, which takes no key or click until it
is closed, as the system has it.

**Order of work.** The bridge and CEF's part are tried in `cefclient`,
CEF's own test application, with a native parent and Chrome style on
macOS, before Navi changes. The design is put to the maintainer on issue
3294 early: whether upstream takes the patch decides what each update
costs.

## Consequences

Each Chromium update (every four weeks, and urgent security fixes) means
rebuilding CEF on both systems and rebasing our patches: hours of machine
time on the user's machines, and some work when Chromium changes what a
patch touches. A source checkout is about 100 GB and a build about 150 GB
more. Until step 3 lands, macOS stays Alloy style without extensions.
Nothing outside `crates/engine` changes for any of it.
