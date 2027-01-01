# The camera match settles a group's exposures together (2026-12-27)

§240 converged each frame's exposure match, because a frame left at a
different distance from the camera is a miss the shared table cannot
learn. This is the next layer of the same thing. The converged match
still puts each frame where the median of its own blocks' ratio to the
camera's is zero (`offset_stops`), and where the style's curve is far
from the develop's in shape that point follows how bright the frame is.
The camera did not expose those frames differently. Reported on issue
947 as a Classic Neg. night set that fitted two to three times worse
than a Classic Chrome daylight one; night turned out to be a confound
with the recipe.

**What was measured.** 215 frames of a GFX 50R in nine sets of 23 or 24,
each one recipe at one DR: the `--match-compare` records of issue 947
and four sets picked to pull night and recipe apart. The offset the
match settles on, per channel, in stops, and its rank correlation with
the median JPEG value of the frame's kept blocks:

| Set | Scenes | Offset min / median / max | sd | Follows tone |
|---|---|---|---|---|
| Classic Chrome, Highlight -2, Shadow -1, DR100 | daylight | -0.94 / -0.69 / -0.60 | 0.09 | +0.45 |
| same, DR200 | daylight | -1.03 / -0.81 / -0.54 | 0.12 | +0.10 |
| same, DR400 | daylight | -1.16 / -0.78 / -0.62 | 0.13 | +0.13 |
| Astia, all at 0, DR100 | night | -0.68 / -0.38 / -0.26 | 0.07 | +0.20 |
| Classic Neg., Highlight -2, Shadow -2, DR400 | night | -0.53 / -0.26 / +0.11 | 0.19 | -0.86 |
| Classic Neg., Highlight -1, Shadow 0, DR200 | daylight | -1.26 / -0.69 / -0.12 | 0.34 | +0.76 |
| Classic Neg., Highlight -2, Shadow +2, DR100 | night | -1.37 / -0.41 / -0.15 | 0.38 | +0.89 |
| same, DR400 | night | -1.52 / -1.08 / -0.29 | 0.45 | +0.76 |
| Classic Chrome, Highlight -1, Shadow +2, DR400 | dusk and night | -1.75 / -1.32 / -0.32 | 0.49 | +0.87 |

A record keeps a frame's blocks at two offsets, which is enough to
recover the per channel display curve from the records alone (one curve
explains 1.2 million block values to 0.002 stops at the median). With
the slider taken out, sliding each frame onto its set's one curve takes
a shift with an sd of 0.05 to 0.17 stops, and that is an upper bound. So
the camera's own exposure moves by about a tenth of a stop where the
match's offsets move by a third to a half.

**Why.** The ratio `log2(camera / develop)` depends on the scene level
when the two curves differ in shape, so its median lands wherever the
frame's blocks sit. Predicting each frame's offset from its set's one
camera curve and where its blocks sit gives a rank correlation of 0.83
to 0.95 with the offset the match settled on, in the five sets where it
moves. Putting one set's scenes through another's camera curve moves the
spread with the curve and hardly with the scenes: any DR400 scenes
through the Classic Chrome Shadow +2 curve give 0.38 to 0.43, through
the Classic Chrome Shadow -1 curve 0.09 to 0.12.

**What the match does now.** `greycard_match::exposure::Shared` is a
group's one relation between the develop's luminance and the camera's,
in stops: the median of the camera's over every frame's blocks at each
quarter stop of the develop's that holds 30 blocks, held rising.
`Shared::residual_stops` reads a frame against it: the median over its
blocks of the camera's luminance less what the group gives the
develop's.

`camera_match::settle_on_shared` runs once a group's frames are
measured. It finishes every frame again at the group's median offset,
takes the relation, and steps each frame with `iterate` (§240's step,
unchanged) until its residual against the relation is within
`CONVERGED`; then it takes the relation again from the frames where they
now stand and steps once more. A frame keeps an exposure of its own only
as far as it differs from the group's other frames at the same
brightness. A group under `MIN_FRAMES`, or one whose relation cannot be
taken, is left as `matched` left it, so a borrower's few frames are
measured as before.

`iterate` gives the offset it ended on, converged or not. A frame whose
steps end further from the relation than it began (the cap, or a step
that left no block) stays where it began: in the first round the
group's median, unless the finish there left it no block. Its pairs
there are still held, so it costs no finish. On the nine sets of the
table below it did not happen: the log counts 671 frames moved under
the two curves and none left back, and the harness prints the same
spreads, finishes and ΔE as without it.

**Stop, and the words.** The settle runs after a group's last frame,
where the bar does not move. It looks at Stop between finishes, the
steps inside `iterate` included, and a group stopped there is canceled
like one stopped between frames: not fitted, nothing written. It reports
`Progress::Settle`, a count of its looks at a frame (three a frame: the
median pass and the two rounds), said as each look ends, which the
sheet shows as `{done} of {total} exposure steps`, the bar left where
the frames left it as for the held-out fits. A finish of a frame the
cache does not hold develops the raw again. Timed through the harness
on a group of 40 with the cache's budget at 1 GiB (an eighth of 8 GiB):
the settle took 134 s under per channel and 143 s under AgX, against
12 s and 16 s with every develop held; 33 of 118 and 34 of 125 finishes
developed the raw again, and the slowest finish was 4.1 s. Stop waits
for the finish under way; a stop itself was not timed. Only the budget
was lowered, on a machine with 32 GB, so a real 8 GB machine may be
slower, and the app's own run was not timed this way.

The first version took the relation from the frames at the offsets
`matched` gave them, and got half way (0.0333 to 0.0168 on Classic Neg.
DR100): the relation was smeared by the spread it was there to take out.
Starting every frame at the median fixed it.

**Held out, on the real develops.** Master at `f76559e7` and this
change, every frame developed again under both curves, each set fitted
from the same develops with every frame held out: as `matched` settles
it, every frame at the set's median offset, and settled together. Oklab
ΔE, mean per frame:

| Set | Per channel: as settled | one offset | settled together | AgX: as settled | one offset | settled together |
|---|---|---|---|---|---|---|
| Classic Chrome HL -2 SH -1, DR100 | 0.0156 | 0.0178 | 0.0149 | 0.0157 | 0.0180 | 0.0151 |
| same, DR200 | 0.0144 | 0.0148 | 0.0134 | 0.0163 | 0.0152 | 0.0134 |
| same, DR400 | 0.0163 | 0.0144 | 0.0134 | 0.0175 | 0.0144 | 0.0134 |
| Astia, DR100, night | 0.0063 | 0.0032 | 0.0035 | 0.0103 | 0.0030 | 0.0032 |
| Classic Neg. HL -2 SH -2, DR400, night | 0.0203 | 0.0162 | 0.0160 | 0.0204 | 0.0163 | 0.0161 |
| Classic Neg. HL -1 SH 0, DR200, daylight | 0.0265 | 0.0198 | 0.0156 | 0.0429 | 0.0204 | 0.0160 |
| Classic Neg. HL -2 SH +2, DR100, night | 0.0333 | 0.0065 | 0.0078 | 0.0413 | 0.0053 | 0.0063 |
| same, DR400 | 0.0296 | 0.0075 | 0.0054 | 0.0488 | 0.0073 | 0.0047 |
| Classic Chrome HL -1 SH +2, DR400 | 0.0405 | 0.0154 | 0.0088 | 0.0549 | 0.0150 | 0.0080 |

Every set is better than before under both curves, and the spread of the
offsets inside a set falls from 0.34 to 0.83 stops to 0.04 to 0.17. One
offset for the whole set is simpler and a little better on two sets, and
worse than before on Classic Chrome DR100: the daylight sets have about
a tenth of a stop of real difference between frames, and the match as it
was tracked it. That is why the frames are stepped onto a relation and
not all put at the median.

**A group that mixes DR100 frames and lifted ones** (§1085: a recipe
short of twenty DR100 frames draws on its lifted ones). Two recipes,
DR100 and DR400 frames in one group, half and half, 24 and 48 frames.
Settled as one group, against the DR100 frames and the lifted ones each
settled on a relation of their own:

| Group | Curve | As settled | One relation | One per DR |
|---|---|---|---|---|
| Classic Chrome, 24 | per channel | 0.0165 | 0.0145 | 0.0149 |
| Classic Chrome, 24 | AgX | 0.0191 | 0.0172 | 0.0205 |
| Classic Chrome, 48 | per channel | 0.0163 | 0.0144 | 0.0146 |
| Classic Chrome, 48 | AgX | 0.0183 | 0.0166 | 0.0186 |
| Classic Neg., 24 | per channel | 0.0328 | 0.0084 | 0.0094 |
| Classic Neg., 23 | AgX | 0.0481 | 0.0121 | 0.0109 |
| Classic Neg., 48 | per channel | 0.0312 | 0.0078 | 0.0287 |
| Classic Neg., 47 | AgX | 0.0443 | 0.0096 | 0.0113 |

One relation is better than before in all eight and as good as or better
than one per DR in seven. Two relations leave the two halves at medians
of their own, which the shared table cannot learn any more than it could
learn a frame's. So a group has one relation whatever its frames' DR.

**What it costs.** A frame is finished again for the settle, so three
things of it are kept until its group is settled: its shrunk develop,
the camera's JPEG warped onto the develop's grid, and that JPEG's
coverage. At `LONG_EDGE` on these files (2048 x 1536) they are 36, 36
and 12 MiB. The develop is lent by the cache that already shares
develops between groups (`DevelopCache`), under its limits: 48 develops
and an eighth of the machine's memory. Past them the frame is developed
again for each finish. The laid JPEG and its coverage are held outside
that budget, 48 MiB a frame, 1.9 GiB over a sample of 40. Measured
before the cache, with every develop held: 87 MB a frame (2.1 GB over 24
frames, 4.2 GB over 48, the process's memory read before and after), and
the settle took 3.2 to 4.6 finishes a frame, 7 to 10 % on top of the
develops (9 s on 124 s for 24 frames).

**`FIT_VERSION` is 6.** A table fitted now differs from one fitted
before on the same frames. `STALE_FIT` stays at 2: a table from before
is no worse than it was.

**`--match-compare` measures it.** A group with the frames for it is
settled by the match's own function over its sample
(`camera_match::settled_under`), fitted for the sheet's figure and
written (`--match-write`) on those pairs, and the report's "The group's
exposures settled together" gives the offsets' spread and the fit before
and after. A record holds no picture, so the frames are developed again
for it (374 s of a 737 s run for 21 frames under both curves); what
comes of it is kept under `OUT/settled`. On the 21 dusk and night
frames above, run as the command line runs it: the offsets' spread went
from 0.48 to 0.12 stops under per channel and 0.67 to 0.12 under AgX,
and held out from 0.0413 to 0.0072 and 0.0576 to 0.0068. The nine
sets of the table above, each run alone the same way on this code, give
the table's figures again to the fourth decimal.

**Not done.** Only Fujifilm on one body
was measured. A maker whose JPEG brightness adapts to the scene is the
case the per-frame offset is for, and the relation keeps that term; no
such frames were on hand to check. On 3 of the 215 frames the offset
`matched` converges on depends on where the iteration starts (by up to
0.77 stops in a re-render of the records); that is §240's iteration, not
changed here.

Tests: `a_group_settles_on_one_exposure_whatever_its_frames_brightness`
(a synthetic group whose camera curve is twice as steep as the
develop's: own medians three stops apart, one offset after, and a frame
the camera exposed half a stop apart keeps its distance),
`a_settle_is_heard_and_a_stop_begins_no_other_finish`,
`stop_during_a_settle_writes_nothing`,
`a_frame_that_ends_further_off_stays_where_it_began`,
`a_settling_frames_develop_is_lent_until_it_is_let_go` for the cache,
`a_settled_groups_blocks_are_its_frames_in_order` for the harness, and
two of `Shared` in `greycard-match`.
