# A raw with no as-shot white balance

2026-12-28. Issue 937.

Opening an older Canon `.CRW` shot on Auto white balance, such as a
PowerShot G3 or G5 file, failed with `unsupported: file records no
as-shot white balance`. The samples, crop, black level, and white
level all decoded cleanly; only `as_shot_coefficients` was `None`, and
`color::resolve_white_balance` refused `WhitePoint::AsShot` without
it.

**Why the file has none.** For `ColorInfo1` (`0x0032`) CRW cameras
(PowerShot G3, G5, G6, S45, S50, S60, S70, and Pro1, plus the EOS
D30), `rawler` reads `ShotInfo[7]` (`0x102a`, white balance mode) and
returns `NaN` for mode `0` (Auto), as upstream `dnglab` commits
`f7412470` and `ae986fdd` intend: the preset table does not carry
per-shot Auto white balance multipliers.

Across 24 real Auto-WB CRWs (21 PowerShot G5 and 3 PowerShot G3
files, spanning 2850 K to 6850 K with flash on and off):

- Comparing a no-flash frame and a flash frame found zero unreferenced
  bytes in the CIFF heaps, and the embedded JPEG (`0x2007`) carries no
  EXIF or APP markers (`DQT`, `SOF0`, `DHT`, and `SOS` only).
- `ColorInfo1[0..496]`—including row `0` at byte 80, which `dcraw`
  reads for Auto—is byte-for-byte identical across all 21 G5 shots and
  across all 3 G3 shots. The only varying ranges (`u16[248..279]` and
  `u16[863..1023]`) are stale camera memory.
- Undocumented tag `0x107f` does not carry it either: indices `21` and
  `22` are identical (`305` and `234`) between a 2850 K G3 shot and a
  5750 K G3 shot, and index `23` does not track temperature.

Other editors handle the same gap without a per-shot tag. Darktable's
RawSpeed `CrwDecoder.cpp` still reads a fixed offset in `0x0032`
(byte 120, the Fluorescent preset row) regardless of `ShotInfo[7]`,
and its `temperature.c` falls back to a D65-matrix daylight balance
when coefficients are truly missing. Across 14 Lightroom 4-labeled G3
and G5 Auto-WB files, Lightroom reported 5500 K whenever the flash
fired (7 of 7) and tracked the unclipped raw Bayer grey-world average
when it did not (7 of 7, within a constant `+19.1` to `+20.8` mired
offset across 2850 K to 6500 K on both cameras, and `+27.1` to
`+27.7` mired at 6850 K where a simple D65-clamped check bottoms out).

**What is used instead.** When `as_shot_coefficients` is still `None`
after decoding (including `AsShotWhiteXY`):

- If the flash fired, resolve `5500 K` (`duv = 0.0`,
  `color::FALLBACK_FLASH_CCT`) through the frame's camera profile.
- Otherwise, call `rawler::imgop::balance::auto_white_balance(&image,
  3)` and normalize the result to green `1.0` via `as_shot`. This
  reuses `rawler`'s block-based grey-world estimator (12×12 blocks,
  rejecting blocks with clipped samples, subtracting black levels, and
  guarding against dark frames) without calling `rawler`'s develop
  path.

Raws that already record an as-shot white balance are untouched. A
monochrome frame keeps `[1.0; 3]`. The fallback is applied at decode
time in `rawler_backend::decode_source`, so `resolve_white_balance`,
`as_shot_temp_tint`, the White Balance sliders, Auto white balance,
and DNG export all see the resolved gains without special cases.

A plain daylight fallback avoids grey-world drift on strongly tinted
subjects, but leaves tungsten Auto-WB shots roughly 2500–3500 K too
warm. Grey-world alone handles tungsten, but pulls warm-ambient flash
shots roughly 1400–1700 K too cool. Checking flash fired avoids both.

**Reading flash from CIFF.** `rawler`'s CRW decoder does not yet
expose `exif.flash`. `decode::ciff::flash_fired` reads Canon's
`CameraSettings` (`0x102d`, `SHORT`) index `28` (`FlashActivity`: `0`
did not fire, nonzero and not `u16::MAX` fired) with a depth limit of
10, a visited-heap set, and a byte budget matching `rawler`'s CIFF
parser. In both `decode_source` and `white_source`, EXIF `Flash` bit
`0` is checked first and `ciff::flash_fired` is checked for CRWs. When
no as-shot white is recorded on a whole-file read, `white_source`
shares the same fallback as `decode_source`: 5500 K when flash fired,
or reading the samples for `rawler::imgop::balance::auto_white_balance`
otherwise. Piece-buffer reads return `known = false` so
`white_counted` reads the whole file instead of guessing from partial
data.

When `rawler` adds EXIF parsing to its CRW decoder, `decode::ciff` can
be removed.

**Scope and limits.** `CameraSettings[28]` was verified on PowerShot
G3 and G5 samples only, not yet on G6, S45, S50, S60, S70, Pro1,
Pro70, or EOS D30. Headerless CHDK `.CRW` dumps carry no CIFF heap, so
`ciff::flash_fired` returns `false` and they fall back to grey-world.
Any file whose active crop has no usable unclipped samples still
returns `None`.

**Tests.** `decode::ciff::tests` covers nested `0x300a -> 0x300b ->
0x102d` traversal, `FlashActivity` values (`0`, `1`, `2`, `u16::MAX`),
non-CIFF and empty inputs, self-referencing sub-heaps, truncated tags,
and wrong tag types. `color::tests::fallback_flash_gains_resolves_to_5500k`
verifies the 5500 K flash round-trip and missing-calibration `None`.
`decode::tests::the_samples_crws_decode` decoded all 24 real G3 and G5
CRW samples with finite, positive gains and confirmed `white_path`
agrees with `decode_path` on every file.
`decode::rawler_backend::tests::white_source_agrees_with_decode_source_without_as_shot_wb`
covers synthetic DNGs without `AsShotNeutral` (no flash, flash fired,
and piece-buffer fallback).
