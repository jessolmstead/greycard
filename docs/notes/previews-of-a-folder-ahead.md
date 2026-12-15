# Previews of a folder made ahead

A local preview (§ on local previews, `previews.rs`) is made behind the
thumbnails: for the frames scrolled past in the grid or the strip, and
while culling for those within a long reach of the one shown. A shoot
on a NAS is only ready to cull offline, or quickly over a slow link,
after the user has scrolled through all of it while the share was
there. Asked for in issue N: make the previews of a whole folder at
once, before the drive goes away.

`Previews::make_folder` walks the folder (and its folders below, when
asked), in name order, skipping hidden files such as a Mac's `._`
files on a share, and makes each frame's preview with
`Previews::make_now`. That reads the file's head for its key, as a
thumbnail's lookup would, and reads the whole file only when no
preview is kept under that key, so a second run over the same folder
reads 64 KB a frame and makes nothing.

A frame is what the grid shows as one: a camera JPEG beside a raw of
the same name is left to the raw, unless the Settings keep them as
separate frames. Making its preview as well would double the cache a
paired shoot takes and add nothing the grid or the cull would show.

The preview alone does not fill the grid offline. A cell is drawn from
a thumbnail at one of the made sizes (`made::MADE`), and the cached
thumbnail job looks up that size and nothing else; a 2048 px preview
in the cache does not stand in for it. So `make_now` also keeps the
thumbnails at the made sizes, shrunk from the preview it has just made
rather than read from the share again. A frame whose preview is kept
but whose thumbnails are not, as after a run before this was added, or
after the thumbnails were evicted, has them made from the kept preview:
the share is not read beyond the head. The thumbnails go to their own
class in the cache, under the same key and recipe the pool would use,
so the pool finds them as its own. With the thumbnails' cap at 0 none
are made.

It does not go through the owed list or the thumbnails' pool:

- The pool's queue is the open view's cells, renumbered and reordered
  as the window scrolls; a folder that is not open has no cells.
- The owed list is cleared by every `set_roots`; a long run crossing
  it would lose its frames. `make_now` builds its key itself and only
  takes the file off the list once it makes the preview, so the pool
  does not make it a second time.

One file at a time, on a thread of its own: the share is read as a
copy would read it, and the pool and the develop keep their threads.
The run ends at once when the cache passes `ROOM` of the previews'
cap, the same rule the pool keeps, so a folder larger than the cap
does not evict the previews it has just made. A stop is read between
files. A file changed while it was made is not kept, as before.

Before it starts, a sheet can say what the run would take:
`Previews::estimate_folder` counts the frames, finds those whose
preview is kept already by the same key a making reads, and reckons
the rest. A preview is reckoned at the mean of those the cache holds,
once it holds 20, and at the 472 KB measured on the samples before
that (`TYPICAL_BYTES`). The room left is `ROOM` of the previews' cap
less what they hold, so the sheet can offer the number that will
really be made rather than a run that ends part way. It also counts
the frames whose preview is kept but whose thumbnails are owed, since
those a run still has work for. The thumbnails are left out of the
size: at the made sizes they are a few percent of a preview, and they
are held under the thumbnails' cap, not the previews'. It makes nothing,
and reads a frame's head and no more: on a share that is 64 KB a
frame, read once more by the making that follows. Taking the hash
from the library index instead would spare that read for an indexed
folder; it is left until the sheet shows it matters.

The user reaches it from the folder tree: a right-click on a folder's
row (a Mac's Control+click) opens a menu, the tree's first, with
Make local previews... (asked for in issue 639; issue 636 wants the
same menu for a new folder). The entry opens a sheet on the folder,
its switch for the folders below set as the tree's own and offered
only where there are any, and the count begins at once on a thread of
its own, its figures filling in as it goes; a change of the switch
stops it and counts again, and a count that lands after it was left
lands nowhere. The button can be pressed before the count ends: on a
slow share the count is a read of every head, and the run does not
need it. The run is a row on the jobs list, its own thread, its Stop
read between files; it says how far it has got a few times a second
and, at its end, what was made, what was kept already, and whether
the cache filled. One run at a time: a second yes while one runs says
so and starts nothing. Neither thread borrows the window's state; each
lands on the window's thread as the archive's copies do.

Not part of this: making the edit's pictures ahead, and keeping a
folder's previews from eviction. Both can follow if the first is used.
