# Shipped presets within the sliders' ranges

A preset file is read as written, so it can hold a value no slider
sets. Four shipped presets did. The Bloom radius of Backlit Flare and
the Diffusion radius of Infrared Mono were past what the render takes,
so setting them to the slider's end changes no pixel.

The depth fades of Fog and Instant Flash were past the slider's 50,
and the render used them in full. Instant Flash's fade goes to 50.
Fog's fade of 85 has no close match in one shape, so it is now two
masks, Fog middle and Fog far, whose opacities together approximately
follow the old rise.

Fog also takes its author's later change, which greycard did not have
yet: the mask's curve goes from 50-86% to 31-60%, so thick fog is
clearly darker, as fog that blocks light is.

This changes the presets only. What the editor does with an
out-of-range value from a user's own file is issue 1347.
