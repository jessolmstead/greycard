# Known bad photosites on the command line

A small cluster of bad photosites can look like a star. The automatic
repair protects that detail (§229, §924). When the same sites are bad in
unrelated frames from one body, the photographer can name them explicitly
([discussion 1262](https://github.com/jessolmstead/greycard/discussions/1262)).

```sh
greycard develop --defect-map z5.json --dng frame.dng frame.NEF
greycard export --defect-map z5.json frame.NEF frame.png
```

An example with a placeholder body serial follows. Use the camera's
Model and EXIF BodySerialNumber as strings, keeping any leading zeros.

```json
{
  "model": "NIKON Z 5",
  "body_serial": "1234567",
  "raw_width": 6040,
  "raw_height": 4032,
  "pixels": [[1423, 3821], [1424, 3821], [1425, 3821], [1772, 2394]]
}
```

Each pair is `[x, y]`, counting from zero at the top left of the full RAW
mosaic before cropping or rotation. For example, a crop starting at
`[12, 8]` puts its pixel `[1411, 3813]` at `[1423, 3821]` in the map.
Sites outside the crop have no effect. A malformed map or a coordinate
outside the declared dimensions stops the command before it writes.

For each decoded frame the model, body serial and full dimensions must
all match. Missing or different identification, a linear RGB frame or an
already rendered picture leaves the map out with a warning. A match uses
the DNG bad-pixel repair (§513, §744), converting to row first in the
first opcode list. It runs before measurements even with automatic
repair off. The map shares one mask with a DNG's first OpcodeList1
bad-pixel list, but not with a constant-bad-pixel opcode, so a mapped
site may draw on a constant-bad neighbor. The map and its path stay out of settings and sidecars.
Overwrite if changed includes the map's contents in the export fingerprint
because it decides whether to render before the camera is identified.

The file lists sites to repair unconditionally on a matching mosaic.
Greycard learns no sites from an export. When making a map, check that
a candidate seen throughout a long exposure sequence also recurs in
short exposures from a separate session after the camera has cooled.
A [warm site](https://github.com/jessolmstead/greycard/discussions/1262#discussioncomment-20971417)
seen only in long exposures belongs outside a general-purpose map.
