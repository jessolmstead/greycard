# Radius-specialized and fused GPU local-contrast box filters

Separable box means accounted for roughly half of GPU local-contrast
runtime because dynamic window loops in `local_contrast.wgsl` receive
Naga loop-bound guards and are not unrolled by drivers, and small-radius
guided filters (Texture and Clarity's low-pass) paid extra full-frame
texture round-trips per pass.

## What changed

- **Radius-specialized separable box shaders (`local_contrast_box.wgsl`).**
  Removed the dynamic `box_rows`/`box_cols` kernels from
  `local_contrast.wgsl` and replaced them with a template expanded per
  radius with unrolled workgroup loads and window summations. Both
  entry points for a radius are compiled from a single shared shader
  module inside `scoped(...)` (so failed builds are never cached) and
  reused across runs.
- **Fused small-radius box mean and guided-filter moments
  (`local_contrast_fused_box.wgsl`, `local_contrast_fused_moments.wgsl`).**
  For radii `<= 8` (covering Texture's entire range up to 16384 px),
  a workgroup patch plus its halo fits within the 16 KiB WebGPU default
  workgroup storage limit (`WORKGROUP_FLOATS = 4096`):
  - `box_mean` computes horizontal and vertical box means in shared
    memory without an intermediate scratch plane (Clarity's low-pass
    drops from 4 dispatches to 2).
  - `moments` computes window mean, mean of squares, variance, slope,
    and intercept in a single dispatch, reducing Texture's guided filter
    from 9 dispatches (4 separable box means + `coefficients`) to 3.
  Each fused kernel lives in its own module so per-module workgroup
  storage stays under 16 KiB and `box_mean` declares no unused bindings.
- **Same output as before.** Metal compiles with fast math and may
  regroup a chain of additions once it is written out. Every window
  sum's additions, and the guided filter's two means, go through
  `pinned()`, which XORs the bits with a zero the compiler cannot prove
  is zero, so they keep the order of the loops they replace. The result
  is bit-identical to the previous kernels' rather than merely within
  the reference's tolerance.

## Verification

- `cargo fmt --check` and `cargo clippy -p greycard-gpu --all-targets -- -D warnings`.
- Unit tests Naga-validate all generated separable and fused shaders,
  assert all template placeholders expand, verify `Params` offsets
  across all templates, and verify shared-memory bounds up to
  `MAX_RADIUS`.
- Integration tests in `crates/greycard-gpu/tests/local_contrast.rs`
  (including deterministic boundary tests at radii `3`, `4`, `8`, `9`)
  verify agreement with the `f64` reference within `5e-5` relative.
- On a 102 MP frame, Texture, Clarity, and all three together hash
  bit-identical to the previous kernels' output.
- On M1 Pro (Texture and Clarity at 0.3, best of 5), total GPU local
  contrast drops from 0.52 s to 0.30 s at 102 MP and 0.104 s to 0.064 s
  at 24 MP.
