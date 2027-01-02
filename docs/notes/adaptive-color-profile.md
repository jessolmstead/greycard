# Adaptive color profile (beta)

Adaptive color is an image-adaptive camera profile stored alongside each raw
rather than as a single static `.dcp` table. Selecting **Adaptive color (beta)**
inside **CAMERA PROFILE** generates a per-frame adaptive map once from the
uncropped linear Rec.2020 develop, writes it to `.greycard/<raw>.adaptive.gcap`,
and evaluates it in real time on the GPU (and identically in the CPU export
reference) with an **Amount** slider from `0%` to `200%` (default `100%`).

## Pipeline representation

`greycard-core::adaptive_map::AdaptiveMap` mirrors Adobe's Adaptive Profile
structure (DNG 1.7 Profile Gain Table Map + 3D RGB Lookup Tables):

1. **Spatial Profile Gain Table Map (PGTM)**: a `128 × 96 × 33` gain table
   indexed by normalized `(u, v)` image coordinates and local log-luminance
   stops, evaluated with trilinear interpolation in linear Rec.2020.
2. **Up to three `33 × 33 × 33` 3D RGB Lookup Tables (RGBTs)** and optional
   `256 × 192` `u8` spatial masks.
3. **Amount scaling (`0.0` to `2.0`)**: applied live in the viewport shader and
   CPU finish without regenerating the `.gcap` aside (`0%` = identity, `100%` =
   full map, `200%` = amplified), preserving deep blacks and wide-gamut
   headroom.

Both `greycard-render::finish` (CPU reference) and `greycard-viewport`
(`viewport.wgsl`, GPU) evaluate the exact same stages; the GPU parity test
verifies agreement within `1/255`.

## Scene analysis and MIT-Adobe FiveK ONNX model

When the optional `ADAPTIVE_COLOR` model (`adaptive-3dlut-fivek-v1`, Zeng et
al. *Learning Image-Adaptive 3D Lookup Tables for High Performance Photo
Enhancement in Real-Time*, MIT-Adobe FiveK Expert C, Apache-2.0, ~2.38 MB total
from `square-zero-labs/image_adaptive_3dlut`, pinned by commit and SHA-256) is
installed:

- The lightweight classifier (`image_adaptive_3dlut_classifier_srgb.onnx`) runs
  on a `256 × 256` sRGB preview (~30 ms on CPU) to predict three basis weights.
- The three `33³` basis LUTs (`image_adaptive_3dlut_luts_srgb.bin`) are fused
  and lifted into greycard's linear Rec.2020 working space through the exact
  closed-form inverse of greycard's Narkowicz ACES tone curve, preserving wide-
  gamut color residual, HDR headroom, and anchored deep blacks.
- A gentle local-only `128 × 96 × 33` edge-aware PGTM provides halo-free shadow
  and highlight detail without double-boosting global contrast or saturation.

When the model is not installed, Adaptive color falls back to a restrained
offline PGTM + global RGBT map and shows **Built without AI model** with a
**Download model...** button underneath **Amount**.

## Sidecar, persistence, and UI

- **Sidecar**: `edit.adaptive` stores `{ enabled, amount, revision, version }`
  and bumps `levels::KNOWN` by one placeholder level per `CONTRIBUTING.md`.
- **Aside**: `.greycard/<raw>.adaptive.gcap` carries a compact header (magic,
  format version, base hash, flags) so staleness checks read under 80 bytes;
  archive and delete operations move and remove `.gcap` alongside `.gcd`.
- **UI**: **Adaptive color (beta)** sits directly beneath **Embedded** inside
  **CAMERA PROFILE**, mutually exclusive with `Embedded` and `.dcp` profiles
  (and suppressing a DNG's own render / embedded tone curve while active).
  **Amount** (`0%`–`200%`), **Update** / **Build**, and the optional model
  download button appear directly below the profile list when selected.
- **Batch**: the frame menu includes **Build adaptive profile** /
  **Build adaptive profiles ({n})** for pre-building maps across a selection.

## Why beta

The profile is marked beta while real-world rendering across camera bodies,
high-dynamic-range scenes, and optional semantic-mask extensions is gathered
from testers. The `.gcap` format carries an explicit version string
(`pgtm-rgbt-v1`) so future algorithm revisions can coexist cleanly without
changing existing edits silently.
