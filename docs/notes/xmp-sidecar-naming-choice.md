# XMP sidecar naming choice

Issue #779 asked for a setting that chooses the name a new XMP sidecar
takes: the short `IMG_0001.xmp` (Lightroom, Bridge, FastRawViewer) or
the long `IMG_0001.CR3.xmp` (darktable, digiKam), where today greycard
decides automatically — short when no other picture shares the stem,
long when one does, so a raw and its JPEG never write over each other.

## The setting

`XmpNaming` in `greycard-edit`, beside `Placement`:

- **Auto** (default): today's behavior. Short name when the stem is
  bare, long name when another picture shares it.
- **ForceShort**: always `IMG_0001.xmp`, even beside a JPEG of the same
  stem. For a tool that reads only the short name. The tradeoff: a raw
  and its JPEG write to one file, so they cannot be rated separately.
- **ForceLong**: always `IMG_0001.CR3.xmp`, even when the stem is bare.
  For digiKam and darktable, which read only the long name.

A sidecar already on disk keeps its name whatever the setting says;
only a new sidecar's name changes. The setting lives in `Shared`
(`xmp_naming`), is persisted to `settings.json`, and is chosen on the
Settings sheet under Library → Sidecars.

## Implementation

The naming decision lives in `short_of()` in `greycard-edit-io`'s
`xmp.rs`. ForceShort and ForceLong skip the stem-sharers scan
entirely; Auto falls through to it as before.

The public save functions (`save`, `save_dated`, `save_merged`,
`stage_merged`, `write_path`) keep their existing signatures and
delegate to new `_with_naming` variants that take the setting. This
keeps every existing caller — including the test suite — unchanged;
only the call sites that have the setting in hand (the window's save
paths, the headless export, the library's export record) use the new
variants.

The setting is threaded through `Window`, `Plan` (headless),
`PendingSave` (move frames), `XmpAsk` (batch saves), `Write` (sync),
and `record_on_disk`/`record_export_on_disk` (library), matching how
`Placement` already flows.
