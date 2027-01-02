# A held Detail slider draws reduced over half size

§934 developed in full wherever Fit shows the picture over half size, so
the drag went from about 14 ms a move to about 160 ms at 24 MP.

It is reached with a 24 MP raw, full screen at 1920 by 1080 points at 2x,
the filmstrip, the left panel, and the side strips hidden: `held slider:
k 1, developed in full; 6048x4032 at fit, zoom 0.509`. Side strips that
hide (#830) and Fill as a default view (#781) made it common. With the
strips always there and the right panel at its default width, that frame
was at most at 0.493 at Fit. The layouts' zooms are worked out, not
measured.

`held_factor` now gives two between half size and 1:1. Nothing changes at
half size and under, and from 1:1 on the develop is in full
(`HELD_IN_FULL_FROM`). The release and the exceptions are as in §934.

Two other ways were passed over. A factor between one and two would need
the viewport and the film to read more than whole factors, and it would
save least where the view is largest. With a cutoff at 0.75, portrait
frames at Fill and 6K screens would still lag.

A held move takes 10 to 15 ms, as in §934 (M3, Metal, 24 MP, the engine
alone). The finest contrast, held of released, falls from about 0.79 at
0.404 to about 0.61 at 0.95, averaged over the four sliders on one frame.
Nothing moves at the release.

Under a film the held print stays up until the whole one lands. Its grain
is weaker than the whole one's by 7% at 0.509 and 13% at 0.95.
