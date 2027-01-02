# Ratings written into JPEGs and TIFFs (2026-12-23)

Issue 768: a photo library that ignores sidecars never sees a rating
given here to a JPEG, since it reads the XMP inside the file and nothing
beside it. An export already carries its stars and label inside; what was
missing is a later change to a file in the library.

## What it does

**Write ratings into JPEGs and TIFFs**, in Settings under Library, off
by default because it rewrites picture files. With it on, a save that
changes a JPEG's or a TIFF's stars or label puts both into the XMP packet
in the file. The sidecar is written first and stays the truth; the
`.xmp` beside the frame is its own setting and goes as before.

Only a change made here writes. A save of anything else leaves the file
alone even where the two disagree, or a title typed on a frame would take
out the stars another program gave the file since. For the same reason
turning the setting on writes nothing by itself.

Stars and label alone go in. In another program's packet nothing else
changes by a byte: `write_had` in `xmp.rs`, which already splices the
sidecar's packet, takes the list of properties it may touch. A pick or a
reject is not written, though the `.xmp` spells a reject as -1: rejecting
a folder of JPEGs would otherwise rewrite each on its way to the trash.

## The file

`greycard_core::embed` says where the packet is and gives the file as a
few edits over its own bytes, which are copied as they are; the picture
is never decoded.

- **JPEG.** The XMP segment is replaced, or one added after the JFIF and
  EXIF segments. An MPF table, which finds a file's other pictures,
  counts from its own place, so it stays right with the packet before it.
  With the packet after it, a change of length is refused.
- **TIFF.** Over the old packet where it fits; else at the end of the
  file, with IFD0's entry pointed at it, or a copy of IFD0 with an entry
  added. Nothing in the file is moved, so no offset goes wrong.
- 2 KB of room is left after the packet, so the next rating keeps every
  length.
- EXIF's `Rating` and `RatingPercent`, which Windows writes, are brought
  to the stars where the file has them, and never added.

A BigTIFF, a packet that does not parse or is not UTF-8, and a file whose
segments or directory do not add up are left alone, with a line in the
log.

The new file is written and synced under a temporary name, read back for
the rating, and renamed over the old one, only while the old one has the
size and time it was read with. A link stays a link, the permissions
stay, and a read-only file is refused.

It is a new file, so what the old one carried beside its bytes is put on
it before it takes the name: the extended attributes on a Mac and Linux
(the Finder's tags and comments, Linux's access lists), and the creation
date on a Mac and Windows, whose systems let one be set. An attribute the
volume refuses is left out with a line in the log, as the system's own
are refused as a rule. A Mac's and Windows' access lists and Windows'
alternate data streams are not carried, which the guide says.

## The hash

A file's content hash is of its first 64 KB and its size, so a rewritten
file has a new one. Collections and stacks follow it already, through the
indexer's word that a file was rewritten in place. Two things do not:

- **An archive's copy** is paired by the hash. A file with a copy is left
  alone in this version (as answered in the issue): the archive's picture
  is never written over, and writing one side alone would part them. It
  has a copy when any file of its bytes is under an archive, or when
  something stands where its folder backs up to. When the index cannot
  say, it is taken to have one. While a backup runs, every file waits
  until it is done.
- **An export's record** knows its file by its bytes. An export rated
  this way is asked about before it is written over, which is the safe
  side.

## The thread

The writes go one at a time on a thread of their own (`embed.rs` in the
editor), behind the sidecars' own writer, since a TIFF may be some
hundreds of MB. A frame rated again before its turn is written once.

A move, a delete, and Move rejects take their own frames out of the queue
and let the rest go on (`hold`). One being written is told to stop, which
the copy hears at every megabyte, and is waited for 2 s at the most; past
that it still never takes the file's name, since it asks again right
before the rename. What was taken out is held while the frame is in hand,
follows it to its new path, and is sent off once the move lands. A frame
and the files beside it under its name count as one, as a move takes the
camera's JPEG with its raw. A deleted frame is owed nothing: its rating is
in the sidecar that went with it.

A backup waits for the thread while it moves. After 2 s of nothing the
one being written is stopped, and it and those not begun are held until
the copy is done, or until its sheet is closed. By then a file the backup
took has a copy on the archive, and is left alone as any other such file.
The quit gives up after 5 s of nothing, which leaves the old file whole
and the rating in the sidecar.

## Left open

- A write that fails, or a file left alone, is said in the log only.
- A camera's maker note may point at a larger preview after the picture's
  end by an offset of its own. The first write into such a JPEG moves
  that preview, and the pointer is not mended. The guide says so.
- `MicrosoftPhoto:Rating` in the packet and a hard link's other names are
  not followed.
- A frame with no capture time in its EXIF sorts by its file's time,
  which the write moves.
- An exported JPEG rated in greycard is no longer the bytes its export
  recorded, so the next export under Overwrite if changed takes it for
  another's file and does not write over it unasked: the Export menu
  asks, and the queue and the command line write beside it.
- The camera's JPEG that goes with a raw as one frame is not written.
- Keywords, title, and caption are not written into the file.
- The change could go into the archive's copy too, which would keep the
  two paired.
