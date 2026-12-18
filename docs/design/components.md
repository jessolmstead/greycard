# Components

The Studio themes' components. Live previews are in the design system artifact; values are the tokens of `tokens.json`.

## Toolbar

The title bar and toolbar in one: window buttons, view, title and the window-wide actions in a 52 px bar.

**Left to right**, gaps of `inset-toolbar` (14 px):
1. Window buttons, on the Mac only (macOS draws them, on the bar's middle line, in `traffic-lights` 84 px); on Windows and Linux the toolbar sits under the system's title bar
2. Sidebar on/off: icon button, `toolbar-button-width` × `toolbar-button` (30 × 28)
3. Library / Loupe: segmented control at window size, each option `view-segment` 108 px
4. Title, centred: in the Library the folder name (`headline`) with its path below (`caption`); in the Loupe the file name (`headline`), the folder after it in `text-tertiary` regular, exposure and camera below (`caption`)
5. Undo, Redo: icon buttons (30 × 28), `space-0` apart
6. Fit ▾ (Library: Import ▾): grey `control` button
7. Export…: the window's one primary button, `toolbar-action` 96 px wide

Every control on the bar is `toolbar-button` 28 px tall: the view pair, the icon buttons, Fit, Import…, Export….

**Rules**
- Only actions for the whole window; what concerns one card belongs in the card.
- Exactly one primary button.
- Ground `toolbar`, a `line` hairline below.

Code: `app.slint`, height `Theme.toolbar-height`; the window buttons in `panel/traffic_lights.rs`.

## Button

Buttons at one height (`control-height`, 24 px) and three weights: primary, grey, plain; plus the link.

| Kind | When | Looks |
|---|---|---|
| Primary | The one main action of a window or sheet (Export…) | `accent`, text `on-accent` `body-medium` |
| Grey | An action with a menu, or a secondary one (Fit ▾, Auto ▾, Import ▾) | `control`, hover `control-hover` |
| Plain (icon) | Tools: Undo, Redo, dropper, sidebar | no ground, icon `text-secondary`; hover `control-hover` |
| Link | A way on (Fit this camera's look…, Open profiles folder) | `accent-text`, `callout-medium` |
| Action | A section's one quick action (Auto), a part's reset (Reset) | `text-secondary`, `text` under the pointer, `callout-medium`: an action, not a choice, so not blue |

**Rules**
- Button text is `body` (13 px), never 11 px.
- Disabled is 40 % opacity and keeps its place.
- Plain icon buttons are 30 × 28 in the toolbar, 24 × 24 elsewhere.

Code: `PanelButton` in `controls.slint` (`flat`, `segment`).

## Segmented

A segmented control chooses between equal options, exactly one of which holds; none of them is "off".

Two sizes:
- **Window** (Library / Loupe, Cull/Develop/Crop/Masks/Retouch): options `control-height` 24 px, text `body-medium` 13 px.
- **In a card** (Display curve, Parametric/Point, scopes): options `segment-height` 22 px, text `callout` 12 px. Each option has at least 10 px either side of its words.

Both: inner margin `space-0`, outer corners `radius-group`, options `radius-md`, every option `medium`. The control is 26 px (card) or 28 px (window) tall.

The chosen option lies on `segment-on` with the `lift` shadow, text `text`; the others `text-secondary`.

**Not for** on/off (use a checkbox) or more than five options (use a menu). Exception: the Settings sheet's theme row has six options and writes them at 11 px until it becomes a menu.

**Beside a control of another kind**, the other one is an outline: no ground, a 1 px `line-strong` border, `radius-group`, the same height, filled with `segment-on` only while on, and `inset-toolbar` 14 px apart. So Cull (a mode) stands beside Develop/Crop/Masks/Retouch (tabs), and Selection (a filter) beside the scopes, without reading as one more option. No icon: the options beside it have none.

**On a ground of its own** (the scope's views under the scope) the row has no ground and no frame: the options lie on the scope's dark ground in the scope's own colours (`scope-text`, `scope-text-strong`, the chosen one on `scope-segment-on`), the same in both themes, so scope and row read as one instrument. A control of another kind beside it (Selection) stands past a 1 px `scope-line` hairline, unframed, filled only while on. Inside a box, no frame in a frame.

Code: `Segmented` in `controls.slint` (`large` for the window size, `outlined` for the outline, `grounded: false` for no ground); the chosen option `Theme.seg-on`.


**When its words do not fit** (D22): under Studio a row of more than five options, or of three or more with less than 12 px either side of an option's words at the width it is given, or squeezed under its own width, is a pop-up at `control-height`, its words the options' labels; so is any row, two options too, whose words would be cut or come within 8 px of each other. Unless an option cannot be chosen, which a pop-up cannot grey.
## ComboBox

A pop-up menu of a list's names (`kit/combo.slint`), `label` for a screen reader. Elsewhere Fluent's combo box; under Studio (D22) a Mac pop-up button: `Theme.control` ground, `radius-md`, the name at `body-or-sm`, a chevron; its list as wide as its longest name, the chosen one checked and opening over the button, rows `control-height - space-1`, the accent behind the row under the pointer or the keys, twelve rows at the most.

## Filter swatches

The black and white's color filters under Studio (D22): a `control-height` disc of each filter's color, its name under it at `font-xs`, None an empty ring struck through; the chosen one ringed 2 px in `text`, its name `text` and medium, the rest `text-secondary`. A radio group to a screen reader. Elsewhere the row of segments. Under Studio "Filter" over the row and "By color" over the bands' swatches (`font-sm`, `text-secondary`), and under each band a bar of its weight from a hairline through the middle of a `control-height` row, a third of the swatch wide, in the band's color; the chosen band's at full opacity, the rest at 0.55.

## TextTabs

Words as tabs, for a second level of choice inside a card when a segmented control already sits above.

Example: Curves has Parametric/Point as a segmented control and below it the channels RGB, Red, Green … as text tabs. Two segmented controls stacked would be too heavy.

- Text `callout` 12 px, not chosen `text-secondary`
- Chosen `accent-text`, semibold, a 2 px `accent` line below
- Gap `space-4` 16 px
- A `Reset` action at the row's end resets the chosen tab only (in Curves, the channel), which its hover text names (Reset Red)
- A 4 px `accent` dot after a tab's words marks it (`marks`): Curves' moved channels
- The inspector's tabs (D22): Develop, Crop, Masks and Retouch as text tabs at `body` 13 px over a `line` hairline, Cull a tab of its own at the row's end that Rust makes current or refuses (`picks` false)

Code: `TextTabs` in `controls.slint`.

## Checkbox

The checkbox turns an option within a card or list on and off (As shot, Subfolders, the camera profile's options).

- Box `checkbox` 14 px, `radius-sm`, 1.5 px border `text-tertiary`
- Checked: `accent` with a white check
- Box before the words, `space-2` apart; words `body` in `text`
- Disabled: 45 % opacity

Whole sections are switched by the status dot in the card heading, not by a checkbox. Switches appear only in the Settings sheet.

Code: `Toggle` and `Switch` in `controls.slint` draw this checkbox under Studio; `Toggle { as-switch: true }` keeps the switch.

## StatusDot

Since D22 there is no dot before a section's title. Whether a section is edited reads from its name and the `edited-dot` after it; its switch is an eye after the name (see Card).

| State | Looks |
|---|---|
| Untouched | icon and name `text-secondary`, name regular |
| Edited and on | icon and name `text`, name semibold, `accent` dot (`edited-dot`, 6 px) after it |
| Off | eye struck through, always shown; name `text-tertiary`, body at 45 % |

Code: the heading in `Section` (`kit/section.slint`).

## Card

The inspector's section for one develop step. Despite the name it is no card: a row on the panel (D22), its sliders under it while open.

**Measures**
- Row `section-row` 44 px: icon (`icon`), name (`section-title` 14 px), the edited dot, then at the end, folded, what the section holds (`summary`, `callout` in `text-tertiary`), open, its action and Reset
- Open, the row lies on the tinted strip (`section-strip`, corners `radius-sm`); folded, on the panel. Under the pointer `control`. A `line` hairline under every section, open or folded
- Body inner margin `space-2` at the sides and below, `space-3` above, so the first control (Crop's buttons, Culling's Picture) does not lean on the strip; no ground, border or shadow round it, nor round a group inside it (a mask's name and sliders lie on the panel too)

**Heading**
- No chevron: the whole row folds and opens
- The switch, where the section has one: an eye after the name, shown while the section is open, off, or under the pointer; struck through while off
- An action (Auto) for the section's one quick action, grey, only while open
- Reset in words at the row's end while open: `text-secondary`, `text` under the pointer, `text-tertiary` while there is nothing to reset. It resets the whole section. Folded there is neither Reset nor the action
- Folded: the summary, the first moved slider by name and value and how many more (`Summary.of`), or what the section holds (the look, the camera profile)

**Foot**: a setting of the view rather than the picture (Display curve) stands under a `line` hairline, on one row with its label.

**A list in the card** (Look, Camera profile): no ground or outline of its own; rows `radius-sm`, `control-hover` under the pointer; the chosen row a check (`icon-small`, `accent-text`) at its end and its words `body-medium`, never a fill.

**Not in the card**: second reset buttons below that do what the heading's does. A reset of only a part (Curves' chosen channel) is a grey `Reset` at the end of the row it belongs to.

**Curves**: the point curve names the input's quarters along its top (Shadows, Darks, Lights, Highlights) in `scope-text`; a channel's moved curve puts a 4 px `accent` dot after its name in the channels' row.

**Color mixer**: over the swatches, `hue-bars` 48 px of the picture's hues, a bar each 5°, in its hue; the chosen band's stretch lit with `section-strip`.

**Scope views**: RGB, Wave, Parade and Vector over the scope's foot at the left, shown while the pointer is over the scope (not its top 16 px, the clipping marks') or Selection is on, `space-1` in, on a veil of `scope` at 80 %, each with `space-2` either side of its words; Selection after a `scope-line` hairline only while a mask can weigh the scope.

**Scope readout**: the numbers under the pointer stand on the `scope` ground with a `scope-line` edge, over the marks, in `scope-text-strong`.

**A field with nothing to show** (Curves' In and Out with no point chosen) shows a dash, not an empty box.

Code: `Section` in `kit/section.slint`.

## Slider

A slider: its name and value on one line, the track under them across the row's width (D22). Blue shows what has changed.

**Measures**: row `slider-row` 40 px; the line of words `slider-words` 18 px, the track's middle 8 px under it, 12 px from the track to the next name. The track runs the row's width less half a knob at each end, so the knob at an end stays within the row (about 300 px at the default panel, against Charcoal's 160 beside a label column); track `track-height` 4 px; knob `knob-size` 14 px, white with `lift`.

**Text**: name `body` in `text-secondary`; value `callout` with tabular figures at the line's end, `text-tertiary` at the default, `text` once moved. Values keep one format per card (EV to two places, contrast `1.00`, tint signed to three places).

**Fill**: at the default the track is grey. Moved, `accent` runs from the default to the value: from the middle for exposure and highlights, from the left edge for a strength from 0, on the track's own scale (a logarithmic one too). A 2 × 8 px tick in `text-tertiary` marks a default that is not at an end.

**Tinted tracks** (temperature, tint, saturation) show their gradient instead of a fill, and no tick.

Code: `EditSlider` in `kit/slider.slint`.

## Sidebar

The left sidebar arranges sources and history in flat groups with one heading, one row and at most one blue row.

**Structure**
- Library: Open folder…, then the folder name (`headline`) with "in Lightroom ⌄" (`caption`), whose menu chooses and manages the roots; then Folders, Collections, Export queue. No Roots group (it stays only while no folder was ever opened). Metadata belongs in a right-hand info panel (not built yet).
- Loupe: Navigator, the folder name, Folders (folded, the open folder named in its heading), Presets, Snapshots, History. No Open folder… here once a folder is open: the folder name's menu and the Library have it.
- At the foot Settings, Help, Report as icon buttons under a hairline.

**Group heading** (`sidebar-head`, 30 px): the inspector's section heading in the left pane (D21)
- A tinted strip, `section-strip`, corners `radius-sm`; `control` under the pointer
- Name `headline` in `text`, on the rows' left edge (`space-2`)
- At the right at most one extra: a count (`caption`), a checkbox (Subfolders), action icons, or a link at 11 px
- Chevron `icon-small` in `text-tertiary`, always: folded (›) or open (⌄). A click on the heading folds.

**Rows**
- `list-row` 28 px, `radius-md`, inner margin `space-2`, text `body` in `text`; count at the right `caption` in `text-tertiary`, tabular figures
- Hover `control-hover`; a row's actions (the bin) appear only then, and its menu (right-click) has each of them too, so none is reached by hover alone
- Chosen `accent` with `on-accent`, count `on-accent-muted`. At most one chosen row in the sidebar: what the window shows (Library: the open folder; Loupe: the current history step)
- Folder tree: 16 px deeper per level (`icon-small` + `space-1`), a triangle before; the open folder always marked
- Groups in a list (Presets: Favorites and the user's groups) are its tree, as the folders' years are: the triangle first (`icon-small`), the group's name in the rows' own `body` and colour, never a heading's; its presets one step in (`icon-small` + `space-1`), a preset in no group where a group's name is
- A row's marks at the end (a favorite's star, a count) end in one column; a row's action (the bin) comes before them, only under the pointer. Star and bin each `row-action` 22 px wide, as Charcoal's: the click targets do not shrink
- The rows, a chosen row's fill too, end short of the scroll bar: the list keeps its band clear

**Actions**: no full-width grey buttons. A "+" in the heading adds (collection, preset, snapshot), a "…" opens a menu (import, sync). Icon buttons `icon-button` 24 px, icon `icon-small` in `text-tertiary`, `text` on `control-hover` under the pointer.

**Empty**: one line in `caption`, `text-tertiary` ("None yet."), no explanations.

**Apart by space, not lines**: `inset-panel` 8 px over every group's heading but the first, folded or open, as between the inspector's sections: nothing moves when a group folds. No hairlines between groups.

**A list that scrolls** fades into the sidebar's ground over its last `list-row` while more of it lies below, so the last row in sight never reads as cut by the next heading.

Ground `sidebar`, inner margin 12 px at the top, `inset-panel` elsewhere.

Code: `presets.slint`, `history.slint`, `collections.slint`, `folders.slint`, `roots.slint`, `recent.slint`; headings in `Section` (`flat`, `add-words`, `more-words`, `flat-note`) and `HeadIcon` in `controls.slint`.

## Sheet

A sheet sets or asks something over the window: Settings, Export, Import, Lightroom, Match, and the small dialogs (rename, remove, delete, overwrite, time shift, and the rest). Each keeps its layout; under Studio it takes the system's type and lists.

**Card**: ground `sidebar`, `radius-lg`, a `line` hairline, over the dimmed window with the window's shadow: a sheet is a window, not a card. Margins `space-5`.

**Text**
- Title `title` (15 px, 600)
- A heading within a sheet (Settings: Appearance, Workspace, …) `headline` in `text`, sentence case, a `line` hairline above every one but the first
- Labels, lines, a path beside its label, words beside a field (%, px, MB): `body`
- A note under a control (what it does, when it applies) and a list of files: `caption` in `text-secondary` or `text-tertiary`, as in the main window
- A key's chord in Settings › Keys: `callout`, a value

**A list in a sheet** (Settings' categories): the sidebar's rows, `list-row`, `radius-md`, the chosen one `accent` with `on-accent`, no box round them.

**Buttons**: at the foot, one primary (Button).

**Exception**: the Settings sheet's theme row stays at 11 px until it becomes a menu.

Code: `panel/*-sheet.slint` and `panel/deliver.slint` (Export); title `Theme.title-weight`, text `Theme.body-or-sm`.

**Settings** (D22): rows 16 px apart (`space-4`), 12 under a heading (`space-3`), 16 before a group's closing rule and 4 after it; headings `section-title`. A choice of more than four options that would crowd a row of segments is a pop-up (Theme).
## Tile

A grid tile shows a photo on a plate with its file name below.

- Plate `plate`, `radius-group` 8 px; the photo fitted inside (portrait or landscape), 2 px corners
- Chosen: a 2 px `accent` ring around the plate, not the photo; name `accent-text`
- Name `caption`, centred, `text-secondary`
- All tiles of a row the same size; 4:3 under Studio; the grid starts on the heading's left edge
- In the filmstrip a name too long is cut at its start ("…9071464.ORF"), where camera names differ

Code: `panel/grid.slint` and `panel/strip.slint`; placement `cells::place_aspect` in Rust.
