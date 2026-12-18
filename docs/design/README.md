# greycard Studio

The design system of greycard's two Studio themes, **Studio** (dark) and **Studio Light**: made after the Mac, and available on every system. On the Mac the toolbar is the title bar too; on Windows and Linux it sits under the system's title bar. It sets every value once: type, colour, spacing, radii, fixed sizes and the components. The design canvas and the Slint code follow it. The other themes (Charcoal, Grey, Light, Lambda) are not covered here and stay as they are.

**Status.** A proposal, not yet taken up by the maintainer: it covers the Studio themes alone, and the other themes stay as they were, pixel for pixel.

**Where it lives.** The source is the repository's `docs/design/` folder: `tokens.json` holds the values, this README the rules, `components.md` the components and `decisions.md` the record of conflicts settled. A test (`crates/greycard-slint/tests/design_tokens.rs`) holds `ui/theme.slint` to `tokens.json`, and another (`tests/studio_tokens.rs`) keeps numbers and colours out of the Studio branches of the Slint files (note studio-themes-and-their-tokens).

## Principles

1. **The photo first.** The interface is grey and quiet so colour can be judged. Surfaces, not borders, and no boxes: the inspector's sections lie flat on the panel, a tinted heading strip and a gap marking where each begins; nothing has an outline or a shadow but a lifted knob or segment, and hairlines (`line`) only separate groups.
2. **Blue means changed or chosen.** `accent` is for the chosen row, a set dot, the fill of a moved slider. Otherwise only the one primary button is blue, and a link that leads on (Fit this camera's look…) is `accent-text`; an action in a heading or at a row's end (Auto, Reset) is grey, `text-secondary`, `text` under the pointer. Nothing is blue for decoration.
3. **One reading size: 13 px.** Everything read or clicked is `body`. 12 px (`callout`) only for numeric values and segments inside cards. 11 px (`caption`) only for metadata, never for something clicked.
4. **Same row, same height.** Things side by side share a height from the size tokens, and their text sits on one line.
5. **Every function has a visible way in.** Hover may tidy up (a delete icon in a row), but is never the only way to a function.
6. **One primary button per window or sheet.**
7. **Light and dark are built alike.** Only colours change, never sizes or structure.
8. **The picture and the controls keep their room.** A slider's track and a list's click targets are as large as in Charcoal, and the inspector's head no taller, so a 768 px laptop loses nothing to the theme.
9. **No free values.** A size or colour the system lacks goes into the system first, then into the code.

## Type

The system font, Slint's default: SF Pro on the Mac, Segoe UI on Windows. Sizes are tuned to SF Pro. Nine styles:

| Style | Size / line | Weight | Used for |
|---|---|---|---|
| `title-large` | 20 / 24 | 600 | The grid's heading ("30 frames") |
| `title` | 15 / 20 | 600 | A sheet's title |
| `headline` | 13 / 16 | 600 | Card titles, the file name in the toolbar |
| `body` | 13 / 16 | 400 | Lists, labels, checkboxes, menus |
| `body-medium` | 13 / 16 | 500 | Buttons, toolbar segments |
| `callout` | 12 / 16 | 400 | Numeric values, segments in cards, status bar |
| `callout-medium` | 12 / 16 | 500 | A card heading's link |
| `caption` | 11 / 14 | 400 | Counts, paths, camera data (`text-tertiary`) |
| `caption-strong` | 11 / 14 | 600 | Not used since D21; the sidebar's headings are `headline` |

No text in capitals, no other sizes. Numbers in sliders and fields use tabular figures.

## Colour

Three text levels on five surfaces, one accent.

- **Surfaces**, back to front: `canvas` (behind the photo), `sheet` (the grid), `window` (the window's ground), `sidebar` (both side panels), `card` (cards, menus), `toolbar`. Plus `plate` behind grid tiles and `scope` behind the histogram and vectorscope.
- **Control fills** as veils, so they work on any surface: `field` (at rest), `control` (grey button), `control-hover`, `control-pressed`, `segment-on` (chosen segment).
- **Text**: `text` → `text-secondary` → `text-tertiary`. Every level reaches at least 4.5:1 on its surfaces.
- **Accent**: `accent` for fills, `accent-text` for words, `on-accent` on top of it.
- **States**: `red`, `yellow`, `green` only for warning, notice, success.

## Spacing

The 4 px grid of `theme.slint` (`space-1` 4 to `space-5` 24) plus two named insets from the design: `inset-panel` 8 px for the side panels and between cards, `inset-toolbar` 14 px in the toolbar. `space-0` 2 px only as a segmented control's inner margin.

## Radii

`radius-sm` 4 (checkbox) · `radius-md` 6 (button, field, row, segment option) · `radius-group` 8 (what encloses several things: segmented control, tile, the scope) · `radius-lg` 10 (sheets) · `radius-full` (dot, knob, track). An inner corner is smaller than the outer corner around it.

## Sizes

Toolbar 52 · toolbar icon button 28 · button, field, segment option 24 · segment option in a card 22 · list row 28 · sidebar heading 30 · card heading 36 · slider row 32 · checkbox and slider knob 14 · status dot 16 · track 4 · scope 128 · click targets: a row's star or bin 22, an icon button 24. All are tokens under **Size**.

## Icons

Line icons with a 2 px stroke and round ends: 16 px in the toolbar and rows, 12 px for chevrons and in headings. Colour `text-secondary`, `text` under the pointer. No filled icons, no emoji.

## Components

Toolbar, Button, Segmented, TextTabs, Checkbox, StatusDot, Card, Slider, Sidebar, Sheet, Tile; see `components.md`. Not yet specified: menus, text fields, tooltips, progress, empty states.

## From the system to the code

Each token's usage note names its property in `theme.slint` (for example `card` → `Theme.section-card`). Under a Studio theme (`Theme.mac` in the code) a site names a token, never a number. The section **Code audit** lists where the code still differs from the system.

## How we work

1. Anything new or changed comes here first: a token, a rule, a component.
2. Then onto the design canvas, with values from here only.
3. Once agreed, into the code, with tokens only.
4. Checked in the real app, beside the design, in light and dark.
