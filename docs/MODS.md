# Animation packs

A pack decides how everything in Brume moves: the sidebar, tabs, buttons, previews. It is one small JSON file.
The idea comes from [Zen Mods](https://zen-browser.app/mods/), with one difference. Zen draws its interface with
CSS, so its mods are style sheets. Brume's interface is native, so a pack is a list of numbers. It holds no code,
Brume keeps every number within limits, and a pack that can't be read is never used. Trying a stranger's is safe.

## Install one

1. **Settings > Appearance > Animations > Packs folder…** opens `~/Library/Application Support/Brume/mods`.
2. Put the pack's folder in it, so that you get `mods/<id>/mod.json`.
3. Reload the settings page and choose it. No restart needed. *Animation speed* works with every pack.

Brume comes with **Fluid** and **Classic**. To begin your own, copy
[`assets/mods/fluid.json`](../assets/mods/fluid.json) to `mods/<your-id>/mod.json` and change its `id`.

## `mod.json`

```json
{
  "format": 1,
  "id": "my-pack",
  "name": "My pack",
  "description": "One or two sentences for the settings page.",
  "author": "You",
  "version": "1.0.0",
  "homepage": "https://github.com/you/my-pack",
  "tags": ["animation"],
  "motion": {
    "slide": { "secs": 0.4, "curve": [0.42, 1.12, 0.09, 1.06] }
  }
}
```

`format`, `id` and `name` are required. The `id` has small letters, digits and hyphens, and is also the folder's name.
Anything left out of `motion` is as in Classic, so a pack can change a single thing.

A **curve** is the four numbers of CSS's `cubic-bezier()`; [cubic-bezier.com](https://cubic-bezier.com) draws them.
Where the second or fourth is above 1, the movement goes past its goal and springs back. `secs` is from 0 to 2.

| Part | What moves | Besides `secs` and `curve` |
|---|---|---|
| `slide` | The sidebar and toolbar in compact mode, and pages making room for them and for each other | |
| `tabs` | Tabs finding their place, folders, workspaces | |
| `pop` | What opens: previews, address, tab switcher, messages, a page joining a split | `scale`: the size it grows from, 0.5 to 1.2 |
| `fade` | What only appears or disappears | |
| `select` | The highlight going to another tab | `lead` and `trail`: a curve each for its front and back edge. The front being faster is what stretches it. `icon_tilt`: degrees the icon is knocked over. With `lead` at 0 seconds the highlight jumps |
| `press` | A button let go | `scale`: its size while pressed |
| `drag` | A tab in the hand, or a page of a split by its handle | Only `tilt` (degrees clockwise, to 15), `scale` (0.8 to 1.2), `opacity`, `lift` (solid, with a shadow; without it a page stays put while its handle is dragged) and `make_room` (the others move over before you let go) |

When macOS is set to reduce motion, packs rest unless *Smooth animations* is on.

## Share one

Put the folder in a public repository, with a `readme.md` and an `image.png` or a short video, and tell people the
folder to copy. This is also how a pack in Zen's [theme store](https://github.com/zen-browser/theme-store) looks, so
that a list of packs for Brume could later work the same way: a repository of such folders, one per pack.

## For Brume's developers

- `src/motion.rs` reads packs and has the movements. `animate`, `set_frame` and `fade` in `src/util.rs` use the pack in use.
- New interface code names a part (`motion().tabs`), not a time.
- Brume skips sections it doesn't know, so colours or sizes can join `motion` later without breaking older versions.
  Raise `FORMAT` only for a change that an older Brume would misread.
- Fluid is the default in `src/store.rs` (`pack`). Classic keeps the times and curves Brume had before packs; a test
  makes sure that what a pack leaves out falls back to it.
- Fluid's numbers were fitted to a [demo of motion libraries](https://x.com/halfxai/status/2137719526162858209), frame by
  frame; `fluid_moves_like_its_model` holds the measurements. No code or artwork comes from it.
