# Try listed non-compliant GPUs before software

Issue 381.

## The cause

`wgpu` hides an adapter whose native driver reports conformance
`0.0.0.0` unless `InstanceFlags::ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER`
(or `WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER=1`) is set. Mesa's
Vulkan drivers for Apple Silicon on Linux (Borealis on an M4, early
Honeykrisp on an M1) report it, so the GPU is hidden: Slint's first
select finds no compliant GPU, `adapter::probe()` sees only lavapipe (or
nothing), and greycard draws in software with the ops on the CPU;
`greycard export` declines the software adapter and runs on the CPU too.

## The decision

A non-compliant driver is untested by its own account, and one that
crashes or hangs in the setup is not something a start can catch. So
greycard tries a non-compliant GPU by itself only where it has been
tested, case by case, from a short list in the code, and a GPU on the
list that a start died on is not tried again.

- **The list (`greycard_gpu::NONCOMPLIANT_LIST`).** An entry matches
  on what `wgpu::AdapterInfo` reports, and on the system:
  `std::env::consts` OS and architecture, the backend, the start of the
  adapter's name, and a word in its driver's name or info. The first
  entry is the Apple GPU under Mesa on Linux aarch64: Vulkan, a name
  starting `Apple M`, a driver saying `Mesa`. Tested on an Apple M4
  (`Apple M4 (G16G B1)`, Borealis Mesa 27.0.0-devel, Fedora 44 aarch64).
  Anything else behaves as before. `WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER=1`
  still lets anyone try their own GPU and report back, which is how an
  entry is added; `=0` opts out of the list too.
- **Only where there is no compliant GPU.** A machine whose first
  select succeeds pays nothing. The list is read only after Slint's
  select failed (the window) or wgpu's request found no hardware GPU
  (`greycard-gpu`'s own devices, the export's), and enumerating with the
  flag happens only on a system some entry is for.
- **One rule for an adapter named by hand.** With `WGPU_ADAPTER_NAME`
  set, neither the window nor `greycard-gpu` looks at the list: the name
  keeps wgpu's meaning, as `SLINT_WGPU_CPU` does (`adapter::asked`).
- **A start that died on it is not tried again.** Before the window's
  select on a listed GPU, the GPU marker (`gpu_marker`) gains
  `noncompliant: setup`. A start that dies (or hangs and is killed)
  between there and the renderer's setup, or whose event loop ends in an
  error first, leaves `noncompliant: died`, and every later start skips
  the GPU and draws in software, until the marker file is deleted, which
  the log names. Such a death is the GPU's alone: it is not counted
  against the backends, so on Windows it would cost no pin to DX12. A
  select on the GPU that comes back an error is no death; the start goes
  on to the software adapter, and the next start tries the GPU again.
  A device or surface refused in the event loop goes to software by the
  existing `software_start` ladder.
- **Our own message.** Where the select on the listed GPU fails and
  there is no software adapter either, the start ends with
  `adapter::nothing_error()`, as before, with Slint's errors in the log.

## Open

- `greycard export` uses the list but not the marker, which is the
  window's: an export on a listed driver that crashes in the setup
  crashes every time, until `WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER=0`
  is set.

## Verified

- Unit tests: `greycard-gpu`
  (`the_noncompliant_list_takes_what_was_tested_alone`,
  `noncompliant_fallback_honors_the_env_and_compliant_gpus`),
  `greycard-ui::adapter` (`a_noncompliant_gpu_is_tried_before_software`),
  and `greycard-ui::gpu_marker` (the death, the skip, a live start, a
  failed run, and the line on disk around the select).
- Release build on the M4 above, of this change before the list and the
  marker: `greycard-ui` with no environment variables takes
  `Apple M4 (G16G B1)` for both the viewport and the engine's ops.
