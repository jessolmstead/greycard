# Film negatives

The **Negative** section, in the Develop tab above White Balance,
turns a camera scan of a film negative into a positive. It inverts
by density, not by flipping the values: each stop of scene light is
the same distance apart, so the highlights keep their room and the
Light section's Highlights still lightens the highlights of the
positive. It is not the "Warm Negative" preset, which is a look for
a picture that is already a positive.

The section works on raw scans and on 16-bit TIFF scans. It does
not work on an 8-bit picture: 8-bit has too little headroom for a
clean conversion, so the conversion is skipped and the frame stays
a negative instead of converting badly. Use the raw scan or a 16-bit TIFF.

## Turning it on

The section is off on every frame, including frames that are
negatives. Nothing detects a negative on import; you turn it on.

1. Open the frame. Before the section is on it looks like a
   negative: orange for C-41, inverted tones, dark sky, light
   ground.
2. Open the Negative section and switch it on. The film type is
   Color Negative by default.
3. Click **Sample film base**, then click clear unexposed film in
   the picture: the border between frames, the leader, or the
   rebate. While the dropper is out the picture shows the negative
   as scanned, so you can see the clear film to aim at. **Esc**
   puts the dropper down.
4. The frame converts. Sky brighter than the ground, skin
   plausible, no cyan cast.

The sampled base is shown as three numbers, one per channel, in
linear working space, and as a swatch: orange for C-41, near
neutral grey for black and white. Re-sampling replaces the stored
base, and undo takes it back. The history step is named "Sample
film base".

## If no base has been sampled

The conversion uses a fallback base for C-41 film and the section
says so: "Film base not sampled. Color is approximate. Sample the
clear film border for accurate color." The fallback is a typical
orange base, not your roll's, so sample the border whenever it is
in frame. The per-channel balance sliders still work over a
fallback conversion, so you can correct it by eye.

You can also type the base in by hand, in the three fields beside
the swatch. Typing a value marks the base as manual, not sampled.
This is for a base measured in another tool, or copied from one
roll to another by hand.

## The controls

- **Film type**: Color Negative (C-41, ECN-2), Black and White
  Negative, or Slide (Positive, E-6). A slide frame with Slide
  chosen renders exactly as with the section off: the section
  does nothing to a positive. Black and white negatives convert
  to a neutral positive; there is no color to balance, so the
  balance sliders are hidden for them. XP2 Super, which is
  developed in C-41 chemistry but holds a black and white image,
  goes here as Black and White Negative.
- **Exposure**, in stops, −2 to +2. The conversion exposure,
  applied as part of the inversion, not the Light section's
  Exposure. Default +1.50 for color negative, 0 for black and
  white and for slide. The Light Exposure slider stays free for
  your exposure on the positive.
- **Balance**, Red, Green, Blue, each −2 to +2 stops. Filtration
  in the darkroom sense, applied before the inversion. Plus
  brightens that channel in the positive. This is the opposite of
  the darkroom printing direction, where adding filtration holds a
  channel back, so the sign is stated here on purpose: plus
  brightens.
- **Black** and **White**, in density: Black −0.5 to 4, White 0
  to 4. Where the thinnest and the densest scene content land.
  Black runs below zero on purpose: a base sampled a little off
  puts the clear film at about −0.2 of density, and the manual
  black point is what takes it back to black. By default they are auto,
  from the frame's histogram: the black point is the 0.1th
  percentile of density, the white point the 99.9th, measured
  separately in each channel, so a base sampled a little off in
  one channel does not pull the whole frame with it. The link
  switch joins the two sliders for hand setting only; it does
  not join the auto measurement. Turn **Auto black and white**
  off, then move a slider; the toggle puts the auto values back.
  The auto values in effect are shown under the sliders, with
  whether they came from this frame or from the roll. When the
  channels are unlinked there is a pair of sliders per channel,
  for color negative only; black and white film always shares
  one pair, since its channels are one silver.
- **Stock**: "None (neutral)". Stock curves arrive in Phase 3;
  the neutral conversion is the whole conversion in Phase 1.

## A roll

**Apply base to roll** copies the whole Negative section — base,
film type, balance, exposure, black and white points, and stock —
to every selected frame in the folder, through the same sync the
Sync button uses. The sync sheet opens with only Negative ticked;
confirm there to copy it. Select the frames in the library first,
then click it in the section. Each frame then owns its copy;
re-sampling one frame does not move the others.

**Auto base from roll** measures the roll instead of copying one
frame's numbers. Select the roll's frames, click it, and the
sheet lists them with a checkbox each. Measure develops each
checked frame and takes the trimmed median of their bases and
black and white points, so one tinted frame does not pull the
roll. Uncheck a frame to leave it out of the measurement; it
still converts with the roll base applied to it. The measured
base is marked "from roll" in the section, and the auto black
and white values in effect come from the roll while it is laid
on. Re-measuring replaces them.

## What the camera white balance is, and is not

The camera white balance, in Prepare, is the white balance for
the scan: the light panel and the sensor, usually As Shot or a
fixed daylight preset for the scanning session. Leave it there.
Do not set it off the orange film border before inversion; that
counts the base twice. The film base sample in the Negative
section is the film's zero of density, not the camera's white
point. After
conversion, the White Balance section's Temperature and Tint
still warm or cool the positive, and its Neutral dropper clicks
on something in the positive that should be grey, not on the film
base. The two droppers must not share state, and they do not.

## After conversion

Everything after the section acts on the positive, in its normal
direction: Light Exposure brightens the positive, Highlights
lightens its highlights, Shadows lifts its shadows, Curves act on
the encoded positive, and the Black and White section converts
the positive to mono. The histogram, the scopes, and the clipping
warnings always show the positive, never the negative, once the
section is on.

If a channel is clipped at the scan black level, that pixel reads
as the densest the scan can hold and maps to white, the brightest
the positive gets, with the detail lost. No detail is
invented, and the section says so when it happens: "Some shadow
detail was too dense for this scan to read", with the count of
clipped pixels. The highlight reconstruction in Prepare
runs before the inversion, on the mosaic, which is where it
belongs: a saturated sensor channel in the negative is a clipped
shadow in the positive after inversion.

## Command line

`greycard export` converts Negative edits, as the window does:
it walks the same stage list. `greycard develop` does not apply
the Negative conversion; a negative raw developed that way is a
linear DNG of the negative, as today.
