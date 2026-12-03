# §789. Metadata presets as built (2026-12-02)

The schema and storage format for the credit and for metadata presets.

**The credit, one group in the meta.** `Meta` gains `credit`: the
creator, the copyright, its status, the rights URL, and the creator's
work e-mail and website, left out of the file while empty. The group is
one field of §243's join (`Field::Credit`), stamped and joined as the
title is: a copyright changed on one machine and a city on the other
both survive, while two copyrights typed on two machines are one
choice, the later. The creator is a list, as `dc:creator` is a
sequence; the status is Unknown, Copyrighted or Public domain, as
Lightroom's is, and `xmpRights:Marked` says it (absent, True, False).
Where the frame was taken is the meta's location, four fields of their
own beside the title and the caption; a preset sets them as it sets the
title.

**A feature level, not a new schema.** The states are untouched, so the
state schema stays 10 and so does every file's read floor: an older
build still shows the picture. A file whose meta holds a credit is
written at the credit's feature level (`levels::CREDIT`), which is
`levels.rs`'s contract (§724) for a field an older build would drop on
write: a build that does not know the level reads the file and will not
write it ("Read-only: made with a newer greycard"), rather than writing
it back without the creator. No edit holds the level; the meta does
(`levels::meta_floor`), and a file's write floor is the higher of the
two. A file with no credit keeps the floor its states give it, so
nothing changes for a frame no preset has touched.

**XMP.** The credit is written to the XMP greycard keeps for other
programs and read from one, under `dc:creator` (a `rdf:Seq`),
`dc:rights` (an `rdf:Alt`, `x-default`), `xmpRights:Marked`,
`xmpRights:WebStatement` and `Iptc4xmpCore:CreatorContactInfo`
(`CiEmailWork`, `CiUrlWork`, as attributes or as a resource): the names
Lightroom and darktable write. Unlike the title, a credit property the
meta says nothing of is left as the file has it: a Lightroom copyright
this build never took in is not this build's to take out. One the
sidecar held when it was last read or saved, and holds no more, was
cleared here, and goes, so other programs see it gone and the next read
does not bring it back. A contact struct keeps the fields it holds
beyond the two greycard writes (an address, a phone) through a rewrite
of either.

**A preset is the fields it ticks.** `meta::Preset` holds each field as
an option, ticked when there; applying it writes the ticked ones and
leaves the rest. Its words are kept as typed ones are. Keywords are
added, or replace the frame's when the preset says so. A preset is a
JSON file, `.gcm`, in the configuration directory's `metadata presets`
folder, apart from the develop presets (`.gcp`); two names that come to
one file name are kept in two files. Applying one is a meta change
(`meta::Change::Preset`), the same path a rating key takes: every frame
chosen, one undo.
