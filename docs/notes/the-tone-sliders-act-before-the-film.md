# The tone sliders act before the film

**What was wrong.** With Film on, the six tone sliders, the picture's
own and a mask's, still shaped the print (§1013). A print has little
left at its ends. Highlights down on a pale window only greyed the
paper, where with Film off it brought the view outside back. Shadows up
on a black jacket lifted it to a flat dark grey. §1170 settled the rule,
that light goes on before the tonemapper, and left these for later.

**The rule now.** Contrast, Highlights, Midtones, Shadows, Whites, and
Blacks act on the scene before the film, for the picture and in a mask.
Nothing of the Light section is left on a print. Two splits were considered
first (#1004): three sliders before the film and three on the print gave
each slider its strongest reach, but Whites down then greyed a window
Highlights down brought back.

**How.** `FilmLight` (§1170) carries the picture's tone too, and the
masks' with their looks. The film applies its own stops, so
`finish::SceneTone` shapes each pixel at the exposure the film shows it
at and divides it back. A display curve drops a channel under zero, and
the shape with it; a film reads one as a more saturated color, so here
it is kept, at the gain the pixel's luminance took. The regions are the
scene's, as with Film off, and a reduced print reads the whole
picture's. Under a film Auto is therefore what it is without one, and
its own rules for a print are gone. With nothing left to measure on it,
a print for the window is no longer read back from the device, as §1134
had it.

**Older edits.** An edit with Film on and a tone slider set, made before
this, keeps its look. `Edit::tone_before_film` marks the new order, and
an edit without it has its sliders put on the print by the finish, as
§1013 has it: the table of the print's greys, the pivot on the print's
white, and the regions' cells measured over the print stay for that. The
print for the window is then read back for those cells from the texture
it leaves on the device.

Such an edit goes over as soon as one of the six changes, the picture's
or a mask's, by hand, by Auto, by a preset, or by a paste. All six go
together, since two orders in one picture could not be told apart by
looking at it, so that first move can show as a jump. Anything else
leaves the order alone, the film's own controls, the switches, and a
mask duplicated in the picture included, and an undo brings the old look
back with the old state. Moving the sliders' numbers over was not tried:
the print's look has no equal on the scene (the table below).

The order is settled where an edit is changed (`settle_tone_order`, with
the edit before it), not where it is recorded, so the picture under a
slider held is the one that is kept. Compress history gives each state
it makes the order of the states it stands for. The marker is taken off
an edit with no film chosen or no tone slider set, where it says
nothing. A preset and copied settings hold no order: laid on a picture,
a tone slider or a mask with one comes in before the film, whenever it
was saved. An older greycard leaves a file with the marker alone, by its
level, rather than show it another way.

**Paper white.** A film's paper sets how bright a print gets, about 219
of 255, and no light on the film takes it further. Whites and Contrast
up used to. A slider in the Film section does now: it stretches the
print's stops over mid grey so that at 100% the paper's white is the
display's. Mid grey and under stay, and one gain on the three channels
holds the hue. The print's white is read from the film model with the
print. It is the finish's, so it costs no new print. Blacks down stops
at the film's own black, and has no such slider.

**On the device.** A move of a tone slider asks for a new print. Where
the picture's own sliders are all the light there is, no mask's and no
vignette, `tone_scene.wgsl` puts them on the device's copy of the
developed picture. A move held at fit sends up its numbers and the
regions' plane, about a thousand texels wide, and no picture; the print
in full sends the picture, as an Exposure move does. The sliders'
arithmetic is in `tone.wgsl`, one text in that pass and in the
viewport's shader. With a mask's light or a vignette the stage is on the
CPU, as before.

**In the window.** The picture's sliders go the Exposure's way: reduced
while held at fit, in full at a pause and after the release. A row of
the history under the pointer shows them only once it is clicked, so the
status line names the light as not shown. A mask's are found by the
frame drawn next (`film_light_when_due`). Any slider held there now
prints reduced too, which §1170 had left in full; its Exposure and the
vignette gain by it.

**What moves.** No edit made before this. Nine of them, written and
exported by the build before it, export the same by this one: to the bit
with Film off and with a global tone slider on a print, on the CPU and
the device, and within one level of 65535 where no tone slider reaches,
in some four hundred samples of four million, since the print there now
skips a shape that does nothing.

**Measured.** sRGB levels from exports at 1400 pixels, Gold 200 on Supra
Endura, grain off. The first two rows are the brick outside a window,
the next two the lit wall beside it, the last two a dark portrait.

| | Film off | on the print | before the film |
| --- | --- | --- | --- |
| Highlights −2 | 248, 238, 231 | 174, 172, 168 | 221, 213, 203 |
| Whites −1 | 249, 238, 232 | 196, 194, 190 | 221, 214, 203 |
| Whites +1 | 255, 255, 255 | 255, 255, 255 | 219, 219, 218 |
| Whites +1, Paper white 100% | | | 255, 255, 254 |
| Shadows +2, texture in the jacket | 35.5 | 8.1 | 34.2 |
| Blacks −10%, the darkest corner | 0, 0, 0 | 0, 0, 0 | 11, 13, 15 |

A move costs what an Exposure move does. In the engine, on a frame of
102 megapixels with grain and halation on, an RTX 5070 Ti laptop,
medians:

| | Exposure | a tone slider |
| --- | --- | --- |
| A move, on a view of 5000 × 3100 | 196 ms | 189 to 202 ms |
| A move, on a view of 1500 × 1000 | 21 ms | 24 to 27 ms |
| Let go, to the print in full | 1.2 s | 1.1 to 1.2 s |

**Left.** A print's black stays the film's. A mask's tone and the
vignette are put on by the CPU, at full size for a print in full.

**Testing.** The render crate holds the tone put on here to the finish's
before a curve, the picture's and a mask's. The engine holds the
device's to that one, for each slider both ways, at three exposures, on
a merge, and on a reduced picture. The walk holds the CPU's and the
device's paths to each other through a made film. The viewport holds
Paper white, and an older edit's sliders on the print, to the finish's.
A session under a film holds both orders to a fresh open. The window's
tests drag the sliders under a film, global and in a mask.
