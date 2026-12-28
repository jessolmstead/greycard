# Collection sets as a tree (2026-12-25)

COLLECTIONS listed every collection flat, its set's path muted before
its name. A Lightroom catalog import brings hundreds of nested sets that
way, cut off and repeated past reading (issue 688; the backlog's
"Collection sets that fold and unfold under COLLECTIONS", from
discussion 59). The pane now draws the sets as a tree. This is the first
step of the plan in discussion 862.

## A set is a path

Each collection and smart collection already has a `set`, a slash path
(`Clients/2026`) that a name typed with slashes fills. A set is that path
and nothing more: no file, no id, and no frames of its own. The tree is
worked out from the paths each time the pane is shown, so the collection
files do not change, an older build reads them as it did, and a name
typed with slashes in one shows up in its sets here. An empty set is kept
since [organize-collection-sets](organize-collection-sets.md).

A path is drawn at most 8 sets deep (`DEEPEST`), 96 px of indent, which
leaves a name some room. A collection deeper than that sits in the last
of them, and its file keeps the path whole. The limit is there because a
collection's file can come with somebody else's archive, up to 64 MB of
it, and every set a path names is a row to work out.

The paths are taken apart in `greycard_library::collection_sets`; the
tree and the totals are `Store::tree` and `Store::frames_in`, in
`greycard-ui`'s `collections::sets`.

## The pane

The rows take the Folders pane's shape: a triangle slot at each depth, so
names line up, and 12 px of indent a level. At each level the sets come
first by name, then the collections, then the smart ones. A click on a
set's row opens or shuts it, as its triangle does. Its menu and the drag
are in [organize-collection-sets](organize-collection-sets.md).

A collection whose name is also a set's (`Clients` beside `Clients/Acme`)
keeps a row of its own under the sets.

The window's flat `collections` model stays, since the filmstrip's source
menu reads it. The pane reads a second one, `collection-lines`, of
`CollectionLine` rows.

## Open sets

Which sets are open is a window preference, `collection_sets_open` in the
settings, written as a set opens or shuts. Every set starts shut, so a
big import opens on its top level. A collection made in a set, or renamed
into one, opens the sets it is in, so what was just done is in sight. A
set open inside a shut one stays open for when that one opens again.

## Totals

A set's row shows, muted at its right as a collection's count is, how
many frames the hand-filled collections inside it hold at any depth. A
frame counts once however many of them hold it, since the total answers
how many pictures are in there. Smart collections hold no frames of their
own and add nothing, and none shows no number. Only the sets drawn are
counted, in one pass over the collections each time the pane is shown.

The count is not kept between draws. The loop alone, optimized, on an M3
Max with 5,000 collections of 100 frames in 20 top-level sets, took 32 ms
with every set shut and 67 ms with every set open. In exchange, a library
that size draws 20 rows with its sets shut, not 5,000.
