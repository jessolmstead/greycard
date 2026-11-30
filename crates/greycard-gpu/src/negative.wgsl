// The negative conversion on the GPU: the per-pixel math of
// `greycard_core::develop::negative`, one kernel, in the reference's
// order, so that a Negative slider costs about what a sharpen move
// does and the viewport shows what the export will.
//
// The auto black and white points are not measured here: they are a
// histogram over the picture, which the CPU measures before the run
// (`greycard_core::develop::negative::resolve`), and the uniform
// carries the points in effect. The kernel is the pure per-pixel
// math: the density, the base subtracted, the balance and the
// exposure in density, and the map to positive linear light with the
// points. For black and white the channels are averaged in
// transmittance first, as the reference does. A stock curve, where
// the edit names one, applies after the map, in positive linear
// space, per channel: the uniform carries its 17-point grid, and
// the kernel interpolates it the same way the reference does.
// A Slide is never dispatched: the stage list has no stage for it.
//
// The kernel also counts what the reference counts: pixels with any
// channel at or below the pedestal floor, and how many channels
// those are, in two atomics read back after the run, so the stats
// are the GPU run's own. The counts are a function of the input
// alone, so they agree with the reference's to the count.
//
// The result agrees with the reference to rounding and not to the
// bit: `log` differs by device, and a device may fuse a multiply
// and an add. The tests hold the pictures to an f64 evaluation of
// the same model by a bound worked out from each pixel's own
// magnitudes, which the CPU's own f32 apply must also meet.

struct Params {
    // The picture's size.
    size: vec2<u32>,
    // The pedestal floor: transmittance at or below this reads as
    // the density ceiling.
    floor: f32,
    // The conversion exposure, in density.
    exposure: f32,
    // The film type: COLOR or BLACK_WHITE below. A Slide is never
    // dispatched.
    film_type: u32,
    pad: u32,
    // The base's density, `-log10(base)`, per channel.
    base_density: vec4<f32>,
    // The filtration, in density per channel.
    balance: vec4<f32>,
    // The black and white points, in density per channel.
    black: vec4<f32>,
    white: vec4<f32>,
    // Whether a stock curve rides along: 0 is the neutral
    // conversion, 1 applies the curve after the mapping.
    has_curve: u32,
    // Three scalar pads, not a vec3: a vec3 aligns to 16 and would
    // push the curve to 128, while three u32s end at 112, where the
    // Rust uniform puts it.
    pad_a: u32,
    pad_b: u32,
    pad_c: u32,
    // The stock curve's grid, 17 points a channel at inputs 0,
    // 1/16, ..., 1, packed five vec4s a channel: grid point `i`
    // of channel `c` is `curve[c * 5u + i / 4u][i % 4u]`. The last
    // vec4's tail is padding.
    curve: array<vec4<f32>, 15>,
}

const COLOR: u32 = 0u;
const BLACK_WHITE: u32 = 1u;

@group(0) @binding(0) var<uniform> p: Params;

// What the apply reads: the picture, a layer a channel.
@group(0) @binding(1) var pic: texture_2d_array<f32>;
// What it counts: [clipped pixels, floor channels].
@group(0) @binding(2) var<storage, read_write> counts: array<atomic<u32>, 2>;
// The apply's outputs: the viewport's half floats, or full floats.
@group(0) @binding(3) var out_half: texture_storage_2d<rgba16float, write>;
@group(0) @binding(4) var out_full: texture_storage_2d_array<r32float, write>;

// `log10`, from the natural log: `log10(x) = log(x) / log(10)`.
fn log10_(x: f32) -> f32 {
    return log(x) * 0.4342944819032518;
}

fn pixel(at: vec2<i32>) -> vec3<f32> {
    return vec3<f32>(
        textureLoad(pic, at, 0, 0).x,
        textureLoad(pic, at, 1, 0).x,
        textureLoad(pic, at, 2, 0).x,
    );
}

// One grid point of the stock curve: channel `c`, grid index `i`.
fn curve_at(c: u32, i: u32) -> f32 {
    return p.curve[c * 5u + i / 4u][i % 4u];
}

// The stock curve at `x` in channel `c`, linear between grid
// points, the same interpolation the reference does.
fn curve_sample(c: u32, x: f32) -> f32 {
    let scaled = clamp(x, 0.0, 1.0) * 16.0;
    let i = min(u32(scaled), 15u);
    let f = scaled - f32(i);
    return mix(curve_at(c, i), curve_at(c, i + 1u), f);
}

// The conversion of one pixel, in the reference's order, counting
// its floor channels as it goes.
fn converted(at: vec2<i32>) -> vec3<f32> {
    var t = pixel(at);
    if p.film_type == BLACK_WHITE {
        let mean = (t.x + t.y + t.z) / 3.0;
        t = vec3<f32>(mean);
    }
    var out = vec3<f32>(0.0);
    var floor_here = 0u;
    for (var c = 0; c < 3; c++) {
        let tc = t[c];
        if tc <= p.floor {
            floor_here += 1u;
        }
        let d = -log10_(max(tc, p.floor)) - p.base_density[c] + p.balance[c] + p.exposure;
        let range = max(p.white[c] - p.black[c], 0.001);
        out[c] = clamp((d - p.black[c]) / range, 0.0, 1.0);
        // The stock curve, after the mapping, as the reference
        // does it: it never re-opens a clamped value.
        if p.has_curve == 1u {
            out[c] = curve_sample(u32(c), out[c]);
        }
    }
    if floor_here > 0u {
        atomicAdd(&counts[0], 1u);
        atomicAdd(&counts[1], floor_here);
    }
    return out;
}

// Into the viewport's texture, the alpha zero: no mask to paint.
@compute @workgroup_size(16, 16, 1)
fn apply_half(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= p.size.x || gid.y >= p.size.y {
        return;
    }
    let at = vec2<i32>(gid.xy);
    textureStore(out_half, at, halves_nearest(vec4<f32>(converted(at), 0.0)));
}

// Into full floats for the sharpen or a read back, the three planes
// the upload has.
@compute @workgroup_size(16, 16, 1)
fn apply_full(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= p.size.x || gid.y >= p.size.y {
        return;
    }
    let at = vec2<i32>(gid.xy);
    let px = converted(at);
    textureStore(out_full, at, 0, vec4<f32>(px.x, 0.0, 0.0, 0.0));
    textureStore(out_full, at, 1, vec4<f32>(px.y, 0.0, 0.0, 0.0));
    textureStore(out_full, at, 2, vec4<f32>(px.z, 0.0, 0.0, 0.0));
}
