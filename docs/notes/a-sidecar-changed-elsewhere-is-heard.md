# A sidecar or XMP changed elsewhere is heard while its folder is open

*2026-12-31*

When another program changed a frame's XMP, or another editor saved its
`.gcd`, nothing in an open folder showed it until the next rescan. The
watcher dropped every `.gcd` and `.xmp` event, because our own saves
write those files all the time (issue 1223).

Each `.gcd`, short XMP (`IMG.xmp`) or long XMP (`IMG.CR3.xmp`) under a
root, beside its frame or in `.greycard`, is now its own kind of change.
It waits out the same settle as any other change. The indexer finds the
frames it belongs to by one query on the folder's rows and reads only
those frames, as a save's own read does. A short XMP may belong to a raw
and a JPEG, and both are read. No folder is listed, so a folder of tens
of thousands of frames costs one frame's read. Two cases fold into a
pass over the whole folder instead: a batch that already holds a pass
over that folder or a tree above it, and a batch with more than 64
sidecars of one folder, such as a whole shoot's XMPs rewritten. One
listing with its rows written in batches is cheaper there than one read
and one write a frame.

Our own saves are not heard as outside changes. A save writes its row
with the new sidecar's hash before the watcher's event settles, so the
read finds the row current, and a read that changed no row says nothing
to the window: no list read again, no recount. If the event comes first,
the window compares what it reads with what it holds. They are the same,
so nothing is taken.

That first order hides one case. A slider's save writes the `.gcd` and
leaves the XMP alone. If another program rated the frame in between, the
save's row takes in that XMP before the watcher's event settles, and the
event then finds the row current. So a save's own row also names the
sidecars it found changed, as a pass does, and the window reads those
frames again. For our own save that read finds what the window holds and
takes nothing. The cost is one sidecar read off the window's thread per
save, and one comparison of it with the window's on the window's thread;
the log says it at debug.

A row whose sidecar hash moved is reported in the pass's
`sidecars_changed`, the same for a folder pass, a tree pass, the
window's own pass over the open folder, or a share's poll. A pass
stopped for a save and taken up again finds those rows current, so it
names them when it stops. A frame that stands in from its row (§207)
shows the new rating through the existing refresh of the list. A frame
read whole is read again off the window's thread and taken, as a
Lightroom write's frames are. The window finds those frames by one map
of the list's paths, never a scan of the list per frame, so a rewrite of
thousands of sidecars costs the window one pass over the list.

The open frame is opened again only when what it shows moved: the edit
of the version on screen, or its turn. A rating or a label from another
program goes into its marks, and the picture, the zoom, and the mask or
tool in hand stay as they are. Only its history's rows are shown again.

A frame whose edit waits to be saved is never read over: its save is out
or failed, its XMP is owed, a move or delete holds it, or it follows an
archive's copy. On the open frame, work in hand waits too: a slider's
save still to come, a mouse button or a touch held anywhere in the
window (a mask or repair stroke, a shape's or a patch's handle, or a
crop drag, none of which starts the save until it is let go), or a
learned shape placed while its model downloads, which holds the save.
The read is asked again as it lands, since a stroke may begin while it
is out. The frame is marked changed on disk and the log says so. Its
save then takes in what the other program wrote: field by field for the
XMP (§1038), joined or kept beside for another editor's `.gcd` (§233).
Once nothing waits, the frame is read again: after the save's row is in,
after the next background pass, or after the last button or touch is let
go or the window loses the focus. If both sides changed one field, ours
stands, as §1038 has it. There is no offer to load the other program's
version instead; that waits on a decision. A `.gcd` the window read or
wrote that is deleted, or that no longer reads, is not taken as an empty
edit: the window keeps its own, and its next save writes it back. Under
`--no-sidecars` the window holds edits only in memory, so nothing on
disk is read over them.

A network share is not watched on macOS and Linux. Its timer poll's tree
pass reads every sidecar's hash already, and now names the changed ones,
so an open frame on a share follows at the next poll (ten minutes by
default, the poll setting). Where a root is watched folder by folder
(Linux, after its recursive watch failed), the hidden `.greycard`
folders get no watch: a `.gcd` saved there is caught at the next pass,
and an XMP beside the frame is heard as before. Nothing here was tried
by hand or on Windows when it landed.
