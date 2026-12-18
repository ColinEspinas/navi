# Releasing

A release is made by pushing a tag that names the version the workspace
has in `Cargo.toml`:

1. Set `version` under `[workspace.package]` in `Cargo.toml` to the new
   version, commit, and push.
2. Tag that commit `v<version>` and push the tag: `git tag v0.2.0` then
   `git push origin v0.2.0`.

The [build workflow](../.github/workflows/build.yml) then builds and tests
Navi on Windows and macOS, refuses a tag that is not the version in
`Cargo.toml`, and publishes the release with:

| File | For |
| --- | --- |
| `Navi-windows-x64.zip` | People installing on Windows, and the browsers updating there. |
| `Navi-macos-arm64.dmg` | People installing on a Mac. |
| `Navi-macos-arm64.zip` | The browsers updating on a Mac: the application alone. |
| `navi-release.json` | The manifest the browsers read: the version, and each package's address, size and SHA-256. |
| `navi-release.json.sig` | Its Ed25519 signature. |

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
