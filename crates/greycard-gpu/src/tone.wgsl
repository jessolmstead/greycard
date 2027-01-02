// The tone sliders' shape of the scene and the regions they read, as
// `shape` and `Guide::at` in `greycard-render`'s `finish.rs` have them, by
// the same arithmetic. In one place for the two shaders that put them on:
// the viewport's, before a display curve, and the scene's a film is about
// to print (`tone_scene.wgsl`). Nothing here reads a binding: each shader
// hands over its own.

const MID_GREY: f32 = 0.18;
// The least the summed contrast may come to, as `MIN_CONTRAST` in
// `finish.rs`.
const MIN_CONTRAST: f32 = 0.05;
// Luminance weights of the working space, Rec.2020.
const LUMA: vec3<f32> = vec3<f32>(0.2627, 0.6780, 0.0593);

// The six sliders, a picture's with its masks' by their weights; the
// contrast no less than `MIN_CONTRAST`.
struct ToneSliders {
    contrast: f32,
    highlights: f32,
    midtones: f32,
    shadows: f32,
    whites: f32,
    blacks: f32,
}

// Where the guide's log luminance is held, in stops under mid grey, as
// `GUIDE_FLOOR` in `finish.rs`.
const GUIDE_FLOOR: f32 = -12.0;

// The guide at a source position for the source pixel `px`, as
// `Guide::at` in `finish.rs`: over the three by three cells about it,
// weighted by a quadratic B-spline, the least-squares line from the
// cells' own values (y) to the plane's (x), read at the pixel's own, its
// slope held to 0..1, so a pixel by an edge reads its own side of it.
// The line's regularizer is the cells' (z), more in fine structure.
// By texel in f32, the edges clamped, not through a sampler, whose
// filtered read comes back at about half precision.
//
// `plane` holds the region, the cell, and the line's regularizer a texel,
// and covers `cover` source pixels across.
fn guide_at(plane: texture_2d<f32>, cover: f32, pos: vec2<f32>, px: vec3<f32>) -> f32 {
    let own = max(log2(max(dot(LUMA, px), 1e-6) / MID_GREY), GUIDE_FLOOR);
    let size = vec2<i32>(textureDimensions(plane));
    let at = pos / (cover / f32(size.x));
    let lo = floor(at);
    let f = at - lo - vec2<f32>(0.5);
    let below = 0.5 * (vec2<f32>(0.5) - f) * (vec2<f32>(0.5) - f);
    let mid = vec2<f32>(0.75) - f * f;
    let above = 0.5 * (vec2<f32>(0.5) + f) * (vec2<f32>(0.5) + f);
    let wx = vec3<f32>(below.x, mid.x, above.x);
    let wy = vec3<f32>(below.y, mid.y, above.y);
    let last = size - vec2<i32>(1);
    let about = textureLoad(plane, clamp(vec2<i32>(lo), vec2<i32>(0), last), 0).g;
    var m = vec2<f32>(0.0);
    var cc = 0.0;
    var cg = 0.0;
    var hold = 0.0;
    for (var j = 0; j < 3; j = j + 1) {
        for (var i = 0; i < 3; i = i + 1) {
            let k = clamp(vec2<i32>(lo) + vec2<i32>(i - 1, j - 1), vec2<i32>(0), last);
            let t = textureLoad(plane, k, 0);
            let v = t.rg - vec2<f32>(about);
            let w = wx[i] * wy[j];
            m = m + w * v;
            cc = cc + w * v.y * v.y;
            cg = cg + w * v.y * v.x;
            hold = hold + w * t.b;
        }
    }
    let slope = clamp((cg - m.y * m.x) / (max(cc - m.y * m.y, 0.0) + hold), 0.0, 1.0);
    return about + m.x + slope * (own - about - m.y);
}

// Where shadows acts, in stops over mid grey, as `finish.rs` has it.
const SHADOWS_RAMP: vec2<f32> = vec2<f32>(-3.5, 0.0);
// Where highlights acts, by the frame's own range, as `finish.rs` has
// it: the least and most span, the rise and the ease as shares of the
// span, how much of the peak eases off, and the peak.
const HIGHLIGHTS_SPAN: vec2<f32> = vec2<f32>(1.6, 3.5);
const HIGHLIGHTS_RISE: vec2<f32> = vec2<f32>(-0.3, 0.75);
const HIGHLIGHTS_EASE: vec2<f32> = vec2<f32>(0.75, 1.2);
const HIGHLIGHTS_EASE_DEPTH: f32 = 0.5;
const HIGHLIGHTS_PEAK: f32 = 0.42;
// Where midtones acts, by the frame's own range, as `finish.rs` has
// it: its peak, how far under the span's foot it is full, how far it
// reaches either way from there, and what the summed slider is held to.
const MIDTONES_PEAK: f32 = 0.4375;
const MIDTONES_UNDER_FOOT: f32 = 0.5;
const MIDTONES_REACH: f32 = 1.75;
const MIDTONES_LIMIT: f32 = 2.0;
// What the summed shadows and highlights are held to, as `finish.rs`
// has it: the sliders' own limit, as the midtones is.
const SHADOWS_LIMIT: f32 = 2.0;
const HIGHLIGHTS_LIMIT: f32 = 2.0;

// The foot of the highlights ramp's span and the span, in stops over
// mid grey as `shape` reads a region, as `highlights_span` in
// `finish.rs`: hung from the frame's top, its width the frame's
// median to top held to `HIGHLIGHTS_SPAN`.
fn highlights_span(range: vec2<f32>, exposure: f32, contrast: f32) -> vec2<f32> {
    let k = max(contrast, MIN_CONTRAST);
    let top = k * (range.y + exposure);
    let median = k * (range.x + exposure);
    let width = clamp(top - median, HIGHLIGHTS_SPAN.x, HIGHLIGHTS_SPAN.y);
    return vec2<f32>(top - width, width);
}

// The highlights' share by where a region sits in the span, as
// `highlights_weight` in `finish.rs`.
fn highlights_weight(g: f32, span: vec2<f32>) -> f32 {
    let u = (g - span.x) / span.y;
    return HIGHLIGHTS_PEAK * smoothstep(HIGHLIGHTS_RISE.x, HIGHLIGHTS_RISE.y, u)
        * (1.0 - HIGHLIGHTS_EASE_DEPTH * smoothstep(HIGHLIGHTS_EASE.x, HIGHLIGHTS_EASE.y, u));
}
// The midtones' share by where a region sits in the span, as
// `midtones_weight` in `finish.rs`: a bell full `MIDTONES_UNDER_FOOT`
// under the span's foot, nothing `MIDTONES_REACH` either way from there.
fn midtones_weight(g: f32, span: vec2<f32>) -> f32 {
    let d = g - (span.x - MIDTONES_UNDER_FOOT);
    return MIDTONES_PEAK * (1.0 - smoothstep(0.0, 1.0, abs(d) / MIDTONES_REACH));
}
// A merge's kept range as the highlights' negative travel pulls it,
// as `Kept` in `finish.rs`: the frame's median and top at the
// picture's exposure and contrast, the pull's knee (the span's least
// under the display white, `white` stops over mid grey), and what the
// full travel takes off the top.
// No excess: no pull. The constants and the pull are greycard-edit's
// `kept`, which the finish and Auto share.
const HIGHLIGHTS_TRAVEL: f32 = 2.0;
const KEPT_KNEE: f32 = 0.5;

fn kept_of(range: vec2<f32>, exposure: f32, contrast: f32, headroom: f32, white: f32) -> vec4<f32> {
    if (headroom <= 0.0) {
        return vec4<f32>(0.0);
    }
    let k = max(contrast, MIN_CONTRAST);
    let top = k * (range.y + exposure);
    let median = k * (range.x + exposure);
    let excess = min(top - white, k * headroom);
    if (excess <= 0.0) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(median, top, white - HIGHLIGHTS_SPAN.x, excess);
}

// The pull's soft knee, as `Kept::pull`.
fn kept_ramp(u: f32) -> f32 {
    return u - KEPT_KNEE * (1.0 - exp(-u / KEPT_KNEE));
}

// A region reading `g` with `share` of the pull on it.
fn kept_pull(kept: vec4<f32>, g: f32, share: f32) -> f32 {
    let u = g - kept.z;
    if (u <= 0.0) {
        return g;
    }
    return g - share * kept.w * kept_ramp(u) / kept_ramp(kept.y - kept.z);
}

// How far the blended whites may go either way, as `WHITES_RANGE` in
// `finish.rs`: the exponent has a pole at display white and the sliders
// of a picture and its masks add, so the value arriving here is not
// the slider's ±2.
const WHITES_RANGE: vec2<f32> = vec2<f32>(-3.5, 2.0);
// How far short of the pole the whites is held, as `WHITES_POLE_GAP` in
// `finish.rs`: a profile curve's white can be under the slider's top.
const WHITES_POLE_GAP: f32 = 0.47;
// Where the white point pivots: the foot of the frame's span held to
// this, as `WHITES_PIVOT` in `finish.rs`.
const WHITES_PIVOT: vec2<f32> = vec2<f32>(-2.5, 0.0);

fn whites_pivot(span: vec2<f32>) -> f32 {
    return clamp(span.x, WHITES_PIVOT.x, WHITES_PIVOT.y);
}

// The whites control, as `white_point` in `finish.rs`: a power about
// the pivot (the foot of the frame's span, held; `whites_pivot`) on the luminance
// over it, its exponent eased in over the
// first stop, that brings a luminance `whites` stops under display white
// (the shoulder's, `white`, where the raw clips) to display
// white; nothing at or under the pivot. A gain on all three
// channels, so hue holds.
fn white_point(c: vec3<f32>, whites: f32, pivot: f32, white: f32) -> vec3<f32> {
    let y = dot(LUMA, c);
    let u = log2(max(y, 1e-12) / MID_GREY) - pivot;
    if (whites == 0.0 || u <= 0.0) {
        return c;
    }
    let reach = white - pivot;
    let top = clamp(reach - WHITES_POLE_GAP, 0.0, WHITES_RANGE.y);
    let w = min(max(whites, WHITES_RANGE.x), top);
    var power = reach / (reach - w);
    power = 1.0 + (power - 1.0) * smoothstep(0.0, 1.0, u);
    return c * exp2(u * (power - 1.0));
}

// Whites down's roll over display white, as `whites_roll` in
// `finish.rs` and `whites_roll_pull` in Auto: after the white point,
// what it leaves over white comes under it in order, by a pull on the
// brightest channel's stops from display white: nothing more than the
// softness under the knee, a slope of `WHITES_ROLL.x` over it to the
// reach, which lands on white, and one again past it, both corners
// rounded. The knee is under white, the room the lights come into, so
// the band under white darkens on any frame. One gain on all three
// channels, so hue holds.
const WHITES_ROLL: vec3<f32> = vec3<f32>(0.2, 0.1, 0.1);

fn roll_ramp(z: f32, w: f32) -> f32 {
    if (z <= 0.0) {
        return 0.0;
    }
    if (z < 2.0 * w) {
        return z * z / (4.0 * w);
    }
    return z - w;
}

fn whites_roll(c: vec3<f32>, whites: f32, white: f32) -> vec3<f32> {
    if (whites >= 0.0) {
        return c;
    }
    let s = WHITES_ROLL.x;
    let w = WHITES_ROLL.y;
    let down = -max(whites, WHITES_RANGE.x);
    let e = WHITES_ROLL.z;
    let reach = down * down * down / (down * down + e * e);
    let knee = -s * reach / (1.0 - s);
    let n = max(c.r, max(c.g, c.b));
    let t = log2(max(n, 1e-12) / MID_GREY) - white;
    let pull = (1.0 - s) * (roll_ramp(t - knee + w, w) - roll_ramp(t - reach + w, w));
    if (pull == 0.0) {
        return c;
    }
    return c * exp2(-pull);
}

// The edit's shape of the scene before the curve, as `shape` in
// `finish.rs`: contrast as a power about mid grey per channel, before
// the shoulder, so the mid-tone slope changes and the top still rolls
// off; then the shifts, a gain from the region's luminance (`g`, the
// guide plane's, already at this pixel's exposure and contrast) so the
// texture inside a region keeps its contrast and its hue holds;
// shadows first, midtones on where shadows put the region, and
// highlights on where midtones put it, so the three never turn the
// curve back; then the white point, pivoted at `pivot` (`whites_pivot`),
// and down, its roll over white; then the black point with scene white
// held.
fn shape(
    x: vec3<f32>,
    look: ToneSliders,
    g: f32,
    has_guide: bool,
    span: vec2<f32>,
    kept: vec4<f32>,
    pivot: f32,
    white: f32,
) -> vec3<f32> {
    let c = MID_GREY * pow(max(x, vec3<f32>(0.0)) / MID_GREY, vec3<f32>(look.contrast));
    let l = select(log2(max(dot(LUMA, c), 1e-6) / MID_GREY), g, has_guide);
    var lifted = l + clamp(look.shadows, -SHADOWS_LIMIT, SHADOWS_LIMIT) * (1.0 - smoothstep(SHADOWS_RAMP.x, SHADOWS_RAMP.y, l));
    // The middle on the frame's own span, as the whites' pivot is.
    if (look.midtones != 0.0) {
        lifted = lifted + clamp(look.midtones, -MIDTONES_LIMIT, MIDTONES_LIMIT) * midtones_weight(lifted, span);
    }
    // A merge's kept range pulled under display white first, the ramp
    // then on its span as pulled; the whites' pivot stays on `span`.
    let highlights = clamp(look.highlights, -HIGHLIGHTS_LIMIT, HIGHLIGHTS_LIMIT);
    var read = lifted;
    var ramp_span = span;
    if (kept.w > 0.0 && highlights < 0.0) {
        let share = clamp(-highlights / HIGHLIGHTS_TRAVEL, 0.0, 1.0);
        read = kept_pull(kept, lifted, share);
        let top = kept_pull(kept, kept.y, share);
        let width = clamp(top - kept_pull(kept, kept.x, share), HIGHLIGHTS_SPAN.x, HIGHLIGHTS_SPAN.y);
        ramp_span = vec2<f32>(top - width, width);
    }
    let shifted = read + highlights * highlights_weight(read, ramp_span);
    return black_point(whites_roll(white_point(c * exp2(shifted - l), look.whites, pivot, white), look.whites, white), look.blacks);
}

// The blacks, as `black_point` in `finish.rs`: a crush is an offset
// and a scale that hold scene white; a lift is a gain on the luminance,
// `BLACKS_LIFT` stops at the slider's top, full in the deep shadows and
// fading out over `BLACKS_RAMP`, so it opens them without a veil.
const BLACKS_TOP: f32 = 0.3;
const BLACKS_LIFT: f32 = 1.2;
const BLACKS_RAMP: vec2<f32> = vec2<f32>(-5.0, 1.5);

fn black_point(c: vec3<f32>, blacks: f32) -> vec3<f32> {
    if (blacks <= 0.0) {
        let black = -blacks * MID_GREY;
        return max((c - black) / (1.0 - black), vec3<f32>(0.0));
    }
    let u = log2(max(dot(LUMA, c), 1e-9) / MID_GREY);
    let fade = 1.0 - smoothstep(BLACKS_RAMP.x, BLACKS_RAMP.y, u);
    return max(c, vec3<f32>(0.0)) * exp2(BLACKS_LIFT * blacks / BLACKS_TOP * fade);
}
