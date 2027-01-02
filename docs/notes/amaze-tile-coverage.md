# The pixels AMaZE writes

On the CPU, a tile starts 16 pixels before its interior, and the interiors advance by 128 pixels. Each interior starts where the previous one ends. The last one clips to the remaining width and height. The output therefore needs no bilinear image underneath it. Images too small for a tile still use bilinear throughout, and the three-pixel border is still filled last.

The pattern has already been checked as 2×2 Bayer. Both the margin and the step are even, so each tile can read the four colors directly in the phase of the cropped image.
