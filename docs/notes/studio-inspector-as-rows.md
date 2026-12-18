# The Studio inspector reads as rows (2026-12-17)

The Studio inspector after D19 was flat, but every section's heading
was the same tinted strip with the same bold title and the same ring
before it: seven or nine equally loud bars down the panel, and the eye
had nowhere to start. Set beside Darkroom's panel the want was
sections easy to tell apart that do not read as a wall. What changed, all
under `Theme.mac` (Charcoal, Grey, Light and Lambda draw as before,
checked against renders of the earlier tree pixel for pixel):

**A section is a row** (D22 in `docs/design/decisions.md`): its icon,
its name at 14 px, the accent's dot after the name while the section
changes the frame, and, folded, what it holds at the row's end
(`summary`: White balance's temperature, the first moved slider and
how many more). Only the open section keeps the tinted strip; a
hairline under each section sets them apart. An untouched section's
name is grey and regular, an edited one's bright and semibold, so what
was worked on stands out from what was not, folded or open. The icons
were already there for Charcoal's headings; Color, Color grading and
Tint get their own under Studio (Lucide's droplet, chart-pie and
rainbow), since the three shared the palette.

**The switch is an eye after the name**, shown while the section is
open, off, or under the pointer, struck through while off, where the
ring before the title switched before. **Reset is a word** at the
row's end while the section is open, grey while there is nothing to
reset; folded it is not there, as Auto is not (D11).

**The order still moves by a drag** (§689): the rows are the same
sections in the same stack, so nothing in the reordering changed. A
first sketch grouped the sections under Basic, Color, Detail and
Effects; it was dropped because a section dragged across a group's
edge would have had no group to belong to.

**A slider's name and value share a line over its track**, which runs
the row's whole width: about 300 px at the default panel against 152
beside a label column, so a fine move is finer and a long French label never
squeezes the track. Each slider is 40 px (`slider-row`): 18 px of words
(`slider-words`), 8 px to the track's middle, 12 px under it to the next
name, after the Mac's layout rules (6 px from a label to its control,
at least 12 between groups). The track is inset by half a knob at
each end, so a knob at an end stays inside the row. A sheet's sliders,
in a form whose labels stand beside their controls, keep the label
beside the track (`stacks: false`, `slider-row-inline`).

A section's body starts 12 px under its row, so the first control
does not lean on the strip, and nothing in it has a box of its own: a
mask's name, switches and sliders lie on the panel, as the
adjustments' list does. A mask's name before a section's (Mask 2 ·
Light) is in the section name's own look, so the row reads as one
name.

**The left pane's groups take the same look** at their own height:
icon, name at 14 px, the strip while open. Their rows stay 30 px
(`sidebar-head`): the pane's lists share its height, and 44 px rows
would cost the folder tree a row on a 768 px screen.

**The scope's views lie over its foot**, at their own width on a veil
of the scope's ground, shown while the pointer is over the scope, and
while Selection weighs it, with Selection beside them only while a mask
can: the rest of the time the trace has the whole instrument. The row
under it is gone, so the scope takes its room, 152 px against 128
(`scope-height`), and the first section starts where it did.

**The tabs are one row of words**, the chosen one underlined, their
words on the sections' icons' edge, with Cull at the row's end: Cull is a mode Rust enters or refuses, so its
word does not make itself current (`TextTabs.picks`).

**Curves** name the quarters of the input along the top of the point
curve (Shadows, Darks, Lights, Highlights, the parametric curve's own
words, over the grid's columns), and a dot after a channel's name says
its curve is moved, worked out in Slint from the channel's points.

**The color mixer shows the picture's hues** over its swatches, the
chosen band's stretch lit: how much of the frame as shown lies at each
5° of hue, each pixel weighed by its chroma so greys count for nothing
(`hues::hue_bins`, from the navigator's picture whenever it is made).
It is a reading of the screen, not of the edit, so a hint and nothing
more; it costs one pass over a picture a few hundred pixels across.

**The arrows that put the panes away are tabs of their panes**: the
filmstrip's sits on the strip's top edge, the side panes' on their
inner edges, each in its pane's ground with the pane's hairline round
its free sides and rounded on them, so it reads as a handle of what it
folds rather than a grey plate on the picture. A pane put away leaves
its arrow the plate it was, since there is no edge to sit on.

**Controls are 28 px** (`control-height`), the toolbar's buttons'
height, where D8 had 24: Crop's Crop and Draw, a pop-up such as
Aspect, a field, read flat at 24 beside the 44 px rows, and a pop-up
at the Fluent combo box's 32 beside a 24 px button looked like two
sizes of one thing.

**The Settings sheet takes a Mac form's room**: 16 px between rows,
12 under a heading, 16 before the rule that closes a group, its
headings at the section names' 14 px. The theme, six choices that
crowded one row of segments, is a pop-up under Studio.

**A row its words do not fit is a pop-up** under Studio
(`Segmented.pops`): more than five options, or three or more that,
stretched to the inspector's width, would leave less than 12 px either
side of an option's words, or a row squeezed under its own width.
Demosaic's six methods had a few pixels of words each; the monitor's
and the soft proof's five spaces, and the Settings sheet's five canvas
colours, ran their words into the next. Any row, two options too,
whose words would be cut or come within 8 px of each other is one as
well: two long monitor names, a long translation. A row at its own
width stays segments (the export sheet's long edge), as do two short
options. The Settings sheet's Library rows share one label column
under Studio, as wide as "JPEG beside a raw", so the RAW+JPEG row's
segments line up with the others' and are not left the width its label
spares. Not a row with an option that cannot be chosen, which a pop-up
could not show greyed, nor the scope's views or the tabs. The row is
laid out under its pop-up all the same, unseen, so the pop-up takes
the row's place and the width it asks for: choosing in one never
resizes a sheet.

**A pop-up's list is as wide as its longest name** under Studio
(`kit/combo.slint`). Fluent's list is the box's own width, so the
lens makers read "7…", "A…", "B…" and the lenses lost their focal
lengths. Studio's pop-up is a Mac one: the button in the segments'
ground with a chevron, its list over it with the chosen name checked
and under the pointer, the accent behind the name the pointer or the
arrow keys are on, a dozen rows at the most with a scroller beside
them, the window keeping it inside. The Fluent box is still laid out
under it, unseen, so every pop-up keeps the size it had, and the other
themes keep Fluent's.

**The black and white's filters are swatches** under Studio: a disc
of each filter's color (the bands' own red, orange, yellow, green and
blue) with its name under it, None an empty ring struck through, the
chosen one ringed in the text's color. Six names in a row of segments
were a few pixels each, and a pop-up hid a choice that is about
color behind words; the names keep the row apart from the bands'
swatches under it, which have none, and a step more room lies
between the two.

The two rows say what they are: "Filter" over the filters, "By color"
over the bands, and under each band's swatch a bar of its weight, up
from a middle line where its grey goes lighter and down where it goes
darker, the chosen band's at full strength. A filter is a set of the
bands' weights, and the bars show it: Red lifts red and orange and
drops blue, and the slider moves the chosen band's bar with it.

**The window keeps its least height in every theme.** Since the
Studio panel was drawn over the layout from the toolbar down, it asked
the window for no room, and the least height fell from 511 to 142 in
Charcoal too: the export sheet's card and Cancel went out of reach at
the least size. The panel says its least height (`panel-least`) and
its place in the row asks for it, less the strip and a gap under
Studio, where the panel runs past the strip to the window's foot.

Left as they were: the library's filter bar and the crop's aspect
menu.
