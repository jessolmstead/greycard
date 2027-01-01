# Reading Bayer colors in the CA correction

The CPU looks up the filter color of each tile site when it interpolates green, measures the color differences and applies the fitted shifts. The general lookup takes the row and column modulo the dimensions of the filter pattern.

These tiles always use a 2×2 Bayer pattern. The first tile starts eight pixels before the image and the next starts 112 pixels farther along, so the tile and image have the same phase. The low bit of each coordinate selects the row and column directly. A crop already has its pattern shifted to its new origin.

X-Trans measures votes on a temporary RGGB mosaic, so it also uses this lookup. Its own filter layout and the color-shift correction still use the general lookup.
