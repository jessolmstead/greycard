# A raw as bright as the DNG made of it

A DNG opens at the neutral plus its `BaselineExposure` (§931). The raw
that DNG was made from has no such tag, and opens at its body's one
number (§141, §342). The two are the same picture, and they opened up
to 5.5 L* apart on the bodies measured below (#853). Adobe's tag is
one number for a body at an ISO, so a single pair says where every
other raw of that body at that ISO opens. greycard now learns it, when
asked, from raws and DNGs the user already has.

We ship no numbers. **Learn from DNGs**, in Settings under Editing,
reads the pairs of the library, the open folder, or a folder the user
picks, and keeps what they teach in `baselines.json` in the settings
folder. `greycard baselines PATHS` does the same from a terminal, a dry
run without `--write`. With no such file nothing changes anywhere.

It was first a block in the camera match's menu, since the question is
the same there: how this camera's raws should come out. But a fit is
one action, and its look does nothing until it is chosen, while what is
learned here holds for every unedited raw from then on. A lasting
default belongs with the others, where one looks for it to see or undo
it, so it is **Raw brightness**, below **New edits**. Nor is it part of
the match otherwise: a fitted look leaves brightness out on purpose
(§180) and is laid on at the end of the edit, while this is one number
at the start of it, read from the files and not fitted.

**Clear** asks first, in the list's header, since it moves every
unedited raw that uses what was learned. A run goes on with Settings
closed, in the jobs list. A picked folder is read with the folders
under it, as the raws and the DNGs often have one each, but not other
programs' packages, since a Lightroom catalog's previews are DNGs too;
it is not kept for the next start.

## The number

A sample is divided by its file's white less its black, and the DNG's
levels are not always the raw's as we read them: an R5 Mark II's raw is
14888 at ISO 200 and its DNG 16384. So the zero learned is

    0.44 + tag - log2(DNG range / raw range) - DR lift

where 0.44 is §931's neutral and the last term is the stop or two a
Fujifilm DR200 or DR400 raw is already lifted by its own start, which
Adobe's tag has in it too. The file holds this zero, not its distance
from the body's number, so a later change to that number moves no
learned body.

Only the ISOs learned are answered for. An R5 Mark II's tag is 0.43 at
ISO 100, 0.52 from 125 to 250, and 0.35 from 400, so a value between
two learned ones would be a guess.

## What pairs, and what is refused

A DNG goes with the raw its `OriginalRawFileName` names, if the body
and the capture time are the same too. A doubtful pair is refused with
its reason, never guessed at:

- a DNG no Adobe program wrote, or one with no tag or no original name;
- a raw that is not there, or two that both fit;
- a Fujifilm raw that does not say its dynamic range;
- a linear DNG, a raw already demosaiced, another size, or another
  color at the same photosite;
- levels that differ from color to color, or a black that is not the
  raw's;
- samples more than 1% apart at the median. The formula holds only if
  the DNG kept the raw's own numbers under other levels. A lossy DNG
  may be on another scale, and nothing need say so, so the samples are
  compared rather than the compression. A lossless one can be too: the
  converter writes a CFV 100C's samples 4.2% up, its black with them;
- a zero more than a stop from the body's own;
- two pairs of a body and ISO more than 0.03 apart: neither is kept,
  and a number learned before stays.

The metadata of all the files is read to find the pairs, a few hundred
KB of each, and five of each body and ISO are decoded, taken evenly
over them. One refused gives its place to another, up to twenty in all,
so a good DNG among lossy ones is still found. A camera's own
DNG is passed over without a word; every other refusal is in the log,
and Settings counts them. A run stopped keeps nothing, since the pair
that disagrees may be one it had not reached.

## Where it lives

In the frame's start, as §931's lift does, in a field of its own beside
it (`Edit::learned_lift`, edit level 50). An edit already made holds
none and does not move; Reset, the Original, and a new version take
what is learned at that moment, or none after **Clear**;
presets, paste, and sync do not carry it; an older build opens such an
edit read-only.

It is kept apart from the lift for a camera profile's own tone curve.
That curve reads a DNG at its tag, and a raw, which has none, at its
body's number less 0.37 (§680): one place for every body, up to 0.43
stops over the DNG. A learned zero is the DNG's tag on the raw's own
scale with the 0.44 neutral on it, so under the curve the neutral comes
off instead of the 0.37, and the raw is read where its DNG is
(`baseline::adobe_lift`). The profile's look table follows the curve.
Where the zero is within 0.03 of the body's number none is kept, and the
raw stays at the 0.37, at most 0.1 stops from its DNG.

The library keeps only what a file says of itself. What is learned is
laid over a row as it is read, so learning re-reads no file, and
deleting `baselines.json` undoes it for every frame not edited yet.

In the editor what is learned holds at once. The frames held are asked
again, from their rows where the index has them, and those nobody has
developed restart at the new number, by the road the lens setting and
the default preset take (`prefs::starts_moved`): the panel's edit is saved
first, so one just made is not mistaken for a start. A list whose read
was out meanwhile asks again as it lands. **Clear** goes the same way
back.

## Measured

Twelve raws of ten bodies and the DNGs Adobe DNG Converter 19.0 made of
them, exported at 1188 pixels, mean L* of the raw less its DNG's. Both
sides under the body's Adobe Standard profile with its tone curve off,
so that brightness is all that differs:

| Body | ISO | Zero learned | Before | After |
|---|---|---|---|---|
| Fujifilm X-T5 | 125 | 0.46 | +5.45 | -0.01 |
| Panasonic G9 II | 100 | 0.44 | +4.83 | -0.01 |
| Fujifilm X100VI | 250 | 0.46 | +3.92 | -0.01 |
| Canon R5 Mark II | 100 | 0.64 | +2.09 | +0.27 |
| Fujifilm GFX 100 II | 200 | 0.66 | +1.75 | 0.00 |
| Sony A7R V | 100 | 0.69 | +1.66 | -0.21 |
| Nikon Z5 II | 100 | 0.64 | +1.55 | -0.04 |
| Sony A7R V | 3200 | 0.69 | +1.35 | -0.16 |
| Canon R6 Mark III | 1600 | 0.72 | +1.22 | 0.00 |
| Canon R5 Mark II | 200 | 0.82 | -0.20 | -0.20 |
| OM-1 Mark II | 200 | 0.81 | 0.00 | 0.00 |
| Hasselblad CFV 100C | 64 | refused | +9.96 | +9.96 |

The R5 Mark II at ISO 200 is 0.02 stops off its body's number, under
the 0.03 that counts as none. The mean of the eleven learned goes from
2.2 to 0.1.

Opened as they are, with no profile, the same eleven go from 2.4 to 0.9
on average. A DNG brings Adobe's color matrices and the raw has ours,
so a frame of one strong color still differs: a blue sky from the X-T5
goes from +2.3 to -3.5, the sky being bluer and darker in the raw. That
is color, not exposure, and is left alone.

Under a profile's own tone curve, the makers' styles from Adobe's own
profiles, the same measure:

| Body | ISO | Profile | Before | After |
|---|---|---|---|---|
| Panasonic G9 II | 100 | Camera Standard | +6.03 | -0.01 |
| Sony A7R V | 100 | Camera ST | +3.19 | -0.07 |
| Canon R5 Mark II | 100 | Camera Standard | +3.02 | +0.05 |
| Canon R5 Mark II | 200 | Camera Standard | +0.62 | +0.62 |

The last is the 0.05 stops the 0.37 leaves where no number is kept.
With no file the four raws came out at the same L* as from a build
without this change.

Unchanged to the bit: a raw edited before its body was learned, and two
raws with no file against a build without this change.

## Left open

- The editor does not see what `greycard baselines --write` keeps while
  it is open, until it learns something itself or is started again.
- Reset can keep a number learned before for a frame whose start the
  editor does not know: a raw the library has no row for, edited in an
  earlier session, or one whose unsaved edit was carried over to a new
  list, until the list is read again. A new version from the Original is
  right in both.
- A camera-match look is still fitted at the body's own number, as §931
  left it for DNGs.
- I had no lossy and no linear DNG from Adobe's converter to try. Those
  refusals are tested on files the tests make.
