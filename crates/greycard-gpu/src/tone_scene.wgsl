// The tone sliders on the scene a film is about to print, as
// `finish::SceneTone` in `greycard-render` puts them on with no mask: the
// scene at the exposure the film shows it at, shaped by its own regions
// (`tone.wgsl`), and back. A thread a pixel.

struct Params {
    // The picture's size and the first row of this band.
    size: vec2<u32>,
    y0: u32,
    // Whether there is a guide plane to read.
    has_guide: u32,
    // The frame's median and top, in scene stops over mid grey.
    range: vec2<f32>,
    // The stops the film shows the scene at, and a merge's headroom among
    // them.
    exposure: f32,
    headroom: f32,
    // The display white the Whites aim at, in stops over mid grey.
    white: f32,
    // The guide's pixels to one of the picture's each way, and how many of
    // its own pixels the plane covers across.
    factor_x: f32,
    factor_y: f32,
    cover: f32,
    contrast: f32,
    highlights: f32,
    midtones: f32,
    shadows: f32,
    whites: f32,
    blacks: f32,
    pad0: f32,
    pad1: f32,
}

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var src: texture_2d_array<f32>;
@group(0) @binding(2) var guide: texture_2d<f32>;
@group(0) @binding(3) var dst: texture_storage_2d_array<r32float, write>;

// The most of its luminance's gain a channel under zero takes.
const UNDER_BLACK_GAIN: f32 = 16.0;

// `shaped` with what `c` has under zero put back at the gain the pixel's
// luminance took, as `under_black` in `finish.rs`.
fn under_black(c: vec3<f32>, shaped: vec3<f32>) -> vec3<f32> {
    if (all(c >= vec3<f32>(0.0))) {
        return shaped;
    }
    let before = dot(LUMA, max(c, vec3<f32>(0.0)));
    var gain = 1.0;
    if (before > 1e-9) {
        gain = min(dot(LUMA, shaped) / before, UNDER_BLACK_GAIN);
    }
    return shaped + min(c, vec3<f32>(0.0)) * gain;
}

@compute @workgroup_size(16, 16)
fn tone_scene(@builtin(global_invocation_id) id: vec3<u32>) {
    let at = vec2<u32>(id.x, id.y + p.y0);
    if (at.x >= p.size.x || at.y >= p.size.y) {
        return;
    }
    let px = vec3<f32>(
        textureLoad(src, at, 0, 0).x,
        textureLoad(src, at, 1, 0).x,
        textureLoad(src, at, 2, 0).x,
    );
    let sliders = ToneSliders(
        max(p.contrast, MIN_CONTRAST),
        p.highlights,
        p.midtones,
        p.shadows,
        p.whites,
        p.blacks,
    );
    var g = 0.0;
    if (p.has_guide != 0u) {
        let pos = (vec2<f32>(at) + vec2<f32>(0.5)) * vec2<f32>(p.factor_x, p.factor_y);
        g = sliders.contrast * (guide_at(guide, p.cover, pos, px) + p.exposure);
    }
    let gain = exp2(p.exposure);
    let span = highlights_span(p.range, p.exposure, p.contrast);
    let kept = kept_of(p.range, p.exposure, p.contrast, p.headroom, p.white);
    let shown = px * gain;
    let shaped = shape(shown, sliders, g, p.has_guide != 0u, span, kept, whites_pivot(span), p.white);
    let c = under_black(shown, shaped) / gain;
    textureStore(dst, at, 0, vec4<f32>(c.r, 0.0, 0.0, 1.0));
    textureStore(dst, at, 1, vec4<f32>(c.g, 0.0, 0.0, 1.0));
    textureStore(dst, at, 2, vec4<f32>(c.b, 0.0, 0.0, 1.0));
}
