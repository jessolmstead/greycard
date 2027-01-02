# A DNG's own hue map on the embedded route

*2026-12-31*

Issue 1229. §1163 read a DNG's `ProfileHueSatMap` and `ProfileLookTable`
from IFD 0 into `DngTags::tables`, and applied both with the file's own
render (`DevelopSettings::gain_table`). A file with no gain table map —
notably a DNG out of Adobe DNG Converter, which embeds `Adobe Standard`
as a coupled pair of `ForwardMatrix1/2` and `ProfileHueSatMapData1/2`,
plus a `ProfileLookTable` — still went through `ForwardMatrix1/2`
without its `ProfileHueSatMap`. Because Adobe's forward matrices map
camera RGB into a deliberately desaturated intermediate space that the
paired hue map restores, those files rendered roughly 45% desaturated.

## What we did

- **Apply `ProfileHueSatMap` on the embedded route.** Whenever no DCP is
  chosen (`settings.profile.is_none()`) on a color frame that carries at
  least one valid `ProfileHueSatMap` in `DngTags::tables`, `prepare_inner`
  builds `prepared.own_profile` from `Profile::from_frame(frame)` even
  when `frame.own_render()` is false, and `finish` applies its
  CCT-blended `MapStage` straight after the camera matrix. This runs
  regardless of whether `ForwardMatrix` is present or whether a phone
  DNG's own render is switched off: per DNG 1.7.1.0, `ProfileHueSatMap`
  belongs to color calibration alongside the matrices, so turning off a
  phone's tone rendering no longer leaves its forward matrix unpaired.
- **Keep `ProfileLookTable` with `own_render` alone.** On a file that
  does not offer its own render (`!frame.own_render()`), `prepare_inner`
  clears `own_profile.look`, and `finish` only runs a profile's look
  table when either `own_render` is active (`settings.gain_table` with a
  placed `gain_table` and no chosen DCP) or a DCP is explicitly chosen
  with `settings.profile_look`. A caller with `DevelopSettings::default()`
  (where `profile_look` is `true` for DCPs) never applies an embedded
  `ProfileLookTable` on the embedded route.
- **Keep chosen DCPs, monochrome DNGs, and plain DNGs untouched.**
  Choosing a DCP still skips `Profile::from_frame` and overrides the
  file's embedded hue map. Monochrome DNGs (`SensorLayout::Monochrome`)
  skip hue maps as they skip the other color steps. Plain DNGs without
  `ProfileHueSatMap` or an own render (such as `dnglab` conversions)
  keep `own_profile: None` and develop bit-for-bit as before.

## The pictures kept

`dng-decode-4` and process 18 from §1163 are not released yet, so this
shares `dng-decode-4` and process 18 (as `dng-decode-3` did across two
unreleased changes). A camera match fitted on converted DNGs before
this was fitted on the faded picture, so it may want a refit.

## Measured

Exported on the CPU (`greycard export --no-sidecars --cpu --long-edge
1600`, Embedded profile, comparing `0.15.0` against this branch) using
`mean(max(R,G,B) - min(R,G,B))` in 8-bit sRGB and mean luminance `Y`:

| Frame | Source ARW sat | DNG before sat | DNG after sat | DNG Y (before -> after) |
|---|---:|---:|---:|---:|
| Sony ILCE-6700 `DSC08537` (ISO 100) | 30.46 | 16.65 (-45.3%) | 29.97 (-1.6%) | 83.82 -> 81.92 |
| Sony ILCE-6700 `DSC09061` (ISO 800) | 20.34 | 11.03 (-45.7%) | 17.51 (-13.9%) | 20.81 -> 20.38 |
| Canon EOS R5 Mark II Adobe JXL linear | — | 18.39 | 33.67 (+83.1%) | 72.70 -> 73.19 |
| Canon EOS R5 Mark II Adobe JXL mosaic | — | 18.12 | 33.19 (+83.2%) | 72.74 -> 73.24 |
| `dnglab` JXL DNG (no forward matrix or hue map) | 30.46 | 30.48 | 30.50 (+0.1%) | 95.50 -> 95.50 |

On `DSC09061`, the remaining difference against the `.ARW` follows the
DNG's `BaselineExposure` luminance offset (`Y` 20.38 vs 23.06; `sat / Y`
goes from `0.530` before to `0.859` after, against `0.882` on the
`.ARW`). The `0.02` difference on the `dnglab` DNG against `0.15.0` is
from the process 18 changes between `0.15.0` and `master`; against
`master` without this change, synthetic DNGs with no hue map match to
the bit.

## Left

- `greycard-core::dng`'s linear and merged DNG writers copy a source
  frame's `ForwardMatrix1/2` without copying its `ProfileHueSatMap`
  tags.
- `BaselineExposureOffset` and `ProfileHueSatMapData3` remain unread, as
  noted in §1163.
