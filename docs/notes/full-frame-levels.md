# Keep the levels buffer for a full sensor crop

Preparation normalizes the whole sensor so that black and white
patterns stay in sensor coordinates. When the decoder selects that
whole rectangle, copying its rows into another vector costs four bytes
per sample at the point where both vectors are live. For a 24 MP
mosaic that is about 92 MiB.

Move the normalized vector into the next step for both an absent crop
and an explicit full rectangle. A smaller rectangle still takes a
compact copy, and the full buffer goes away before NaN repair. The
repair, DNG opcodes, and filter pattern still use the same rectangle.
