# Code audit

Where the code still differs from the system, as of 7 December 2026. The Studio themes only; Charcoal and the other themes are unchanged, checked pixel for pixel.

## Done

- **Tokens in `theme.slint`** for every size the Studio themes use (`radius-group`, `inset-panel`, `inset-toolbar`, `card-header`, `slider-row`, `segment-height`, `toolbar-button`, `sidebar-head`, `checkbox`, `status-dot`, `knob-size`, `scope-height`, `icon-small`, `title-large`) and the style tokens `body-or-xs`, `body-or-sm`, `callout-or-xs` (the style's size under Studio, the old one elsewhere).
- **No numbers where Studio draws**: held by `tests/studio_tokens.rs`, the `then` of a `Theme.mac ? … : …` and the element under an `if` that holds only under Studio alike. The checkbox, the toolbar's buttons and view pair, the grid's status bar and the menu chevrons name tokens (`checkbox`, `icon-xs`, `toolbar-button-width`, `view-segment`, `traffic-lights`, `status-bar` and the rest).
- **No capitals**: the mask card's component heading and the defringe's Purple and Green are in sentence case under Studio.
- **Type in the main window** by role: labels and lists 13 px, filter bar, status lines and values 12 px, notes and counts 11 px.
- **Sheets** (Settings, Export, Import, Lightroom, Match and the small dialogs) as `Sheet`: titles `title`, text 13 px, notes and file lists 11 px, the Settings sheet's headings in sentence case and its categories as a sidebar's list. Layouts unchanged.
- **Inspector lists** (Look, Camera profile): no ground of their own in the card, the chosen row a check and its words rather than a fill.
- **Folder tree**: half the sidebar's height at most; the open folder's row scrolled to, as before (§693).
- **Room as in Charcoal**: a slider's track 152 px against 160 at the default panel, the first card where Charcoal's first section starts, a list's star and bin 22 px and icon buttons 24 px (D18).
- **Components** as specified: segmented controls, cards, status dots, checkboxes, sliders, sidebar headings, the toolbar.

## Open

- **Tooltips, menus, the grid's date headings**: not specified yet.
