# Releasing

A release is made by pushing a tag that names the version the workspace
has in `Cargo.toml`:

1. Set `version` under `[workspace.package]` in `Cargo.toml` to the new
   version and write the release's notes (see [What's new](#whats-new)
   below), commit both together, and push.
2. Tag that commit `v<version>` and push the tag: `git tag v0.2.0` then
   `git push origin v0.2.0`.

The [build workflow](../.github/workflows/build.yml) then builds and tests
Navi on Windows and macOS, refuses a tag that is not the version in
`Cargo.toml`, and publishes the release with:

| File | For |
| --- | --- |
| `Navi-windows-x64-setup.exe` | People installing on Windows: installs for the user alone, in their own programs folder (`scripts/installer-windows.ps1`, `packaging/`). |
| `Navi-windows-x64.zip` | The browsers updating on Windows, and people who would rather unzip it. |
| `Navi-macos-arm64.dmg` | People installing on a Mac. |
| `Navi-macos-arm64.zip` | The browsers updating on a Mac: the application alone. |
| `navi-release.json` | The manifest the browsers read: the version, and each package's address, size and SHA-256. |
| `navi-release.json.sig` | Its Ed25519 signature. |

## Our CEF

Navi is built with a CEF we build ourselves (see
[ADR 0006](adr/0006-own-cef-build-for-extensions-on-macos.md)), on a Mac
and on Windows. `cef.lock.json`, at the top
of the repository, names the CEF version the `cef` crate is for and, for
each system, the archive of a release of our fork of CEF and its SHA-256.
`scripts/fetch-cef.py` puts the archive of the system it runs on where the
build looks for CEF, and the build pipeline runs it before building. A
system the file names no archive for is built with CEF as it is published.

To build with it on your own machine, run `python3 scripts/fetch-cef.py`
once, and again when `cef.lock.json` changes.

How our CEF is built, changed and kept up with Chromium is in the fork, on
the branch for the CEF version, in
[`navi/README.md`](https://github.com/ColinEspinas/cef/blob/navi-8127/navi/README.md).
In short, on the machine that builds:

1. `python3 navi/build.py all` builds CEF with what `navi/recipe.json`
   says and packs it.
2. `python3 navi/build.py publish navi-<CEF version>-<n>` uploads the
   archive to a release of the fork, and ends with the lines for
   `cef.lock.json`.
3. Put them in `cef.lock.json`, commit and push: the pipeline builds and
   tests Navi with it.

## What's new

The first start after an update offers the "What's new" page
(`about:whats-new`), which shows the notes in
`crates/app/assets/whats-new/releases.json`. The next release's notes are
written as the work is done, in a **draft**, the first of `releases`:

```json
{
  "version": "0.4.0",
  "draft": true,
  "headline": "A sidebar that keeps up with you",
  "text": "Folders with a mark of their own, and spaces under two fingers.",
  "features": [
    {
      "title": "Swipe between spaces",
      "text": "Swipe the sidebar with two fingers to go to the next space.",
      "image": "swipe.webp",
      "layout": "beside",
      "ground": "sea",
      "bleed": true
    }
  ],
  "changes": ["Shift+Enter on a link opens it in a peek."]
}
```

A draft shows at the top of the page in debug builds alone, with its
pictures, which release builds leave out. To release it, take `draft` out,
set `date`, and put its `version` in `Cargo.toml`, in one commit.

Of a release:

- `version` is the one set in `Cargo.toml`, written as it is there,
  without a `v`. `date` is the day of the release, as `2027-01-15`.
- `headline` says what the release is about in a few words, and `text` in a
  sentence. Leave both out for a release of fixes.
- `features` are the big things, each shown as a card, and `changes` the
  smaller ones, one line each, listed under "Also new". Leave out fixes no
  one would look for. A release needs at least one feature or one change.

Of a feature:

- `title`, a few words, and `text`, two or three plain sentences that say
  what it does and how to reach it. Never make Navi the subject: "Tabs open
  faster", not "Navi now opens tabs faster".
- `image` names a picture in the same folder; leave it out when there is
  nothing worth showing. A PNG, a JPEG or a WebP, of 1 MB at most: it is in
  every download. An **animated WebP is a clip**, and plays while it is in
  view. A clip shows a motion; what holds still is better shown by a still
  picture. Every file in the folder is built into the browser, so one no
  feature names is refused.
- `layout` is the room it takes:

  | Layout | On the page | Make the picture |
  | --- | --- | --- |
  | `hero` | Across the page, first, with a larger title. One a release: what it is about. | 1700 pixels wide |
  | `wide` | Across the page, alone in its row. | 1700 wide |
  | `beside` | Across the page, the words beside the picture. The picture changes sides from one to the next. | 1000 wide |
  | none | Half of a row, two by two, in their order. | 800 wide |
  | `small` | A third of a row, after the others. What a feature without a picture is. | 500 wide |

  The widths are those the picture is shown at on a retina display, on a
  ground. Two pictures sharing a row need the same shape for their words to
  line up. Alternate the layouts for a page that does not read as one long
  stack.
- `ground` is what the picture is set on, drawn by the page in light and in
  dark: `dusk` (blue to purple), `dawn` (orange to pink), `sea` (cyan to
  blue), `meadow` (green to cyan), or `plain`, for a picture with colours of
  its own. The page rounds the picture's corners and gives it a shadow, so
  the picture is the bare part of the window. Without a ground it fills its
  place as it is, as those of 0.2.0 do, whose ground is in the file.
- `bleed` has the picture run off the ground's right and bottom edges: for
  a part of a window that goes on past what is shown.
- `caption`, a few words under the picture, for what the text does not say.
- `waits_for`, in a draft alone, says what the feature waits for, such as a
  branch to be merged. Notes that still have one are refused once they are
  no draft.

[Making the pictures](whats-new-media.md) has the tools that make them.

`cargo test -p browser whats_new` checks the file: that it reads, that the
versions are newest first and the newest that is out is the one in
`Cargo.toml`, and that each picture named is there. The release's build runs
it too, so a release without its notes does not go out.

To see the notice on a test profile, set the version it last ran in its
`last-version.json` to an older one, as `{ "version": "0.0.1" }`, or
delete the file, and start the browser on it.

## The signing key

The browsers follow a manifest only when its signature is that of the key
whose public half is built into them (`RELEASE_KEY` in
`crates/app/src/updating.rs`). The private half is the repository secret
`UPDATE_SIGNING_KEY`, a PEM file, and is nowhere in the source. The release
job checks that the secret is the key the browser knows before it signs.

Keep a copy of the private key somewhere safe. Lost, no release can reach
the browsers already installed: they would have to be installed again by
hand, from a version with a new key built in. Leaked, someone else could
sign a release they would install: make a new key, build it in, and publish
a release signed with the old one that carries the new.

A new key is made with OpenSSL:

```sh
openssl genpkey -algorithm ed25519 -out update-signing-key.pem
openssl pkey -in update-signing-key.pem -pubout -outform DER | tail -c 32 | od -An -tx1
```

The second line prints the 32 bytes of the public half for `RELEASE_KEY`.

## Passkeys on macOS

macOS lets a browser use the passkeys of the system (iCloud Keychain, and
the password managers the user turned on in System Settings) only when its
signature carries `com.apple.developer.web-browser.public-key-credential`.
Chromium looks for it as a page asks (`ProcessHasEntitlement`,
`device/fido/mac/icloud_keychain_sys.mm`), and without it says that this
computer has no passkeys of its own.

It cannot be added to a build signed for no one, or by this Mac's own
identity: macOS stops such a program as it starts. It takes, in order:

1. An Apple Developer account of an organization. Apple's page on the
   entitlement says its Account Holder asks for it, at
   <https://developer.apple.com/contact/request/macos-browsers-passkeys/>.
2. Once granted, a Developer ID provisioning profile for
   `com.colinespinas.navi` that has it, kept in the bundle as
   `Contents/embedded.provisionprofile`.
3. The application signed with the Developer ID and an entitlements file
   that names it with the application's and the team's identifiers. The
   helpers inside do not carry it.

`scripts/bundle-macos.sh` does none of this yet.

## Trying an update

`NAVI_UPDATE_FROM` names another place to find the newest release, a
folder served over HTTP with `navi-release.json`, its signature and the
packages it names. What is found there is followed only when it is signed
with Navi's key, as from GitHub. Set, it also has a profile named with
`BROWSER_PROFILE` update, which it otherwise never does:

```sh
NAVI_UPDATE_FROM=http://127.0.0.1:8796 BROWSER_PROFILE=/tmp/trying navi
```

The browser looks half a minute after it starts, or at once from
**Settings → General → Updates → Check now**.

## The icon

The packages take the icon from `crates/app/assets/icon`: `navi.ico` is
built into `navi.exe` on Windows, `navi.icns` goes in the application on a
Mac. Both are made from the SVG files beside them, which are the sources:
`navi.svg`, and `navi-small.svg` for 40 pixels and less, where the grain
would turn to noise. After changing one, make the files again and commit
them:

```sh
cargo run --release --manifest-path tools/icons/Cargo.toml
```
