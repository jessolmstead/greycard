# Film negative conversion: density inversion as a stage of its own

The Develop tab gains a Negative section that turns a camera scan of
a film negative into a positive, in linear working space, before the
tone tools run. The conversion is density inversion, not a plain
`1 - x` flip: each stop of scene light is the same distance apart in
density, so the highlights keep their room and Highlights still
lightens the highlights of the positive.

## What it is

A new `Negative` edit section (`greycard-edit`), a new
`Stage::Negative` in the engine placed after `IntoWorking` (and after
`Blend`, where a learned pair is blended) and before `Lens`,
`Defringe`, `Retouch`, `LocalContrast`, `Dehaze`, `Sharpen`, and
`Finish`, and a CPU reference op in
`greycard-core/src/develop/negative.rs`. The stage runs for the
viewport, the export, the reduced pictures, the prefetch, and the
models, so the kept base picture is the positive and the thumbnails
show a photograph, not a negative. It is skipped for
`Purpose::MergeInput` with a clear skip: a merge of negative frames
is out of scope, and merging negatives silently would be a wrong
picture, not a refused one. There is no GPU twin in Phase 1; the
stage is CPU only, like `Prepare` and `IntoWorking`. The GPU twin is
Phase 2, checked against this CPU reference, never the other way.

## The math, and the signs

Per pixel, per channel, in linear Rec.2020 working space:

1. Guard the transmittance: `t = max(t, FLOOR)`, where
   `FLOOR = 10^(-DENSITY_CEILING)` and `DENSITY_CEILING` is 4.0.
   A pixel at or below the floor reads as density 4.0, never as
   infinity, and is counted in `NegativeStats.clipped`.
2. Density: `density = -log10(t)`.
3. Subtract the film base density: `d = density - base_density`,
   where `base_density = -log10(base)`. This is the orange mask
   removal, in density space. After it the clear film reads as
   density 0 in every channel.
4. Filtration: `d += balance * 0.3`, per channel, balance in stops.
5. Conversion exposure: `d += exposure * 0.3`, exposure in stops.
6. Map density to positive linear light:
   `positive = clamp((d - black) / (white - black), 0, 1)`,
   black and white in density, per channel.

The sign rule, fixed for the whole feature: density is high where
the scene was bright, and the positive rises with density. Adding
density brightens that channel in the positive, so a positive
balance brightens that channel and a positive exposure brightens
the picture. This is the opposite of the darkroom printing
direction, where adding filtration holds a channel back; the panel
says "plus brightens this channel", and the tests check it against
a reference frame. Do not flip it without updating the panel text,
the guide, and the tests together.

Worked example, base `[0.80, 0.50, 0.30]` (the C-41 fallback,
below), black 0.0, white 2.0, balance and exposure zero:

- Clear film, `t = [0.80, 0.50, 0.30]`: density equals base density
  in every channel, so `d = [0, 0, 0]` and the positive is
  `[0, 0, 0]`. Clear film is unexposed film, the darkest scene
  there is, so it maps to black, not to white. The film base is the
  brightest thing the scan can see, but it is not the white point
  of the positive; the positive white point is the densest scene
  content.
- A dense patch, `t = [0.008, 0.005, 0.003]`: densities
  `[2.10, 2.30, 2.52]`, base densities `[0.10, 0.30, 0.52]`,
  `d = [2.0, 2.0, 2.0]`, positive `[1.0, 1.0, 1.0]`. A bright
  scene is dense on the negative and bright in the positive.
- A density 0.3 above base in red only (`t` red times `10^-0.3`):
  `d` red is 0.3, positive red is 0.15, the other channels
  unchanged.

A channel brighter than the base gives a negative density, which
is correct and is not clamped before the mapping; clamping early
would crush the brightest highlights. The clamp is only after the
mapping, in step 6.

## Where the spec's own words disagreed, and what this build does

The spec's pseudocode in section 5.3, its section 6.3, and its
acceptance criterion that the sky is brighter than the ground all
say the positive rises with density, with the black point at the
thinnest scene content and the white point at the densest. Three
other passages say the opposite: section 5.2 ("the film base
mapped to white"), section 3.2 item 7 ("the white point
defaulting to the film base density and the black point to the
densest frame content"), and the section 8.1 test item 2 ("clear
film maps to white"). Those three cannot all hold with the
pseudocode: if the base mapped to white, a denser negative would
map darker, the sky would be darker than the ground, and the
acceptance criteria would fail. This build follows the pseudocode,
and the tests assert clear film maps to black and a dense negative
maps to white. The three passages are spec errors to correct in
the spec, not in the code.

A fourth: section 6.5 says "a clipped sensor channel in the
negative is a clipped highlight in the positive after inversion".
It is the other way round. A saturated sensor channel means
maximum transmitted light, the thinnest film, the darkest scene
content, which maps to black: a clipped shadow, not a highlight.
The dense end is the one that clips to white, at the density
ceiling. The guide states it the right way round; the spec
passage is an error to correct with the other three.

## The film base, and the fallback

The base is stored per frame, in linear working space, 0 to 1, and
is sampled with the dropper in the Negative section: while the
dropper is out the picture is developed with the Negative stage
off, so the viewport shows the negative as scanned and the click
reads the pass's input, following the defringe dropper's pattern
in `edit_to_develop`. The sample is the mean over a 41 by 41 patch
of the viewport's reduced picture: at 1:1 that is about 41 source
pixels across, and wider when the viewport is reduced. The sample
is read from the developed viewport picture, which is downstream
of where the Negative stage runs: the stage sits before Lens, and
the picture the dropper reads has Lens, Defringe, and the later
pre-Finish stages (LocalContrast, Dehaze, Sharpen) in it; the
Finish tone is not in the sampled texture, since it is applied in
the viewport draw shader. On flat clear film those stages are
effectively identity, so the error is small; sampling the picture
before Lens is Phase 2 work if the maintainer wants it. The spec asks for a median with outlier
rejection; the viewport's sampler reads a mean, and a median needs
an engine measurement that does not exist yet, so Phase 1 samples
the mean and the median is Phase 2 work. Grain and dust can skew
a mean; the manual base fields are beside the swatch for exactly
that case.

When no base has been sampled, the conversion uses a fallback and
the section says so: "Film base not sampled. Color is
approximate. Sample the clear film border for accurate color."
The black-and-white wording is the same warning adapted to tones;
the spec gives no black-and-white wording of its own. The section
shows only this warning when it is on and unsampled: the spec's
§3.2 also asks for a "No film base sampled yet..." prompt line,
and the two say the same thing in different words, so one line
serves both.
For color negative the fallback is `[0.80, 0.50, 0.30]` in linear
working space, a typical C-41 orange base, and for black and
white it is `[1.0, 1.0, 1.0]`, no mask. The color fallback numbers
are provisional typical values, not measured from a named roll;
they are marked as such in the code, and are to be replaced by a
base measured from Nick's own Portra 400 roll on the A7R V when
that reference frame exists. The per-channel balance sliders still
work over a fallback conversion, so it can be corrected by eye.

## Black and white points

Phase 1 auto, per frame, from the frame histogram: the white
point is the 99.9th percentile of density in that channel over
the frame, the black point the 0.1th, measured on the working
picture as it stands, which is the cropped frame. The percentiles
are computed by a 800-bin density histogram (0.01 of density over
-4 to 4), not by sorting the frame, so the cost is one pass and three small histograms. If the
user moves a slider, the manual values win and the auto values are
not overwritten; the "Auto black and white" toggle puts the auto
values back. The stored black and white are the manual values (or
the defaults, black 0.0 and white 2.0 in density, when nothing was
ever set); the auto flag is stored beside them, because without it
there is no way to tell a manual 0.0 from an auto one. That flag,
`auto_black_white`, is the one field the spec's struct did not
list; it is what the spec's "manual values win" rule needs.

When the channels are linked (the panel's default, and the only
way the panel edits them in Phase 1), and always for black and
white film, the three channels share one black and one white
point, taken as the median of the three channels, so the output is
neutral. For black and white film the base is shared the same
way, as the mean of its channels, so a tinted sampled base cannot
put a color cast on a mono conversion, and the balance is shared
as the mean of its channels too, so a per-channel balance cannot
tint it either; the edit's effective base shares the base the same
way, so the swatch shows the neutral mean. The balance sliders are hidden while that film
type is chosen. Per-channel black and
white editing is engine work already done; the panel for it is
Phase 2. Reading a frame through the panel also collapses
unlinked per-channel points to the shared pair: the panel shows
the first channel's values and writes them to all three, so a
sidecar holding a spread loses it on first panel read. The
engine and the sidecar round trip keep the spread; only the
panel collapses it.

## Slide, and the 8-bit limit

Film type Slide adds no stage at all, so a slide frame with the
section on renders exactly as with the section off; the stage list
is the off list. The film type selector is a menu, so a sidecar
can only hold a known type; a type a later build writes reads as
color negative here, following the white balance's unknown-mode
pattern, and renders neutral rather than failing to open.

For a picture input the stage runs only on 16-bit and float
pictures. An 8-bit picture (an 8-bit JPEG scan of a negative)
skips the stage with the note: "an 8-bit picture has too little
headroom for a clean conversion; use the raw scan or a 16-bit
TIFF." The skip is recorded in the stage list with that reason,
so the frame stays a negative rather than converting badly; the
panel also carries the limit as a static line in the section.
This is a stated limit, not a silent degradation.

## Schema version 11

`VERSION` goes from 10 to 11, with an identity migration, per the
spec's Option A. No existing field changes meaning and no existing
picture moves, so the bump is not for the migration; it is so an
older build refuses a sidecar with the Negative section on whole,
instead of opening it as a normal positive edit and showing a
negative as a negative, which is a wrong picture and not a broken
file. A sidecar written before the feature reads as off, and a
sidecar with the section never touched writes exactly what it
wrote before:
the `negative` field is left out at its default, so its develop
key is unchanged and a normal positive raw renders bit-identical
to before on the CPU path. (A section turned on and then off
again keeps its sampled base in the key, as any kept value does,
with the same picture.) `PROCESS` stays at 4 and
`DEVELOP_RECIPE` stays at 6, for the same reason: the same edit
makes the same picture. The Negative stage is in the develop key
through the edit hash itself, as every other section is.

## What is deliberately not in Phase 1

- No GPU twin. Phase 2, checked against this CPU reference.
- No roll measurement and no "Auto base from roll": the button is
  in the section, disabled, with a visible note saying it arrives in
  Phase 2. "Apply base to roll" is the existing sync, limited to
  the Negative section, and it copies the whole section, exposure
  and points included, with the sync sheet confirming it; the
  spec's §3.2 (base, type, balance) and §4.3 (whole struct) split
  on this, and the build follows §4.3.
- No stock curves. The section shows static text, "None (neutral)", not a selector, and a note
  that stock curves arrive in Phase 3. A sidecar naming a stock
  this build lacks still reads, develops neutral, and is written
  back as it was.
- No auto detection of negatives on import. The user turns the
  section on.
- `greycard develop` does not apply the Negative conversion in
  Phase 1; its help text says so. A negative raw developed that
  way is a linear DNG of the negative, as today. Whether it should
  is a Phase 2 decision. `greycard export` walks the stage list
  and converts, with no CLI change.
- No median sampler yet (see above), no per-channel black and
  white sliders in the panel yet (see above).
- No conversion stats in the panel. The op counts clipped pixels
  and measures the auto black and white points, and the engine
  carries them, but nothing in the UI can show them: the
  `Developed` and `Landed` structs have no negative-stats field.
  So Phase 1 shows no warning when dense shadow detail clips at
  the density ceiling, even though spec §3.3 asks for the section
  line "Some shadow detail was too dense for this scan to read",
  and the auto values in effect are never displayed: the Black and
  White sliders rest at the stored 0.0 and 2.0 while Auto is on,
  and turning Auto off jumps to those stored values with no
  preview. The clipped pixels do still reach white, so the generic
  highlight-clipping overlay marks them. Plumbing the stats from
  the engine to the panel is Phase 2 work.
- The section does not start collapsed. Spec §3.1 asks for it, but
  every section in the app defaults expanded, and Negative follows
  the app-wide fold convention rather than being the one
  exception.
- No hold-to-compare on the section. Spec §3.2 item 10 asks for
  it; no section in the app implements one, so this is a
  consistent omission, not a Negative gap.

## Tests

The CPU reference's tests are in
`crates/greycard-core/src/develop/negative.rs`, with hand-computed
values, not the code called twice: clear film to black, a density
0.3 above and below base, black and white points at 0, 1, and
0.5, balance and exposure by one stop, the pedestal at zero with
no NaN or infinity and the pixel counted as clipped, a monotone
sweep over densities, the plain-invert comparison (two dense
patches 0.3 of density apart separate by 0.15 after density
inversion against 0.05 after a plain `1 - x` flip, so the
highlights keep their room; the spec's literal claim that a plain
flip makes the sky darker than the ground is arithmetically wrong
on linear transmittance, since `1 - x` is monotone too, and the
test holds the true claim instead), black and white neutrality,
a per-channel balance shared to its mean on a black and white
conversion, the auto
percentiles on a synthetic frame, and Slide as a no-op at the op
level. The stage list is tested in `greycard-engine`: present
after `IntoWorking` and before `Lens` and `Keep::Base` for a raw,
present for a 16-bit picture, skipped for an 8-bit picture,
absent for Slide, and skipped with a clear reason for a merge.
The edit crate tests the sidecar round trip, an old sidecar
reading as off, an unknown film type reading as neutral with the
section on, the version 10 to 11 migration leaving the picture
unchanged, and a version 11 sidecar refused by a build that only
knows version 10. The develop key test holds that an edit with
the section off has the key it had before.

## Reference frames, still to be shot

No real frames were converted for this build: the acceptance
criteria that need a Tri-X frame, a Portra 400 frame, and a slide
frame are manual checks on Nick's own film, camera scanned on
the A7R V, which rawler's camera list covers
(`data/cameras/sony/a7rm5.toml`, ILCE-7RM5, RGGB, A and D65
matrices, in the pinned rawler rev `eb997fb`). The frames to
shoot, with a ColorChecker and a grey card in frame and the film
base border in frame: a roll of Tri-X, a roll of Portra 400, and
an E100 slide. The Portra roll also gives the measured fallback
base that replaces the provisional numbers above. Expected
outputs are recorded as numbers, not images: per-patch error
after conversion, with the threshold set from the first
measurement.

## Phase 2

### Roll measurement

A roll is measured, not guessed frame by frame. The sheet lists
the selection's loaded frames, each with a checkbox, and Measure
develops each checked frame to the picture the conversion reads
and takes the trimmed median of their bases and points: cut the
lowest and highest quarters, median of what is left
(`TRIM_FRACTION = 0.25`); fewer than four frames take the plain
median; one frame is its own value. A single tinted frame does
not pull the roll, and a frame left out of the measurement takes
the same lay as one in it: exclusion is from the measurement, not
from the roll. The measurement is laid on the open frame's edit
and the Negative section is synced over the rest of the roll.

A frame with no sampled base is estimated from its own picture:
the 99th percentile of transmittance per channel
(`BASE_ESTIMATE_PERCENTILE = 0.99`, a 2000-bin histogram), which
lands in clear film where the frame holds a decent border. A
frame with almost no border reads its brightest scene content
instead and is wrong, and that wrong frame is what the trimmed
median cuts. A roll with no border at all has no base to measure.

The roll's points ride on the edit as `roll_black` and
`roll_white`, optional per-channel triplets, so no schema bump:
VERSION stays 11. `Negative::apply_roll` sets the base, the base
source to Roll, and the roll points, and leaves the film type,
exposure, balance, and stored manual points untouched.

Re-measuring a roll measures it again, it does not feed the last
measurement back in: a base laid by a roll is not a sampled base,
so a frame carrying one measures its 99th-percentile estimate,
and a frame whose base was sampled or typed since the lay
measures with that. Before the fix round the laid base counted
as sampled, the trimmed median returned the old base exactly,
and re-measuring was a no-op (test
`re_measuring_a_roll_moves_it`). The frame's own sampled base is
still lost when a roll is laid on it — `apply_roll` overwrites
it — so a re-measurement estimates that frame too, where the
first measurement used its sampled base. Keeping the frame's own
sampled base beside the roll's, so a re-measurement uses it, is
follow-up work, not done here.

The picture the measurement reads is the walk up to the working
space, truncated after the last pre-conversion op for the input
kind: the move into the working space and any learned blend for
a raw, the white balance, reduce, or turn for a picture. A
picture with none of those has an empty walk, and the picture as
decoded is the picture the conversion would read. Before the fix
round the truncation expected the working-space move always, so
measuring a roll of 16-bit TIFF scans panicked in the worker
thread and wedged the sheet at "Measuring…" (tests
`a_sixteen_bit_tiff_picture_measures_without_a_working_space_move`
and `a_pano_file_measures`).

Two frames take the plain median, which of two is their mean: a
single tinted frame pulls a two-frame roll halfway to itself,
and only a longer roll cuts it (test
`a_two_frame_roll_is_the_mean_of_its_frames`).

### Auto points, and the link bug (the blue cast)

Nick's report from the fork: the color conversion reverses the
frame but mostly turns it blue, and black and white does the same.
The +1.5 EV default is not the cause: it adds the same 0.45 of
density to all three channels. The cause is a Phase 1 bug in how
the auto points are shared, and the fix is in this phase.

The spec's mapping is per-channel: step 6 of section 5.3 maps
density to positive light "with per-channel black and white
points", section 6.3 measures the black point per channel as the
0.1th percentile of density in that channel and the white point
per channel as the 99.9th, and the roll points are "the trimmed
median of the per-frame auto points across the roll, per
channel". The median-sharing is specified only for black and
white film, where the three channels share one black and one
white point "so the output is neutral". The link switch in
section 4 is about the sliders ("two sliders, or one pair with a
link switch"), not the measurement.

Phase 1's `resolve()` applied the median link to the measured
points too: auto points from the frame, and roll points, were
shared as the median of the three channels whenever the link was
on, which is the default. A shared black point cannot absorb a
per-channel offset, so any per-channel difference in the measured
black points comes out as a cast of (error_c - median error) /
range on the whole frame. The per-channel differences are
unavoidable: a base sampled a little off in one channel, a
scan white-balance gain, and the black percentiles themselves,
which come from different scene content per channel. The
bright-pixel exclusion sharpens it: when a sampled base is darker
than the true base, the clear film's densities against it go
negative, below -0.1, and are excluded, so the black point lands
on scene content instead of the clear film, and the linked median
mixes the three channels' scene percentiles.

Measured on a synthetic frame built from the parent's
calibration of Nick's Portra scan: clear film [0.27, 0.11, 0.07]
in linear working space, sampled base [0.18, 0.07, 0.03], a
neutral midtone at density 0.5 above the true base, exposure
+1.5. With the link bug and the bright-pixel exclusion both in
place, the linked midtone read [0.313, 0.299, 0.185] in linear
output, a cast of about a tenth (here warm; the direction
follows the error pattern, on Nick's frame it reads blue).
Unlinked it read neutral, within 0.02. The fix: measured points,
auto and roll, stay per-channel, and the link governs only the
stored manual points. Black and white film keeps the shared
points, as the spec asks. The test is
`auto_points_stay_per_channel_so_a_base_error_casts_nothing`.

Two hypotheses from the first diagnosis are dropped, with the
reason. The sampled base is not 4x wrong: the parent measured
the brightest orange in Nick's Portra frame at about 0.55, 0.36,
0.29 in 8-bit sRGB, which linearizes to roughly 0.27, 0.11,
0.07, and the sampled [0.18, 0.07, 0.03] is in that ballpark,
not 4x off. The fallback [0.80, 0.50, 0.30] is therefore not a
valid reference for his scan's exposure: it is a provisional
typical value, and the scan's exposure places the clear film
about 3x darker. Do not tell the user to type in the fallback;
it would be wrong for his scan. The sampler is exonerated on
this evidence: it reads the developed working image at the scan
white balance with the conversion off, a 41x41 median with
outlier rejection, and the numbers it returns are the clear
film's as the scan holds it. The +1.5 EV interaction is settled
the same way: with per-channel points the exposure lifts every
channel equally, so it cannot cast; the cast needed the shared
black point. A scan white balance set off the orange border
would still be a mistake, and it would now be absorbed by the
per-channel black points the way a base error is, instead of
turning into a cast through the median.

Real-frame numbers, on the Portra test frame A7R09388.ARW with
the old code (release binary at 204d78f), exported full-res
through `greycard export --cpu` and measured as 8-bit sRGB means
over the whole frame. Fallback base, auto on, linked (P0): mean
(202, 211, 209), B-R +7, and the frame washed out, every cell
about 180-240, no dark border or ground. Nick's sampled base
[0.18, 0.07, 0.03], auto on, linked (P1, his screenshot's
settings): mean (225, 207, 189), B-R -36, a strong cast. The
same base with manual points 0/2 (P2): mean (223, 191, 142),
B-R -81, the base error unabsorbed. Fallback base with manual
points (P3): mean (243, 245, 245), blown out to near white, the
fallback too bright for this scan's exposure to hold with manual
points. The same base as P1 with the channels unlinked (P4):
mean (207, 210, 204), B-R -3, neutral. The progression P2 -81,
P1 -36, P4 -3 is the mechanism in the open: the manual points
absorb nothing, the linked median absorbs the median error, the
per-channel points absorb each channel's own. The direction on
this frame is red; on Nick's frame it reads blue. The direction
follows the error pattern and the scene, and the fix removes
the cast either way. With the fix in place (exports N0, N1):
N0, fallback base, auto on, linked, reads (207, 210, 204),
B-R -3, the same as P4; N1, Nick's sampled base, auto on,
linked, reads (217, 193, 157), B-R -60 at first, which is how
the bright-pixel exclusion below was caught and reverted. After
the revert, N1 reads (207, 210, 204), B-R -3, identical to P4
in every cell of the grid and within one byte of the file, the
byte a header timestamp: the fixed linked-auto path produces
the same pixels as the old unlinked-auto path. The cast is
fixed, in both directions: the direction on this frame is red,
on Nick's frame blue, and the fix removes it either way.

### Black and white: channel averaging (finding 1)

Phase 1 found the Tri-X frame carrying a blue tint in the
midtones, about +15 on blue over red, because the scan's own
channel imbalance survives the shared base and points and
inversion flips it cool. The fix, in this phase, averages the
three channels in transmittance before the density math: the
three channels are three readings of the same silver, and their
mean is the reading. The shared base, balance, and points alone
did not do it. On the Tri-X test frame A7R09384.ARW with the old
code (T0): mean (148, 161, 170), B-R +22 overall, and +46 in
the darkest cell (75, 107, 121), the shadows blue. With the fix
(NT): mean (161, 161, 161), B-R +0, and every cell of the grid
exactly neutral, R=G=B throughout. Finding 1 is fixed.

### Portra wash-out and the bright-pixel exclusion (finding 2)

Phase 1 found the Portra full strip scan washing out: the auto
black point sat about 0.45 of density below the base, because
about 0.1% of the strip's pixels (sprocket holes, the panel
shining through, frame edges) are brighter than clear film, so
clear film mapped to about 0.3 of the range instead of 0 and the
border rendered at luminance 188 instead of black. The fix
tried in this phase was a bright-pixel exclusion in the auto
points: a channel brighter than the base by more than 0.1 of
density was not counted. It was reverted. It assumes the base is
within 0.1 of the true clear film, and a sampled base can be
further off than that: on the test frame a sampled base put the
clear film at about -0.2 of density, the exclusion dropped it,
the black point landed on scene content instead, and the
conversion came out with a red cast of B-R -60 where the
unlinked points without it read -3. And on the same frame with
the fallback base it changed nothing at the dark end (the
export with it and without it read the same: edge-strip minimum
183, whole-frame first percentile 180). So the exclusion is
gone, and the 0.1th percentile stands, with its known fragility
to bright contamination at the 0.1 percent level: the answer for
a strip scan is the roll measurement's trimmed median across
frames, or a crop to the frame.

The wash-out itself is still present on this frame, and its
cause here is not the black-point contamination Phase 1
measured. The frame is a night game, underexposed on Portra, a
thin negative: the whole frame's luminance sits at 140-255 with
no true blacks in any variant, the border (clear film) at about
183-205, the field at about 193-208. Even with the black point
at the clear film, the +1.5 EV default lifts the border by 0.45
of density, and the frame's density range is small, so the
border cannot read black at this exposure. The border being
brighter than the field in these exports is the thin negative
and the exposure, not the black point. The fix for a thin
negative is a lower conversion exposure or manual black points,
not a different percentile. That is a known limit, recorded
here, not fixed in this phase.

### Median sampler

Phase 1 read a 41x41 mean. Phase 2 reads a median with outlier
rejection, as the spec asks: per channel, the median of the patch,
then values further than five median absolute deviations from it
are not the film, they are a dust speck or a grain clump, and the
median of what is left is read. Where the deviations are all zero,
more than half the values are the median already, and it is the
answer. Only the Negative dropper uses it; the defringe and white
balance droppers keep the mean deliberately, because they read
the color of the patch. The patch readback is one shared helper
now (`read_patch`), so the mean and the median read the same
pixels. The test is `the_median_rejects_a_speck`.

### Stats to the panel

The engine returns the conversion's stats with the develop
(`Developed.negative`: the base, black and white points in
effect, the clipped count, the floor-channel count), and the
window shows them in the section: "Some shadow detail was too
dense for this scan to read" when pixels clipped at the scan
black level, and the auto black and white values in effect
instead of the stored 0.0/2.0 defaults. With no stats, the
clipped count is 0 and the auto values are hidden rather than
shown as defaults. The refresh happens where the develop lands,
not in `show_edit`, so the numbers are the ones the picture was
developed with. The per-channel auto values are shown as three
numbers per point, which is what the per-channel fix above
needs: a shared pair would hide the spread that matters.

### GPU twin

The Negative stage has a GPU twin in `greycard-gpu`
(`negative.rs`, `negative.wgsl`): the uniforms carry the base
density, the precomputed balance density, the exposure density,
the black and white points, the floor, and the film type, and
the shader does the pure per-pixel math. The CPU resolves the
options first and the GPU runs the resolved numbers, so the two
agree by construction. Stats come back through an atomic counter
buffer (clipped pixels, floor channels), zeroed by a queue write
before dispatch. Black and white film averages its channels in
transmittance in the shader, as the CPU does. A Slide is never
dispatched. `negative_to_viewport` exists because Negative can
be the last GPU op before `Finish::Shader` when the later stages
are off.

Parity is held to an f64 evaluation of the same model by a bound
worked out from each pixel's own magnitudes, which the CPU f32
apply must also meet: per-pixel bound counting f32 rounding
(epsilon/2 per add, subtract, and multiply, five epsilon per
division) plus a log allowance of 2^-11 relative per log10 call.
Seven tests in `crates/greycard-gpu/tests/negative.rs` cover
fixed pictures, edge sizes, Slide as a no-op, whole-op auto and
roll resolution, the viewport texture, device error handling,
and a 60-case random sweep (seed 0x67726579). Worst ratio to the
bound about 0.002 on llvmpipe, CPU about 0.002, and the stats
exactly equal in all cases. The one layout trap: WGSL vec4
aligns to 16 bytes, so the Rust `Params` needs two padding words
after the scalars, 96 bytes total, and a layout test pins the
offsets.

### greycard develop: dropped

`greycard develop` does not apply the Negative conversion, and
Phase 2 keeps it that way. Develop writes a linear DNG for
another editor from flags, not from a sidecar: it has no edit to
read the Negative section from, and the conversion is an edit
stage, not a develop flag. A converted linear file comes from
`greycard export` as a TIFF. The help text says so, and the
guide repeats it. Worth revisiting only if develop grows an
edit input, which is out of scope here.

### Performance

The target is missed, and the profile says why. The isolated
timing test (`negative_timing_full_frame`, ignored, run in
release) measures the stage, resolve with the auto points
included plus the apply, on a flat 9504x6336 frame: 2.78 s,
median of three runs. The export's own stage timing agrees in
shape: `negative 4.43 s` of a 61.06 s export, against demosaic
25.75 s and sharpen 19.56 s. The target is under 50 ms CPU for
a full frame, so the stage is about 56 times over it. The cost
is the per-pixel log10: `auto_points` takes three log10s per
pixel in a single-threaded histogram pass, about 180 million of
them, and the apply takes three more per pixel in parallel. No
optimization was attempted in this phase: the fix is a density
lookup, or a histogram built from transmittance without a log
per pixel, and either changes the numerics the parity tests pin,
so it is recorded here as follow-up work, not done silently.
The GPU time was not measured on real hardware: the only
adapter on this VM is llvmpipe, and a timing there says nothing
about the under-10 ms GPU target. The parity tests pass on
llvmpipe; the timing does not transfer.

Decision (Phase 2 fix round): the 50 ms CPU target is unmet and
ships as a known limit, pending maintainer sign-off at merge,
not as something fixed in this round. The optimization — a
density lookup table, or a log-free histogram — is follow-up
work, because it changes the numerics the GPU parity tests pin
and needs its own round. The guide promises nothing about the
stage's speed, so it needs no correction on this point.

### Export determinism, and the window-vs-CLI check

`greycard export` converts a Negative edit deterministically:
the same edit exported twice gives the same pixels (test
`a_negative_edit_exports_the_same_pixels_twice`, which also
checks the conversion is in the pixels at all). The
window-vs-CLI pixel match — the same edit in the window and on
the CLI giving the same pixels — remains a manual check: there
is no headless window to compare against, so no test pins it.

## For the merge

- Changelog lines, for the pull request description:
  - Film negative conversion in Develop: a Negative section that
    inverts a camera scan of a negative by density, with a film
    base sampler, per-channel balance, and black and white points
    (design note, full URL:
    https://github.com/jessolmstead/greycard/blob/master/docs/notes/negative-conversion.md).
  - Schema 11: a sidecar with the Negative section on is refused
    whole by an older build, instead of opening as a negative
    shown as a negative (same note).
- Roadmap: take off the pool line "A color negative photographed
  with a digital camera inverted: the film base sampled as the
  white point, each channel turned about it, a curve per film
  stock later" (`docs/roadmap.md`, pool). Note the line's wording
  ("sampled as the white point") is the loose summary this note
  corrects: the base is the zero of density, not the positive's
  white point.
- Notes index: add the line for this note, numbered by the
  maintainer at merge, to `docs/notes.md`.
- Wording: the new labels ("Negative", "Sample film base",
  "plus brightens this channel", the fallback and 8-bit notes)
  start as an issue per CONTRIBUTING.md, because UI wording is
  uneven and the maintainer wants it consistent; file it before
  the UI pull request.
- Open questions carried from the spec: the median sampler and
  per-channel black and white panel (Phase 2); the measured
  fallback base (needs the Portra reference roll); `greycard
  develop` support (Phase 2 decision); stock curves (Phase 3).
- Deferred from the Phase 2 fix round, with the reason: the
  black slider's minimum of -0.5 was fixed in fix round 2 (the
  Rust clamp in `read_edit`, the four Slint black sliders, and
  the guide line), and still needs a UI check on a machine that
  builds the UI crate; a roll-homogeneity check for mixed film
  types (new behaviour, needs a design decision); the GPU path's
  full CPU clone per develop in `walk.rs` (a performance
  follow-up, as the density lookup is); the `from_roll` label in
  `deliver.rs` deriving from the live edit (label-only, and
  carrying it with the develop job is a bigger change); keeping a
  frame's own sampled base beside the roll's so a re-measurement
  uses it (see the roll section).

- Deferred from fix round 2, with the reason: a per-channel
  fallback for the all-or-nothing `measure_roll` None (new
  behaviour, needs a design decision on what a partial roll
  measurement means); a UI-side test for the Slint median
  arithmetic in the film-type handler (the handler runs only in
  the live UI, and the Rust-level round-trip test pins the
  read side); a `land_roll` test pinning the caller's target
  list (test-only, and the list is the caller's to pin); GPU
  timing on real hardware (a follow-up, needs real hardware).

## Phase 3

### Stock file format and storage

A stock is one JSON file, in the repo under
`assets/negative-stocks/`, or in the user's configuration
directory under `negative-stocks/` beside `looks/` and
`profiles/`, following the look and profile store pattern
(`greycard-edit-io/src/stocks.rs`). The fields are the spec's
section 7.2: `name`, `version` (integer, raised when the curve
changes), `film_type` (`color-negative` or
`black-white-negative`), `manufacturer`, `measured_from`
(free text naming the roll, camera, light panel, and date),
`curve` (per channel, an array of `[input, output]` points in
positive linear space 0 to 1, monotone, 5 to 33 points), and
`notes` (what the curve is for, what it is not for, and the
verification). The curve is an array of three arrays, red,
green, blue, in that order.

The repo's stocks are embedded in the binary at build time
(`crates/greycard-edit-io/build.rs` reads the assets directory
into `REPO_STOCKS`): there is no runtime lookup of the repo
tree, so an installed app carries its stocks wherever it runs.
A build from a tree without the assets directory ships none.
User stocks are read from the configuration directory at
runtime, so a user file appears without a rebuild. The menu
shows repo stocks first, then user stocks, with the version
beside the name and "(user)" after a user stock's label.

### Resolution, versioning, and the missing stock

The engine resolves a stock by name and version together
(`stages.rs`, `negative_stage`), repo first, then the user's
directory, through the same `Stores` the stage list already
reads its profiles and looks through. A later curve version
never silently moves an old edit: the old edit keeps its version
number and renders with the old curve if it is still present,
and the tests pin this with two versions of one user stock in a
directory. Where both the repo and the user directory hold the
same name and version, the repo's wins, with a word in the log:
the shipped curve is the truth.

A stock that is gone renders neutral and does not fail to open:
the stage is still there, with no curve, and the list carries
the skip "the stock curve" with the static reason
`STOCK_NOT_FOUND`. The exact sentence the spec asks for,
"Stock Portra 400 v1 not found. Using neutral conversion.", is
what the panel shows, from the same name and version, and what
the log carries for the export: the skip itself holds a static
reason, as every other skip does, because `Skip::Unavailable`
is a `&'static str` and a dynamic string leaked per develop
would be a leak, not a message. The panel computes the note in
`show_edit` from the edit and the catalog, so it says the same
thing whether the stock is gone or of the other film type: a
mono stock named on a color frame, or the other way round,
renders neutral with its own sentence, and the engine refuses
it the same way. The panel only ever offers the matching
stocks, and switching film type resets the choice to neutral,
so the mismatch can only arrive from a hand-edited sidecar.

A stock file that will not parse, or whose curve will not
validate, is passed over with a word in the log, and an edit
naming it renders neutral. Validation is in
`StockCurve::from_points` (`greycard-core/src/develop/stock.rs`)
and in `StockFile::curve`: 5 to 33 points a channel, inputs
strictly rising in 0 to 1, first at 0.0 and last at 1.0, outputs
in 0 to 1 and never falling, the ends pinned in output too
(0.0 out at input 0.0, 1.0 out at input 1.0), so no curve can
lift black or drop white, and a black and white stock's
channels identical, since a mono curve is one adjustment and a
file whose channels differ would tint a mono picture. The
menu still lists an invalid file, and the panel shows no
warning for it until the render comes back neutral; only the
engine passes it over. That gap is known, and it is reachable
only with a hand-broken user file.

### The resolved curve

The file's points resample onto a uniform 17-point grid per
channel, inputs 0, 1/16, ..., 1, in
`greycard_core::develop::stock::StockCurve`. The grid is what
the CPU reference, the GPU twin, and the develop key all carry,
so the three cannot drift: the file's shape is the store's, the
grid's is the pipeline's. A gentle curve resamples onto it with
linear interpolation to well under a percent; a file point that
falls between grid points is read by the same linear
interpolation on both paths. The curve is `Copy`, so it rides in
`NegativeOptions` beside the other numbers, and the GPU uniform
carries the same grid packed five vec4s a channel.

The curve applies after the mapping, in positive linear space,
per channel (`negative.rs`, step 7 of the spec's section 5.3):
it does not change the base, the black and white points, or the
exposure, and it never re-opens a clamped value, since the
mapping already put the pixel in 0 to 1. The endpoints stay put
because validation pins them in output (0 stays 0, 1 stays 1),
so the curve does not move the black or the white point, only the
tones between them. For black and white film the conversion
runs with the curve's channel mean (`resolve`), so no stock
curve, not even a color one laid on a mono frame, can put a
color cast on a mono picture. The Warm Negative preset is not a
stock curve and is not used as one: it is a look for a positive
picture, not a conversion for a negative.

### The GPU twin

The curve stage runs on the GPU, not on the CPU after the GPU
run: the uniform carries the grid (`has_curve` and fifteen
vec4s, 352 bytes total, the layout pinned by a test), and the
shader applies the same interpolation after the same mapping.
A CPU-after-GPU curve would have meant the viewport showed the
neutral conversion while the export showed the stock, or a
download and re-upload per develop, and neither is acceptable
for a stage whose whole point is the picture on screen. The
parity tests hold the GPU to the same f64 model as the CPU, with
the curve's own error bound: the input's error through the
segment's slope, plus the interpolation's roundings. Eight
tests in `crates/greycard-gpu/tests/negative.rs` pass on
llvmpipe, including a dedicated curve case (a color curve, the
same curve on a mono frame, and the identity) and the 60-case
random sweep, which now draws a stock curve in a third of its
cases. Worst ratio to the bound about 0.002 on llvmpipe, as
before.

### Auto color

An "Auto color" button in the Negative section, for color
negatives only, that sets the per-channel balance from the
frame's histogram, or from the roll median where the selection
holds more than one frame. It is a button the user presses,
never an automatic step on import, following Open Negative
Initiative's rule that nothing decides on its own, and it is
distinct from the Phase 1 manual balance: it is measured, not
set. The measurement is the frame's median density relative to
its base, per channel, and the balance is the distance from
each channel's median to the mean of the three, in stops
(`auto_color_balance` in `negative.rs`), clamped to the
sliders' range of -2 to +2. Pressing it again measures again
from the frame as it stands, not from the balance already laid,
so it does not drift.

Two things make the measurement mean what it says. First, the
medians are measured on the un-balanced densities, the same
densities the auto black and white points are measured on, so
the balance shifts the picture against fixed points: a balance
that equalizes the medians moves the midtones toward neutral
instead of cancelling itself out against points measured after
it. Second, a strip scan biases the medians toward the clear
film, which reads as density 0 in every channel after the base
subtraction: the border dilutes the cast estimate toward zero,
it does not invent one. On a cropped frame the medians are the
scene's. The roll median is the per-channel median of the
frames' balances (`median_balance`), so one frame's balance
does not set the roll, and a frame left out of the measurement
is not developed at all.

The button runs out on its own thread, like the roll
measurement, and lands the same way: the balance on the open
frame's edit, recorded for undo, and the Negative section
synced over the rest of the roll (`panel/roll.rs`,
`land_auto_color`). The status names the balance it set, in
stops. Nothing measured is a status line, not a silent no-op.

### The selector

The panel's stock menu is a ComboBox, neutral first, then the
catalog's stocks for the film type, each with its version. The
Rust side maps the index to a name and version in `read_edit`
and rebuilds the menu in `show_edit`, so the menu is always the
catalog's for the film type on screen. A stock with no curve
yet is not in the menu: the section names it under the menu
instead, with the frame it needs. Switching film type resets
the choice to neutral, since a stock of one type does not carry
to the other.

The UI crate cannot compile on this VM (greycard-slint
OOM-kills cargo check on greycard-ui), so the panel and the
Slint changes rest on careful reading plus the review loop, as
before. `cargo test -p greycard-ui` on Nick's MacBook remains
the un-run merge gate, as before.

### Stocks shipped, and the measurement reality

No ColorChecker frame exists for any stock, and no Portra 160,
Gold 200, or HP5 Plus frame exists at all. The spec's
measurement method (section 7.4) needs a ColorChecker and a
grey card shot on each stock, daylight and tungsten, camera
scanned on the A7R V with the film base border in frame, and
none of that has been shot yet. So the framework ships complete
and only one stock ships with a curve, and the rest ship as
unavailable, listed but unselectable, with the frame each needs.
No curve was fabricated for a stock with no reference frame:
a made-up curve would be a claim of a measurement that does
not exist, and the menu would be lying about it.

Shipped with a curve:

- Tri-X 400 v1, black and white, the identity curve,
  provisional. The measurement found no per-channel correction:
  the neutral conversion of the reference frame
  (A7R09384.ARW, MIT Kresge Auditorium, 35mm, A7R V camera
  scan) is already neutral, full-frame 8-bit sRGB mean
  (161, 161, 161), B-R 0, every cell of the measurement grid
  R=G=B exactly, including the darkest cell. A mono curve that
  is not the identity would put a cast on that frame, so the
  identity ships and the residual error is zero by construction
  on this frame. What would change this curve: a grey card shot
  on Tri-X, daylight and tungsten, camera scanned on the A7R V
  with the film base border in frame, showing a residual tone
  error the neutral conversion leaves behind. Until that frame
  exists this stock stays provisional at v1. Its
  `measured_from` says so.

Unavailable, listed but unselectable, with the reference frame
each needs (a ColorChecker and a grey card on the stock,
daylight and tungsten, at box speed, developed normally,
camera scanned on the A7R V with the base border in frame):

- Portra 400, Ektar 100, Portra 160, Gold 200, Superia 400,
  Cinestill 800T (color), HP5 Plus, Delta 3200 (black and
  white). Portra 400 and Ektar 100 have frames on hand
  (A7R09388.ARW, a night baseball strip on Portra 400;
  A7R09319.ARW, the Wildwood crow sculpture on Ektar 100) but no
  ColorChecker or grey card frame for either, so neither ships
  with a curve: a curve fitted to one scene's guessed neutrals
  would be a white-balance correction wearing a stock's name, not
  a measured stock curve. The other six have no frame at all.

### Hand-measured bases, and what they do and do not support

A base is only as good as its measurement, and the Phase 2
sampler returned a base for Ektar that does not exist anywhere
in the file, so the Phase 3 bases were measured by hand from
linear develops, not from the sampler. The tool was `greycard
develop --demosaic bilinear -o <name>-linear.tif`, a 16-bit
linear Rec.2020 TIFF of the negative as scanned: the Negative
conversion does not run in `develop`, so the TIFF is the
working image the stage reads. Bilinear, not the default
amaze-vng4, because the rebate is flat and the demosaic does
not move a flat region's median, and the debug build takes ten
minutes a frame at the default. One trap on the way: PIL
mis-decodes this TIFF, a predictor-2 LZW file, and returns the
differences, values 0 to 67, instead of the samples. The true
values came from tifffile 2023.4.12 with imagecodecs, max
17163 on Ektar against a raw peak of 2596 out of a 16383 white
level: the scan itself sits at about 16 percent of full scale,
which is why the numbers look small. Any base measured from
the PIL read would have been wrong; the numbers below are the
tifffile ones.

Ektar 100, A7R09319.ARW (Wildwood crow sculpture): the rebate
is the pale band at columns 900 to 1400, flat within 1.5
percent in the clean middle rows. Hand-measured linear base,
rows 2000 to 5000 by columns 950 to 1400, median: [0.220,
0.126, 0.076], R 2.9 times B, G 1.66 times B. Orange, as a
C-41 base should be. The pre-fix sampler's [0.19, 0.21, 0.33],
blue highest, does not exist in the file: no region of it
reads blue highest. The sidecar's sampled [0.15, 0.17, 0.25]
is the same wrong value and is not to be trusted. The fixed
sampler in 51da6ff was verified by reading the code and its
tests, not by running the UI, which cannot run here: the
dropper sends its develop at once and a pick waits until that
develop is the picture on screen, so a pick reads the
converted picture's clear film, not a stale one. The
hand-measured base is what a fixed sampler should return on
this frame, within sampling noise.

Portra 400, A7R09388.ARW (night baseball strip): the rebate
is not flat. It rises about 30 percent across its width, from
[0.159, 0.080, 0.045] at columns 600 to 700 to [0.210, 0.123,
0.080] at columns 1900 to 2100, and the rows vary too, so no
single number is the base to better than about 15 percent.
The flattest part reads [0.19 to 0.21, 0.11 to 0.12, 0.07 to
0.08]. That brackets the Phase 2 numbers rather than
overturning them: the sampled [0.18, 0.07, 0.03] reads low in
green and blue, the "true clear film" [0.27, 0.11, 0.07]
reads high in red. The gradient is light falloff across the
strip, and it is why this frame cannot pin a Portra base, let
alone a Portra curve. The sidecar keeps the fallback base
[0.80, 0.50, 0.30], which is provisional and says so.

Neither base supports a curve. A base is the film's zero of
density; a curve is the film's color through the tones, and
that needs a neutral reference in the scene, which neither
frame has. The crow sculpture has no grey card, the baseball
strip has no grey card, and guessing neutrals from a sculpture
or a night game would be a white-balance correction wearing a
stock's name. So Portra 400 and Ektar 100 ship unavailable,
and the shot list below is what unblocks them.

### Tri-X verification, criterion 3

The shipped Tri-X 400 v1 is the identity curve, and the
verification is the neutral conversion's own: on A7R09384.ARW
(MIT Kresge Auditorium), the neutral export's full-frame
8-bit sRGB mean is (161, 161, 161), B-R 0, every cell of the
measurement grid R=G=B exactly, including the darkest cell.
A mono curve that was not the identity would put a cast on
that frame, so the identity ships and the residual error is
zero by construction on this frame. Re-verified with the
Phase 3 build: the export through the stock Tri-X v1, from
the same edit (base [1, 1, 1] manual, exposure 0, auto black
and white on), gives the same numbers, full-frame mean (161,
161, 161), B-R 0, every grid cell R=G=B exactly. The older
`out/A7R09384.jpg` measures (147, 161, 169) instead, but it
was exported seven minutes before the current sidecar was
written, from an earlier edit state, so it is stale, not a
contradiction: the sidecar on disk now and the neg-on snapshot
are identical, and the fresh export from that edit is neutral.

### Acceptance criteria, and the shot list

1. Portra 400 closer than neutral on a different roll by
   per-patch error: BLOCKED. No ColorChecker frame exists for
   Portra 400, and no Portra curve ships, so there is nothing
   to compare and no second roll to compare it on.
2. Gold 200 closer than neutral on a different roll by
   per-patch error: BLOCKED, the same way. No Gold frame
   exists at all.
3. Tri-X neutral within tolerance, mono curve introduces no
   cast: VERIFIED, on A7R09384.ARW, as above.
4. A removed stock renders neutral with the exact message and
   does not fail to open: VERIFIED, by test
   (`a_removed_stock_renders_neutral_with_a_skip` in
   `stages.rs`), which asserts the stage is present, the curve
   is None, the skip is present, and the message is the
   spec's sentence.
5. No regression in the Phase 1 and 2 criteria: VERIFIED by
   scoped tests. The core develop suite passes (434 passed,
   8 ignored), the edit-io stock suite passes (7 passed), the
   engine stock and roll suites pass (2 and 5), and the GPU
   parity suite passes on llvmpipe (8 passed, including the
   new curve case and the sweep with curves in a third of its
   cases). The UI crate's tests are the un-run merge gate, on
   Nick's MacBook, as before.

The shot list, per stock, so criteria 1 and 2 can be measured
and the unavailable stocks can ship: a ColorChecker and a grey
card shot on the stock, daylight and tungsten, at box speed,
developed normally, camera scanned on the A7R V with the film
base border in frame. That is the reference frame each
unavailable stock's note names. For Portra 400 and Ektar 100
the frame is the same, on a roll of that stock; for Portra
160, Gold 200, Superia 400, Cinestill 800T, HP5 Plus, and
Delta 3200 it is the first frame of that stock. Until those
frames exist, the curves stay unshipped rather than invented.
