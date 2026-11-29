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
