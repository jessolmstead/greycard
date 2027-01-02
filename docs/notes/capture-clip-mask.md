# Widening the capture sharpen's clipping mask

Capture sharpening leaves a two-pixel margin around clipped pixels. The mask contains only zeros and ones. A square contains a zero exactly when one of its rows does. Reading the minimum along each row, then down each column, gives the same mask with shorter runs through adjacent memory.

The horizontal pass writes the same one-plane scratch space the square search needed. It finishes before the vertical pass reads it. Both passes stop at the image boundary. The reported fraction clipped is still measured before the margin is added.
