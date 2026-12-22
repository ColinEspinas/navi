# fndn spec files

These two files are fndn's own description of itself, copied from
[fndn-ui](https://github.com/ColinEspinas/fndn-ui) (MIT). The crate's build
script turns them into Rust: nothing in `src/` repeats a value they hold.

| File | Comes from | Becomes |
| --- | --- | --- |
| `tokens.json` | `spec/tokens.json` | `fndn::tokens`: palettes, shadows, radii, sizes, durations, curves |
| `icon-paths.json` | the `iconPaths` object of `packages/core/src/icons.ts` | `fndn::IconName` and the SVG served for each icon |

## Refreshing them

From a checkout of fndn-ui next to this repository:

```sh
cp ../fndn-ui/spec/tokens.json crates/fndn/spec/tokens.json
```

`icon-paths.json` is the `iconPaths` object written out as JSON: one entry per
icon, its name to the SVG markup inside a 256 by 256 view box. The icons are
[Phosphor](https://phosphoricons.com) bold (MIT).

Some icons here are not in fndn yet: `detective`, which stands for a
private tab, `puzzle-piece`, for the extensions, `speaker-slash`, for a
muted tab, `picture-in-picture`, for a video shown in a window of its
own, `translate`, for translating a page, `key`, for a passkey, and
`rss`, for a live folder. Each is Phosphor's bold
glyph of that name, as the others are, and goes when fndn has an icon for
it: copying `iconPaths` over this file drops them, and the build then says
where they were used.

A token or an icon that is renamed or removed in fndn shows up here as a
compile error where it was used, which is the point of generating the code.
