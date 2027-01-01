# Facial parts, a face at a time (2026-12-28)

On a photo of ten people, Facial skin of everyone took in the eyes,
brows, lips, and teeth of most of them and missed a face that Face
found. The phrase is asked once, of the preview squashed to the model's
1008 pixels, where a face in a group is a few dozen pixels. Someone who
wants to soften skin and keep eyes sharp cannot use that mask.

**One way.** Facial skin, Eyebrows, and Eyes from the People menu ask by
a new route, `face`. A choice between it and the whole picture was built
first and taken out again: a switch would ask everyone to find out which
is better on their picture, and where the closer look falls short, that
is to be mended rather than offered. Iris, Lips, and Teeth have their own
crops already. Every other part is found on the whole picture as before.

**Older masks.** A shape, preset, or sidecar with one of the three on the
route `whole` keeps it, and so its mask, to the pixel: an edit someone
finished does not change under them. Nothing in the window tells the two
apart; adding the shape again gives the new one.

**The face route.** Every face is found on the preview, as the eye and
mouth routes do. Each one's 1.3 × crop is encoded at the model's square,
and the phrase is asked there. Where that square has no room for the
face and its margin, as on a tight headshot, the crop is the whole
picture: nothing is drawn outside a crop, so a smaller one would end
the mask in a straight line across the forehead. The mask is refined at
the crop's own pixels, and at 2048 on the long side where it is larger:
the raster is 2048 wide, and the filter over a whole picture of 45 MP
would hold some 2.5 GB. A face the phrase finds nothing in adds nothing.
A picture of ten faces costs ten more encodings.

**No face at all.** Seen from behind or in a hard profile, the model can
find no face, and the route would have nothing to look at. The phrase is
then asked of the whole picture, as on the route `whole`, features in the
skin and all, and the log line says so. A picture with any face found is
not touched by this: a face the model misses in a group stays left out.
This is for a mask of everyone: a picked person is matched by a face, so
on a picture with none found the mask is empty.

**What was found is kept.** An encoding is about 117 MB, so six crops are
kept at most, and on ten faces a second part would encode them all
again. What a later part needs of a crop is far less: the instances over
the cut united, and the best one's box, about 330 KB. Those are kept by
crop and phrase, with the faces' boxes, for as long as the picture's
encodings are and no longer (`Encodings::answers`), and at most 64 of
them, 21 MB: four phrases for the sixteen faces the decoder can return.
They are the very values the routes went on from, so a mask is the same
to the bit with them or without. On ten faces, encodings and questions:

| Asked, in order | Without | With |
|---|---|---|
| Facial skin | 11, 41 | 11, 41 |
| then Eyes | 10, 11 | 0, 0 |
| then Eyebrows | 10, 11 | 0, 0 |
| then Teeth | 20, 21 | 10, 10 |

Facial skin after Eyes still encodes the ten again, and asks thirty
questions rather than forty-one. On a tight headshot, where the face
route takes the whole picture, Iris, Lips, and Teeth keep the square they
always had, so they look for the eyes or the mouth once more there. The
log has a line a mask: the phrase, the faces, the crops read, the
questions asked, and the seconds.

**The features out of the skin.** For Facial skin the same encoding is
asked for `eyes`, `eyebrows`, and `mouth`, all in the shipped phrase
table, and their cells are cleared from the skin, grown by four cells.
That is about a fiftieth of the face's width, room for lashes and the
lips' edge. It is more on a face under about 200 pixels, whose crop is
the least one, 256 pixels (an eighteenth on a face 80 pixels high). In a
crop of the whole picture it goes by the picture's shape: about a
thirty-fifth across a face filling a 3:2 picture on its side, and less
on an upright one. The refine spreads an edge over four and a half cells, so
under a hundredth of the skin comes back at the feature's own edge.
They are cut before the refine and as whole cells, not multiplied by
one minus their soft masks: two soft edges multiplied would leave a rim
that is neither skin nor eye.

**A neighbor in the crop.** A crop can hold the edge of the next face,
or all of a much smaller one, more coarsely than that face's own crop
does. Pieces are drawn by their maximum, so skin over the neighbor's
eyes would win over the hole in the neighbor's own piece. Each piece is
therefore kept to its own face. A pixel belongs to the face it is
nearest to, measured in that face's own widths and heights. Past the
line between two faces a piece fades out over a tenth of the distance,
so two faces cheek to cheek meet at full and leave no dark seam. Where
two faces overlap in the picture, the line can run through the one
behind, so a person picked can lose or gain a strip of cheek there.

**Skin past the crop.** The crop ends a line on the neck too, where
Facial skin takes it in. So a mask that reaches a side of its crop, over
a tenth anywhere along it, is brought smoothly to nothing between the
face's box and that side. A side it doesn't reach stays to the bit, as
does everything in the box: fading every side took 5 to 7 % of the mask
from ears and cheeks. A side at the picture's own edge never fades. The
threshold is low because the model is often unsure of a neck: on the 56
faces of our test photos the mask ran at 0.35 to 0.6 into the crop's
bottom on most, a plain line under any slider. 37 of them change, and
the most left at a side is 0.09. It is asked after a neighbor's skin is
taken out, so a neighbor at a side starts no fade. Leaving the neck out
altogether needs a phrase the table doesn't have.

**The file.** A build before this keeps a part on the route `face` as it
came but makes nothing of it, which shows another picture, so an edit
with one holds a feature level of its own, 50, and an earlier build opens
the file read-only (§724). A part on `whole` holds none. 43, 44, and 48
are on the levels' list of those promised until they land: 43 is left to
the fine edges of pull request 1146, and 48 to pull request 1170. The
rasters and pictures of the face route have a version of their own beside
the parts', so a mask on the whole picture is not made again.

Not measured: how close the masks come to ones drawn by hand, and the
time of a face on a GPU. The photos above were run outside the app; the
tests here use a stand-in for the model that finds by color.
