# The map crate and a still offline map (2026-12-30)

`greycard-map` renders frame positions as pins and clusters on an offline
map. It is the first part of the map module (#354), and no other crate
depends on it yet. It renders a fixed-size image offscreen and returns the
frame ids under a given point on that image. The interactive window map,
online tiles, and photo placement are left for later pull requests.

## Renderer

The map module must render MapLibre styles and vector tiles on the
window's existing wgpu device. Three Rust options were compared on
2026-11-26:

- `maplibre-rs` implemented its own renderer, pinned wgpu 22, and lacked
  text, labels, and symbols.
- `maplibre-native-rs` binds C++ MapLibre Native via cmake, which would
  add a C++ toolchain and a second graphics stack.
- `mln-rs` ports MapLibre Native's core to Rust on wgpu 30 (matching the
  workspace major version), supports labels, raster tiles, and clustered
  GeoJSON sources, and is licensed under BSD-2-Clause, with parts under
  ISC and Unicode-3.0.

## Pinning

Because `mln-rs` is at 0.0.x and breaks its API frequently, `greycard-map`
pins `=0.0.26` and keeps all `mln-rs` types private to this crate. Version
0.0.28 requires wgpu 31, so upgrading to it requires a newer Slint release
first.

## Features

Only the `webgpu` backend is enabled. The default `sqlite-cache` feature
is disabled because it requires a `rusqlite` version older than the
workspace's 0.41 (`>=0.39.0, <0.41`), and a build can link only one SQLite
library. The `memory-cache` feature is enabled instead.

## TLS on Windows

`mln-rs` enables `ureq`'s `native-tls-no-default` feature on Windows
(using SChannel), and no Cargo feature disables it. Because `cargo deny`
merges features across all target triples, its dependency graph includes
the Linux OpenSSL dependency of `native-tls`, even though Linux builds do
not compile OpenSSL. `deny.toml` now permits `native-tls` under `ureq` and
OpenSSL under `native-tls`, while banning them elsewhere. That allowance
applies to every crate that uses `ureq` on every platform, so the deny job
in CI also checks that no Linux or macOS build includes `native-tls`.

## Embedded base map and offline mode

The background, Natural Earth 1:110m land polygons (public domain, 85 KB
rounded to 0.01°), and a 10° graticule are compiled into the binary so
rendering works without network access. `Still` configures `mln-rs` with
an offline `NetworkStatus` instead of the default process-wide monitor,
and it draws only the built-in style, which contains no URLs. Because tile
requests reveal where photos were taken, online tile loading is deferred
until a later change adds explicit user consent.

## Pins and clusters

Frames are stored in a clustered GeoJSON source. Cluster discs display
their point count and use the selected color when any member frame is
selected. Hit testing returns either a single frame id or all frame ids in
a cluster from the last rendered image. Because cluster ids repeat across
pin updates, cluster membership is queried from the renderer rather than
from the map's source, which may already hold newer pins.

## Positions

Each pin stores a `greycard_core::exif::Position`, which is the same type
already used for positions in sidecars.

## Dependency cost

`Cargo.lock` gains 96 external crates, of which a build of `greycard-map`
compiles 44 on macOS, 61 on Linux, and 63 on Windows. Neither `greycard-ui`
nor `greycard-cli` depends on `greycard-map`, so the macOS and Linux
programs keep the same dependencies. On Windows, four packages,
`winapi-util` among them, move from older `windows-sys` versions to the 0.61
that both programs already include, and 0.48 is no longer compiled in.

## `serde_json` key order

`mln-rs` enables the `preserve_order` feature of `serde_json`, which keeps
JSON object keys in insertion order instead of sorting them. Because Cargo
unifies features across workspace builds, every crate in a workspace build
has `preserve_order` enabled, and `greycard-ui` will have it enabled once
it depends on `greycard-map`. State id hashing already sorted keys
explicitly (§724), but two files relied on `serde_json` to sort their keys:
the sidecar's states (`written_value` in `greycard-edit`) and `roots.json`
(`Roots::save` in `greycard-library`). Both now call `sort_all_objects`, so
their bytes are the same with the feature on or off.

## Tests

Integration tests render on a GPU device to verify pin color and hit
testing, land and sea placement at known coordinates, cluster membership
and selected color, and hit tests before a redraw. A unit test checks that
a style with a remote host fails to render. Tests that need a device are
skipped when there is none, except when `GREYCARD_REQUIRE_GPU` is set (as
in Linux CI), where a missing device fails them.
