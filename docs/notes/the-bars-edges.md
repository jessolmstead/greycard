# The bars' edges

The top bar could be put away by F5, by Tab with the rest of the
chrome, and from the View menu, but nothing on the bar itself said so.
Every other part of the chrome can be shut where it is: the left panel
from its head's Hide panel, the filmstrip from the button at the end of
its bar. The top bar was the one part with no such control.

Its control is now the bar's own bottom: a 6 px band along the edge,
under the buttons so their clicks stay theirs, drawn last to be reached
first but below them. A click puts the bar away by the same path F5
walks (`top-hidden` and `bars-by-hand`), so the top edge's handle brings
it back, Tab's memory is not made stale by the hand, and the saved
layout keeps what the user did. On hover the 1 px line of the edge
brightens and the tip says Hide top bar.

The same band is on the tool strip's edge that faces the panels, with
the same walk (F9's), and the same tip, Hide tools.

## The edge's handle peeks the bar

The handles the hiding left behind were click-only. Now the pointer's
hover over them draws the bar *over* the content, without moving the
layout (`top-peek` and `tools-peek`), and it goes back a moment after
the pointer leaves — long enough to cross from the handle into the bar,
where the bar's own band holds it there. A click on the handle shows
the bar in place. The lightbox has no handles and never peeks, and a
sheet keeps the peeks and their keys away.

The hold that keeps the peek does not arm it: only an edge's handle
may, because a bar hidden under the pointer's own hand would make its
handle see the pointer, and the bar would come back as soon as it was
hidden. A guard of a moment (`peek-guard`, cleared by the pointer's
next move) stands between the two.

## What it leaves

The 48 px strip and the button `panel-top-close` are gone; the icon with
them. The words the window says are Hide top bar and Hide tools, and
the keys sheet's F9 line reads Toggle the tool strip. Nothing else
changes: no new setting, no new key, and the bars' saved state is the
one F5 and F9 already wrote.
