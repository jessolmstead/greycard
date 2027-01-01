# Paperless negative film simulation

*Issue `#996`.*

## Context

Previously, **FILM** always printed a negative stock onto a paper stock
(`Stage::Film` outputting `Source::Film`), replacing greycard's display
curve and look table. Hybrid photographers who also scan real negatives
could not simulate a negative stock without paper and invert it through
greycard's own **NEGATIVE** stage and Develop pipeline (**Light**,
**Color**, **Curves**, **Look**, **Per channel** / **AgX**).

## Design

### Data model and feature level

- `Film::NO_PAPER = "none"` represents a negative developed without a
  paper print (`Film::is_paperless()`).
- `Edit::converts_scan()` (`negative.converts() && !film.is_paperless()`)
  distinguishes a real scanned negative (which converts early, right
  after Lens) from a paperless simulated negative (which converts after
  `Stage::Film`).
- `PAPERLESS_FILM_LEVEL = 50` guards edits with `film.is_paperless()`
  so older builds do not render them without the film simulation or
  overwrite them.
- `key::FILM` is bumped to `"film-5"`.

### Film model and GPU parity

- `Params::negative_scan()` sets `scan_film = true`, `output =
  RgbSpace::Rec2020`, `output_encode = false`, and `output_compress =
  OutputCompress::off()`, with glare and unsharp disabled on
  `SpatialParams`.
- `Model::film_base_transmittance(Path)` evaluates `[0.0; 3]` through
  `Model::render`, returning the stock's exact unexposed `D_min` +
  orange mask transmittance in linear Rec.2020.
- The existing GPU film shaders (`print_scan` with `PRINTED == 0u`)
  already handle `scan_film = true` without WGSL changes. On the GPU
  walk, `Stage::Film` skips the viewport-texture fast paths when
  `stage.paperless` is true and reads back `WorkingImage` so CPU
  `Stage::Negative` runs immediately after.

### Pipeline order and invariants

- For a paperless negative, `stages.rs` omits early `Stage::Negative` /
  `Stage::White` and omits `Stage::FilmLight` (since output enters
  `Stage::Finish` as `Source::Scene`, emitting `FilmLight` would apply
  masks and scene vignette twice).
- The order after `Keep::Developed` is `Stage::Film(paperless) ->
  [Stage::Negative] -> Stage::Finish`.
- **Exposure split:** `FILM` Exposure shifts the scene light hitting
  the film stock (`baseline + film.exposure_held()`, with no
  `GreyMatch`); `NEGATIVE` Exposure adjusts density-space inversion;
  `LIGHT` Exposure acts post-inversion in `Stage::Finish`.
- `Stage::Film` sets `st.meta.source = Source::Scene(Baseline::ZERO)`
  (`fixed: true`, ignoring `edit.lift` and `edit.light.baseline` so
  raw baseline and lift are never double-applied in `Finish`), passes
  its exact `D_min` base to `Stage::Negative` when `base_source ==
  Fallback`, and refreshes `taps.guide` from the post-inversion
  positive while keeping `BeforeFilm` for global Auto WB.
- `mask_base::base_edit` gates `negative` and `auto_black_white`
  geometry on `edit.converts_scan()`, so dragging `NEGATIVE` sliders on
  a simulated negative never invalidates AI masks.

### UI

- **None** appears at the top of **FILM**'s **Paper** menu above a
  separator (`DropdownButton::first`).
- Picking **None** on a negative stock auto-enables **NEGATIVE** with
  the matching film type (`ColorNegative` or `BlackWhiteNegative`) in
  the same history step. Picking a real paper or a slide stock turns
  **NEGATIVE** back off if **None** turned it on (and resets `paper`
  away from `"none"` on slides). Toggling **Film** off turns
  **NEGATIVE** off while keeping the session flag so turning **Film**
  back on restores it. Manually toggling **NEGATIVE** clears the flag.
- **NEGATIVE** displays **Base: from film**, populates the base swatch
  with the stock's `D_min` transmittance, and disables **Sample film
  base** while paperless.
- Mask Neutral and Color mask droppers keep **Film** on while
  paperless; global Neutral and Defringe droppers still read the
  pre-film scene.
