**Installing.** Windows: run `Navi-windows-x64-setup.exe`. It installs Navi for
you alone, with no administrator rights, and adds it to the Start menu.
`Navi-windows-x64.zip` is the same browser to unzip and run where you like. macOS (Apple silicon): open `Navi-macos-arm64.dmg` and
drag Navi to the Applications folder.

Navi is not yet signed by a known developer, so the system asks once before
it runs. On Windows, SmartScreen: **More info → Run anyway**. On macOS, after
dragging it to Applications, run once:

```sh
xattr -dr com.apple.quarantine /Applications/Navi.app
```

or open it, then **System Settings → Privacy & Security → Open Anyway**.

**Updating.** An installed Navi finds this release by itself, fetches it,
checks its signature and installs it the next time it starts (Settings →
General → Updates). Your profile and your mods are not touched.

`navi-release.json` and its signature are what installed browsers read;
`Navi-windows-x64.zip` and `Navi-macos-arm64.zip` are what they update from.
