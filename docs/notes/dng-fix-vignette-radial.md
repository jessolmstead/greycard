# A DNG's radial vignette opcode (`FixVignetteRadial`)

*2027-01-01*

A DJI Mavic Pro DNG (`DJI FC220`) carries both `FixVignetteRadial`
(opcode 3) and `GainMap` (opcode 9) in `OpcodeList3`. The radial
polynomial accounts for up to 3.2× (+1.68 EV) of corner brightening,
while the `GainMap` carries the smaller residual color shading. Because
`opcodes::corrections` skipped `FixVignetteRadial` (left out in §513)
and Lensfun has no entry for `DJI FC220`, corners opened roughly 1.7
stops too dark.

## Parsing and math

- `opcodes::corrections` parses `FixVignetteRadial` (opcode 3) in
  `OpcodeList3` into `PostOp::VignetteRadial(VignetteRadial)` in file
  order alongside `GainMap` and `WarpRectilinear` / `WarpRectilinear2`.
- `parse_vignette_radial` reads the seven big-endian `f64` parameters
  (`k0..k4`, `center_x`, `center_y`; 56 bytes), rejecting non-finite
  coefficients and centers outside `0..=1`, matching `parse_warp`.
  Identity opcodes (`k == [0.0; 5]`) are skipped at debug level, and a
  list is capped at `MAX_VIGNETTES` (4).
- `develop::warp::apply_vignette_radial_rgb` evaluates the DNG 1.7
  radial polynomial `g(r) = 1 + k0 r^2 + k1 r^4 + k2 r^6 + k3 r^8 +
  k4 r^10` with Horner's method at each pixel or bin block's center
  in active-area coordinates (`at.x + x * bin + 0.5 * bin`), normalized
  by the farthest corner distance from `(cx, cy)` and clamped to
  `r^2 <= 1.0`.
- Clamping matches `apply_gain_maps_rgb`: gains are clamped continuously
  to `0..=f32::MAX` (with `NaN` falling back to `1.0`), unclipped
  samples scale within `0..=limit[plane]`, and samples already at
  `limit[plane]` stay clipped. Monochrome frames keep
  `PostOp::VignetteRadial` through `post_ops_of` and scale all three
  channels identically.

## Pipeline integration and lens suppression

- `apply_post_ops` runs `PostOp::VignetteRadial` in file order, flushing
  any queued warps before it so shading applies in the coordinate frame
  the list specifies.
- `PostOp::is_shading()` groups `GainMap` and `VignetteRadial` together:
  - `warp::shaded` leaves both out when `DevelopSettings::file_shading`
    is `false` (the Lens section's **Vignetting: Off** switch).
  - `DngTags::has_shading` (replacing `has_gain_maps`) and
    `greycard_edit::lens::FileCorrects::of` mark `vignetting = true`
    for either opcode, so Lensfun's automatic vignetting stands down
    and the editor's **Vignetting: Auto / Off** switch acts on
    `FixVignetteRadial` frames with no UI or sidecar schema change.
- `fuzz/fuzz_targets/dng_opcodes.rs` asserts the `MAX_VIGNETTES` cap
  alongside `MAX_POST_GAIN_MAPS` and `MAX_WARPS` while exercising
  `apply_post_ops` at `bin = 1` and `bin = 2`.
- `DNG_DECODE` stays at `dng-decode-4` and `PROCESS` at `18` (both
  unreleased, following the `dng-decode-3` convention).

## Limits

These match the existing limits for `GainMap`:

- Lifted highlights are held at the per-channel clip rather than raised
  above it.
- A lens picked by hand in the Lens section still applies its own
  vignetting on top of the file's `FixVignetteRadial`.
- Merging an HDR, building a focus stack, or exporting a `--dng` file
  does not record that the correction is already baked in.
