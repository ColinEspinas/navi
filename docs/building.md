# Building

Requirements: Rust (the toolchain is pinned in `rust-toolchain.toml`), Visual
Studio 2022 build tools with the Windows SDK, and CMake and Ninja. With
[mise](https://mise.jdx.dev) the last two come from `mise.toml`:

```sh
mise install
python3 scripts/fetch-cef.py
mise exec -- cargo run -p browser
```

`scripts/fetch-cef.py` puts the CEF we build (see
[ADR 0006](adr/0006-own-cef-build-for-extensions-on-macos.md)) into
`.cef/`, where it survives `cargo clean`: the archive `cef.lock.json` names
for your system, about 150 MB. Run it again when `cef.lock.json` changes.

On macOS the requirements are Rust, Xcode's command line tools, CMake and
Ninja. Chromium runs there only from an application bundle, so the program
is not started with `cargo run`: build, then make `dist/Navi.app` and open
it.

```sh
mise exec -- cargo build --release
scripts/bundle-macos.sh
open dist/Navi.app
scripts/package-macos.sh   # the disk image, to give to someone else
```

A bundle is signed for no one in particular, and the keychain then asks for
the profile's keys again after every build. Run
`scripts/make-signing-identity-macos.sh` once: it makes a certificate this
Mac signs its builds with, in a keychain of its own, and "Always Allow"
then holds for every build after. It means nothing to another Mac.

On Windows `scripts/package-windows.ps1` gathers the program and the engine's
files into `dist/Navi`. Only that package runs pages in Chromium's sandbox:
its `navi.exe` is CEF's sandbox launcher, which runs the browser from
`navi.dll`. `cargo run` runs `navi-app`, the same browser without the
sandbox, for development.

```sh
mise exec -- cargo test --workspace
mise exec -- cargo clippy --workspace --all-targets
```

A few environment variables help while developing:

- `BROWSER_PROFILE=<directory>` uses another profile, leaving your own tabs
  and history alone. Such a profile for trying keeps its keys in its own
  `keys` folder, readable by your account only, and Chromium keeps a fixed
  key of its own, so a build made for trying never asks for the keychain
  however often it is built again.
- `BROWSER_LOG=info|debug|trace` says more on the terminal.
- `BROWSER_SLEEP_AFTER=<seconds>` has tabs go to sleep after that many
  seconds unseen in place of what the settings say, unless they say never,
  to see it happen. Debug builds only.

Chromium logs to `engine/engine.log` in the profile, and the run before is
kept as `engine/engine.last.log`: after a crash, that is where the reason is.
The profile is `%LOCALAPPDATA%\Navi\profile` on Windows and
`~/Library/Application Support/Navi/profile` on macOS.

## When it quits on its own

The reason is often in what Chromium logged, in the profile:
`%LOCALAPPDATA%\Navi\profile` on Windows,
`~/Library/Application Support/Navi/profile` on macOS. Until Navi starts
again it is `engine/engine.log`; the next start keeps it as
`engine/engine.last.log`, and the start after that replaces it, so attach
it to the report before starting Navi twice. On macOS the system's crash
report is in `~/Library/Logs/DiagnosticReports`.
