# Decisions

Where the design contradicted itself or the code. All settled on 2 December 2026 as proposed; the tokens carry the value under **Holds**.

| # | What | Design | Code before | Holds |
|---|---|---|---|---|
| D1 | The grid's heading | 20 px | 17 px | 20 px (`title-large`) |
| D2 | Accent in the dark theme | `accent` #0a6fe6, `accent-text` #5aa9ff | #0a72ee, #409cff | One accent in both themes; link text 5.5:1 on `card` instead of 4.8:1 |
| D3 | Sidebar, light | #e8e8ec (Library), #f4f4f6 (Loupe panel), #eeeef1 (cards) | #eeeef1 | #eeeef1 for both side panels |
| D4 | Spacing off the 4 px grid | 10 px (side panels, between cards), 14 px (toolbar) | mixed, as numbers | Kept as `inset-panel` and `inset-toolbar`; no other exceptions |
| D5 | `text-tertiary` dark on `card` | #93939b | #93939b | 4.4:1, just under 4.5:1; now #9a9aa2 (4.8:1) |
| D6 | Radii | 2, 3, 4, 5, 6, 7, 8, 9, 10, 11 px | 4 / 6 / 10 as tokens, 8 as a number | 4 / 6 / 8 / 10 / full; 5 → 6; 7, 9, 11 were half heights → full |
| D7 | Menus (Fit ▾, Import ▾, Auto ▾) | not designed | Slint's default | Shadow `menu` after macOS; a menu component is still to come |
| D8 | Button heights in the toolbar | Fit 24, Export… 26 | 24 | All text buttons 24 |
| D9 | Slider row | 32 (switches design), 34 (cards design) | 34 | 32 |
| D10 | Settings sheet | switches | checkboxes | Switches there, checkboxes in cards and lists |
| D11 | Reset in a card's heading | shown on hover over the card | shown on hover over the heading | Always shown while the card is edited and open, `text-tertiary`, `text` on hover; a folded card shows no reset and no Auto (9 December) |
| D12 | Name under a grid tile | 11.5 px | 11 px | 11 px (`caption`) |
| D13 | Histogram, light | white ground | dark ground | Dark in both themes (`scope`) |
| D14 | Shadow `lift` | light 0.25 (cards) and 0.28 (Loupe), dark 0.55 | light 0.35, dark 0.5 | light 0.25, dark 0.55 |
| D15 | Curves: reset one channel | not provided | removed; the heading's reset resets the whole curve | A "Reset" link at the end of the channels' row |
| D16 | Theme names | — | macOS, macOS Light | Studio, Studio Light: selectable on every system, no trademark in the name (3 December) |
| D17 | Sidebar | Roots as a group; Metadata in the sidebar | — | Roots chosen from the folder name's menu; actions as + and … in headings; Metadata to a right-hand info panel (not built yet) |
| D18 | Room for the controls | cards inset 10 + 12 px, scope 144 px, icon buttons 20 px | — | Cards inset 8 + 8 px and a label column that grows only past the default panel, so a track is 152 px against Charcoal's 160; scope 128 px, so the first card starts where Charcoal's first section does; click targets as Charcoal's (22, 24 px). After the maintainer's review of earlier redesigns (#108, #138): the panel's width and height are the scarce thing (9 December) |
| D19 | Inspector sections | rounded cards, white in Studio Light | flat, a shaded header and a hairline (maintainer, #108) | Flat: a tinted heading strip (`section-strip`) and an 8 px gap, no box round the body; the gap stays to set sections apart. The scope's corners `radius-group`. A preset's bin stays at the pointer only, with Remove… in its menu as the way in that always shows (9 December) |
| D20 | Auto and Reset | `accent-text` links | grey: blue means chosen (maintainer) | Grey actions, `text` under the pointer; links that lead on stay blue. Curves' Reset says its channel at the pointer; the scope's readout on its own plate over the marks; an empty field shows a dash (9 December) |
| D21 | Sidebar group headings | 11 px `caption-strong` in `text-tertiary`, chevron at the pointer | — | The inspector's heading: a `section-strip` strip, `headline` in `text`, the chevron always shown; where a group begins reads at a glance, as on the right (16 December) |
| D22 | Inspector sections and sliders | — | D19's strip behind every heading, a ring before the title | A section is a row: icon, name (`section-title`), the accent's dot while it changes the frame, folded what it holds; the strip only while open, a hairline under each; the switch an eye after the name, Reset a word, grey with nothing to reset. A slider's name and value on a line over a track the row's width (`slider-row` 40, `slider-words` 18). Sidebar groups take the look at 30 px. Tabs as words on the icons' edge, Cull at the end; the scope's views over its foot at the pointer, the scope 152 px. The panes' arrows are tabs of their panes. Controls (buttons, pop-ups, fields) 28 px, the toolbar's height, in place of D8's 24: they read flat beside the rows. A pop-up's list as wide as its longest name. The black and white's filters as swatches with their names. Curves name their quarters and mark moved channels; the mixer shows the picture's hues (17 December, note studio-inspector-as-rows) |
