# An amount for the lens profile's vignetting

**Vignetting** in the LENS section was Off or Auto: the corners got all
of the profile's correction or none of it (issues 222 and 981). Some of a
lens's fall-off is often wanted, and the profile is not always right: on
the R6 II with the RF 50mm f/1.2 the camera's own correction is about
half of lensfun's (`docs/camera-match.md`).

## The decision

Off and Auto stay. Under Auto a slider, **Amount**, runs from 0 to 100%.
It is `Lens::vignetting_amount`, 0 to 1, at `FULL_VIGNETTING` (1) by
default and left out of a state there, so a state from before it reads,
writes, and is keyed as it was.

An amount the panel would round to 100% is full: ten steps of a
hundredth from 90% end at 0.99999988. A file's value past an end is read
as that end, which is how it develops (`held_vignetting`).

It scales the light the profile says is missing:

    falloff_shown = 1 + (falloff - 1) · amount

The fall-off is `1 + k1 r² + k2 r⁴ + k3 r⁶`, so this is the same
polynomial with each `k` times the amount (`Vignetting::scaled`). An
Adobe profile's model is the same polynomial by the time it is a
`LensCorrection`. `Lens::corrections` does the scaling, where the CPU,
the GPU, and a panorama's frames all take their numbers from, so no
shader and no op changed. The gain is the fall-off's inverse, so half the
amount is half the missing light and a little under half the gain.

At zero the profile's vignetting is dropped, as Off drops it, and the
section asks for no profile if it wanted nothing else of one. Off also
leaves a file's own gain maps unapplied; zero does not touch them.

## A file's own shading

A DNG's gain maps are not scaled, and they stand the profile's vignetting
down (`Lens::over_file`). The slider would do nothing there, so it is
hidden, as it is where the profile has no vignetting data and while the
profile is off. The value is kept. A lens picked by hand corrects over
the maps, so the slider shows for one.

## What followed

- The preset part `lens.vignetting` carries the switch and the amount.
- The Original (`\`) has its own amount, as it has its own switch.
- The history calls a change of it Lens, as every other of the section.
- Sidecar level 48 (`LENS_VIGNETTING_LEVEL`, a named number settled at
  landing): an earlier build would correct the whole and drop the field.
- A drag develops as the section's other sliders do. The lens comes
  before the picture the learned masks are made on, so a new amount has
  them made again, once, a second after the last develop (§522).

## Not done

- No amount over 100%, which Lightroom allows (to 200%).
- Lightroom's and RawTherapee's settings are not mapped to it.
- No flag for it on the command line.
