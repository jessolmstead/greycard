//! The GPU negative against its CPU reference, pixel by pixel. The
//! apply is held to an f64 evaluation of the same model by a bound
//! worked out from each pixel's own magnitudes ([`f64_apply`]),
//! which the CPU's own f32 apply must also meet; and the stats to
//! the reference's on the same picture.
//!
//! Without a GPU adapter each test says so and returns; it does not
//! pass in silence. (`cargo test` shows the line with `--nocapture`.)

mod common;

use common::{Rng, Sweep};
use greycard_core::develop::negative::{
    DENSITY_PER_STOP, FLOOR, FilmType, NegativeOptions, NegativeStats, negative, resolve,
};
use greycard_core::develop::stock::{GRID_POINTS, StockCurve};
use greycard_core::image::WorkingImage;
use greycard_gpu::{Context, wgpu};

fn context() -> Option<Context> {
    match Context::own() {
        Ok(c) => Some(c),
        Err(e) => {
            require_gpu(&format!("the GPU negative has nothing to run on ({e})"));
            eprintln!("SKIPPED: the GPU negative has nothing to run on ({e})");
            println!("SKIPPED: the GPU negative has nothing to run on ({e})");
            None
        }
    }
}

/// Under CI the skip is a failure: the runner installs a software
/// adapter so that these tests run, and a run that finds none has
/// lost it, not earned a pass.
fn require_gpu(why: &str) {
    assert!(
        std::env::var_os("GREYCARD_REQUIRE_GPU").is_none_or(|v| v.is_empty()),
        "{why} and GREYCARD_REQUIRE_GPU is set"
    );
}

/// The log's relative error, per call: Vulkan holds `log` to 2^-11
/// relative, and the shader's `log10` is its `log` times a constant,
/// whose multiply rounds once more. The CPU's `log10` is correctly
/// rounded, well inside this.
const LOG_TOL: f64 = 1.0 / 2048.0;

/// The apply in f64 from the same f32 model: what the two f32
/// applies round from. With each sample's bound beside it: the f32
/// apply's error counted operation by operation from that sample's
/// own magnitudes, `e` (half an ulp) for an add, a subtraction or a
/// multiply, which Vulkan requires correctly rounded, and `5 e` (2.5
/// ulps, Vulkan's precision) for a division. A fused multiply and
/// add rounds once where the count has two, so it stays inside. The
/// constants the two paths share (the base's density, the balance
/// and the exposure in density) are computed here in f32 as both
/// paths compute them, so they carry no error of their own.
///
/// The options are resolved: their black and white are the points
/// in effect, and for black and white the base and the balance are
/// already shared as their means.
fn f64_apply(image: &WorkingImage, options: &NegativeOptions) -> (Vec<f64>, Vec<f64>) {
    let (w, h) = (image.width, image.height);
    let base_density = options.base.map(|b| f64::from(-b.max(FLOOR).log10()));
    let balance = options.balance.map(|b| f64::from(b * DENSITY_PER_STOP));
    let exposure = f64::from(options.exposure * DENSITY_PER_STOP);
    let black = options.black.map(f64::from);
    let white = options.white.map(f64::from);
    let mono = options.film_type == FilmType::BlackWhiteNegative;
    let e = f64::from(f32::EPSILON) / 2.0;
    let mut exact = vec![0f64; w * h * 3];
    let mut bound = vec![0f64; w * h * 3];
    for (i, px) in image.data.as_chunks::<3>().0.iter().enumerate() {
        // A mono pixel's transmittance is its channels' mean: two
        // adds and a division, each rounding on its own magnitude,
        // the mean's error carried through the log below by the
        // log's slope at the mean.
        let (t, mean_err) = if mono {
            let a = f64::from(px[0]);
            let b = f64::from(px[1]);
            let c = f64::from(px[2]);
            let mean = (a + b + c) / 3.0;
            let err = e * ((a + b).abs() + (a + b + c).abs()) + 5.0 * e * mean.abs();
            ([mean; 3], err)
        } else {
            (px.map(f64::from), 0.0)
        };
        for c in 0..3 {
            let tc = t[c].max(f64::from(FLOOR));
            let log = tc.log10();
            let a = -log;
            let b = a - base_density[c];
            let cc = b + balance[c];
            let d = cc + exposure;
            // The log's own error, the constant's multiply behind
            // it, and the mean's error through the log's slope.
            let log_err =
                LOG_TOL * log.abs() + e * log.abs() + mean_err / (tc * std::f64::consts::LN_10);
            let d_err = log_err + e * (b.abs() + cc.abs() + d.abs());
            let range_raw = white[c] - black[c];
            let range = range_raw.max(0.001);
            let range_err = if range_raw > 0.001 {
                e * range_raw.abs()
            } else {
                0.0
            };
            let num = d - black[c];
            let out = num / range;
            let mut err = (d_err + e * num.abs()) / range
                + out.abs() * range_err / range
                + 5.0 * e * out.abs();
            // The clamp: a sample beyond it by more than its bound
            // cannot move off it, so its error is zero.
            if out < -err || out > 1.0 + err {
                err = 0.0;
            }
            let mut out = out.clamp(0.0, 1.0);
            // The stock curve, after the mapping: the grid's
            // interpolation, in f64 from the same f32 grid values
            // both paths read. Its error is the input's error
            // through the segment's slope, plus the interpolation's
            // own roundings: the scale, the fraction, the two
            // products, and the sum. The curve never re-opens a
            // clamped value: its grid is monotone in 0 to 1, so the
            // sample stays in 0 to 1.
            if let Some(curve) = &options.stock_curve {
                let grid = curve.points[c];
                let x = out * (GRID_POINTS as f64 - 1.0);
                let i = (x.floor() as usize).min(GRID_POINTS - 2);
                let f = x - i as f64;
                let g0 = f64::from(grid[i]);
                let g1 = f64::from(grid[i + 1]);
                let slope = (g1 - g0) * (GRID_POINTS as f64 - 1.0);
                let curved = g0 * (1.0 - f) + g1 * f;
                err = slope.abs() * err
                    + e * (x.abs()
                        + f.abs()
                        + (g0 * (1.0 - f)).abs()
                        + (g1 * f).abs()
                        + curved.abs());
                out = curved;
            }
            exact[i * 3 + c] = out;
            bound[i * 3 + c] = err;
        }
    }
    (exact, bound)
}

/// How many times its bound the farthest sample of `got` is from the
/// f64 apply, and where.
fn worst_ratio(exact: &[f64], bound: &[f64], got: &[f32]) -> (f64, usize) {
    exact
        .iter()
        .zip(bound)
        .zip(got)
        .map(|((&x, &b), &g)| (f64::from(g) - x).abs() / b.max(f64::MIN_POSITIVE))
        .enumerate()
        .fold(
            (0.0, 0),
            |(m, at), (i, r)| if r > m { (r, i) } else { (m, at) },
        )
}

/// The bound's multiple a sample may reach, on either path: the bound
/// is a worst case counted for the GPU's precisions ([`f64_apply`]),
/// so both are held to it whole. A shader that read a tap, a weight
/// or a channel wrongly would be thousands of times over.
const GPU_MULTIPLE: f64 = 1.0;
const CPU_MULTIPLE: f64 = 1.0;

/// The GPU's apply of `options` on `image`, read back, and its stats.
fn gpu_negative(
    ctx: &Context,
    image: &WorkingImage,
    options: &NegativeOptions,
) -> (WorkingImage, NegativeStats) {
    let uploaded = ctx.upload(image).expect("uploads");
    let (out, stats) = ctx
        .negative(&uploaded, options)
        .expect("the GPU negative runs");
    (ctx.download(&out).expect("reads back"), stats)
}

/// Run `image` at `options` on both paths and hold each to the
/// reference: the apply and the stats. Returns how far the
/// conversion moved the picture, at most, and the worst ratio to the
/// bound the GPU reached.
fn compare(
    ctx: &Context,
    what: &str,
    image: &WorkingImage,
    options: &NegativeOptions,
) -> (f32, f64) {
    let resolved = resolve(image, options);
    let (exact, bound) = f64_apply(image, &resolved);
    let mut cpu = image.clone();
    let cpu_stats = negative(&mut cpu, options);
    let (gpu, gpu_stats) = gpu_negative(ctx, image, &resolved);
    let (cpu_ratio, cpu_at) = worst_ratio(&exact, &bound, &cpu.data);
    let (gpu_ratio, gpu_at) = worst_ratio(&exact, &bound, &gpu.data);
    let moved = image
        .data
        .iter()
        .zip(&cpu.data)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    println!(
        "{what}: moved {moved:.3e}; to the bound, gpu {gpu_ratio:.3} at {gpu_at}, cpu {cpu_ratio:.3} at {cpu_at}; \
         clipped {} / {}, floor channels {} / {}",
        gpu_stats.clipped, cpu_stats.clipped, gpu_stats.floor_channels, cpu_stats.floor_channels,
    );
    let sample = |at: usize, got: &[f32]| {
        format!(
            "sample {at} (pixel {}, channel {}): input {:e}, f64 {:e}, got {:e}, bound {:e}",
            at / 3,
            at % 3,
            image.data[at],
            exact[at],
            got[at],
            bound[at]
        )
    };
    assert!(
        cpu_ratio <= CPU_MULTIPLE,
        "{what}: the CPU's apply is {cpu_ratio:.3} times its bound: {}",
        sample(cpu_at, &cpu.data)
    );
    assert!(
        gpu_ratio <= GPU_MULTIPLE,
        "{what}: the GPU's apply is {gpu_ratio:.3} times its bound: {}",
        sample(gpu_at, &gpu.data)
    );
    // The stats: the points and the base the run used, and the
    // counts, which are a function of the input alone.
    assert_eq!(gpu_stats, cpu_stats, "{what}: the stats");
    (moved, gpu_ratio)
}

/// A texture's texels, rows packed, `bytes` a texel.
fn read_texture(ctx: &Context, texture: &wgpu::Texture, bytes: u32) -> Vec<u8> {
    let (w, h) = (texture.width(), texture.height());
    let row = (w * bytes).div_ceil(256) * 256;
    let staging = ctx.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("read back"),
        size: u64::from(row * h),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = ctx.device().create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    ctx.queue().submit(Some(encoder.finish()));
    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    ctx.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the device polls");
    rx.recv().expect("the map callback comes").expect("maps");
    let data = slice.get_mapped_range().expect("the mapped range");
    let mut out = Vec::with_capacity((w * h * bytes) as usize);
    for y in 0..h as usize {
        out.extend_from_slice(&data[y * row as usize..][..(w * bytes) as usize]);
    }
    out
}

fn half_to_f32(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = ((h >> 10) & 0x1f) as i32;
    let mantissa = (h & 0x3ff) as f32;
    match exponent {
        0 => sign * mantissa * 2f32.powi(-24),
        31 => {
            if mantissa == 0.0 {
                sign * f32::INFINITY
            } else {
                f32::NAN
            }
        }
        e => sign * (1.0 + mantissa / 1024.0) * 2f32.powi(e - 15),
    }
}

/// The transmittance of a density `d` above `base`: what a patch of
/// that density scans as, computed here, not by the op.
fn transmittance(base: f32, d: f32) -> f32 {
    base * 10f32.powf(-d)
}

/// A strip scan: blocks of density 0 to 2.5 over the base, a rebate
/// of clear film down one side, and a few pixels brighter than the
/// base, the panel shining through a sprocket hole.
fn strip(w: usize, h: usize, base: [f32; 3], seed: u64) -> WorkingImage {
    let mut r = Rng::new(seed, 7);
    let block = 8;
    let bw = w.div_ceil(block);
    let densities: Vec<f32> = (0..bw * h.div_ceil(block))
        .map(|_| r.range(0.0, 2.5))
        .collect();
    let mut image = WorkingImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let d = densities[(y / block) * bw + x / block];
            let px = &mut image.data[(y * w + x) * 3..][..3];
            for c in 0..3 {
                // Grain about the density, a stop either way at most.
                let g = 1.0 + 0.02 * (r.unit() - 0.5);
                px[c] = transmittance(base[c], d) * g;
            }
        }
    }
    // The rebate: clear film down the left edge.
    for y in 0..h {
        for x in 0..w / 16 {
            let px = &mut image.data[(y * w + x) * 3..][..3];
            px.copy_from_slice(&base);
        }
    }
    // The panel through a sprocket hole: brighter than clear film.
    for _ in 0..(w * h / 1000).max(1) {
        let (x, y) = (r.below(w), r.below(h));
        let px = &mut image.data[(y * w + x) * 3..][..3];
        for c in 0..3 {
            px[c] = base[c] * r.range(1.5, 3.0);
        }
    }
    image
}

/// Manual options at a base, the channels unlinked unless said.
fn manual(base: [f32; 3], black: [f32; 3], white: [f32; 3]) -> NegativeOptions {
    NegativeOptions {
        base,
        black,
        white,
        black_white_linked: false,
        ..NegativeOptions::default()
    }
}

#[test]
fn a_negative_picture_matches_the_reference() {
    let Some(ctx) = context() else {
        return;
    };
    let base = [0.8, 0.5, 0.3];
    for (w, h) in [(256, 160), (1601, 401)] {
        let image = strip(w, h, base, 1);
        let what = format!("strip {w}x{h}, color at the fallback base");
        let (moved, _) = compare(&ctx, &what, &image, &manual(base, [0.0; 3], [2.0; 3]));
        assert!(moved > 1e-2, "{what}: the op did nothing worth checking");
        let options = NegativeOptions {
            film_type: FilmType::BlackWhiteNegative,
            base: [0.9, 0.7, 0.5],
            exposure: 1.0,
            balance: [0.5, -0.5, 0.0],
            black: [0.1, 0.2, 0.3],
            white: [1.7, 1.8, 1.9],
            ..NegativeOptions::default()
        };
        let what = format!("strip {w}x{h}, black and white off a tinted base");
        let (moved, _) = compare(&ctx, &what, &image, &options);
        assert!(moved > 1e-2, "{what}: the op did nothing worth checking");
        let options = NegativeOptions {
            base,
            auto_black_white: true,
            ..NegativeOptions::default()
        };
        let what = format!("strip {w}x{h}, color at its auto points");
        let (moved, _) = compare(&ctx, &what, &image, &options);
        assert!(moved > 1e-2, "{what}: the op did nothing worth checking");
    }
}

/// A stock curve on the GPU is the reference's curve: the same
/// grid, the same interpolation, after the same mapping. A color
/// curve lifts red's quarter and drops blue's, a mono curve is its
/// channels' mean, and the identity changes nothing.
#[test]
fn a_stock_curve_matches_the_reference() {
    let Some(ctx) = context() else {
        return;
    };
    let base = [0.8, 0.5, 0.3];
    let image = strip(200, 120, base, 7);
    let points: [Vec<[f32; 2]>; 3] = [
        vec![
            [0.0, 0.0],
            [0.25, 0.35],
            [0.5, 0.5],
            [0.75, 0.75],
            [1.0, 1.0],
        ],
        vec![
            [0.0, 0.0],
            [0.25, 0.25],
            [0.5, 0.5],
            [0.75, 0.75],
            [1.0, 1.0],
        ],
        vec![
            [0.0, 0.0],
            [0.25, 0.15],
            [0.5, 0.5],
            [0.75, 0.75],
            [1.0, 1.0],
        ],
    ];
    let curve = StockCurve::from_points(&points).expect("a curve");
    let options = NegativeOptions {
        stock_curve: Some(curve),
        ..manual(base, [0.0; 3], [2.0; 3])
    };
    let (moved, _) = compare(&ctx, "a color stock curve", &image, &options);
    assert!(moved > 1e-2, "the curve moved the picture");
    // The same curve on a mono frame: resolve takes its mean, so
    // the GPU and the CPU agree there too, and the picture stays
    // neutral.
    let options = NegativeOptions {
        film_type: FilmType::BlackWhiteNegative,
        base: [0.9, 0.7, 0.5],
        stock_curve: Some(curve),
        ..manual(base, [0.0; 3], [2.0; 3])
    };
    let (moved, _) = compare(&ctx, "a stock curve on a mono frame", &image, &options);
    assert!(moved > 1e-2, "the curve moved the picture");
    // And the identity curve is the neutral conversion, on the
    // GPU as on the CPU.
    let options = NegativeOptions {
        stock_curve: Some(StockCurve::identity()),
        ..manual(base, [0.0; 3], [2.0; 3])
    };
    compare(&ctx, "the identity stock curve", &image, &options);
}

/// The sizes at the edges of the dispatch: a single pixel, sides
/// shorter than a workgroup, either side of one workgroup, and a
/// long edge either side of a multiple of it.
#[test]
fn the_edge_sizes_match_the_reference() {
    let Some(ctx) = context() else {
        return;
    };
    let base = [0.8, 0.5, 0.3];
    for (w, h) in [
        (1, 1),
        (2, 3),
        (5, 17),
        (15, 15),
        (16, 16),
        (17, 17),
        (31, 33),
        (100, 7),
    ] {
        let image = strip(w, h, base, 2);
        compare(
            &ctx,
            &format!("strip {w}x{h}"),
            &image,
            &manual(base, [-0.2, 0.0, 0.1], [1.8, 2.0, 2.2]),
        );
    }
}

/// A Slide leaves the picture alone, on either path, and the stats
/// say so.
#[test]
fn slide_leaves_the_picture_alone() {
    let Some(ctx) = context() else {
        return;
    };
    let image = strip(96, 64, [0.8, 0.5, 0.3], 3);
    let options = NegativeOptions {
        film_type: FilmType::Slide,
        ..NegativeOptions::default()
    };
    let mut gpu = image.clone();
    let gpu_stats = ctx.negative_image(&mut gpu, &options).expect("runs");
    let mut cpu = image.clone();
    let cpu_stats = negative(&mut cpu, &options);
    assert_eq!(gpu.data, image.data);
    assert_eq!(gpu_stats, cpu_stats);
}

/// The whole op, the reference's signature, on auto points and on
/// roll points: the GPU resolves them itself, as the CPU does.
#[test]
fn the_whole_op_resolves_its_points() {
    let Some(ctx) = context() else {
        return;
    };
    let base = [0.8, 0.5, 0.3];
    let image = strip(200, 120, base, 4);
    for (what, options) in [
        (
            "auto",
            NegativeOptions {
                base,
                auto_black_white: true,
                ..NegativeOptions::default()
            },
        ),
        (
            "roll",
            NegativeOptions {
                base,
                auto_black_white: true,
                roll_black: Some([0.10; 3]),
                roll_white: Some([1.80; 3]),
                ..NegativeOptions::default()
            },
        ),
    ] {
        let mut gpu = image.clone();
        let gpu_stats = ctx.negative_image(&mut gpu, &options).expect("runs");
        let mut cpu = image.clone();
        let cpu_stats = negative(&mut cpu, &options);
        assert_eq!(gpu_stats, cpu_stats, "{what}: the stats");
        let resolved = resolve(&image, &options);
        let (exact, bound) = f64_apply(&image, &resolved);
        let (ratio, at) = worst_ratio(&exact, &bound, &gpu.data);
        assert!(
            ratio <= GPU_MULTIPLE,
            "{what}: the GPU's apply is {ratio:.3} times its bound at {at}"
        );
    }
}

/// The viewport's texture holds the full-float result rounded to the
/// nearest half float, its alpha zero, and the stats are the same.
#[test]
fn the_viewport_texture_holds_the_picture_with_alpha_zero() {
    let Some(ctx) = context() else {
        return;
    };
    let base = [0.8, 0.5, 0.3];
    let image = strip(300, 200, base, 5);
    let options = resolve(&image, &manual(base, [0.0; 3], [2.0; 3]));
    let uploaded = ctx.upload(&image).expect("uploads");
    let (full, full_stats) = ctx.negative(&uploaded, &options).expect("runs");
    let full = ctx.download(&full).expect("reads back");
    let out = ctx.viewport_texture(300, 200);
    let stats = ctx
        .negative_to_viewport(&uploaded, &options, &out)
        .expect("runs");
    assert_eq!(stats, full_stats);
    let halves = read_texture(&ctx, &out, 8);
    for (i, px) in halves.as_chunks::<8>().0.iter().enumerate() {
        let h: [f32; 4] =
            std::array::from_fn(|c| half_to_f32(u16::from_le_bytes([px[c * 2], px[c * 2 + 1]])));
        for (&half, &f) in h.iter().zip(&full.data[i * 3..][..3]) {
            // The nearest half float, as the CPU's halves round.
            assert_eq!(
                half.to_bits(),
                half::f16::from_f32(f).to_f32().to_bits(),
                "pixel {i}: {half} against {f}"
            );
        }
        assert_eq!(h[3], 0.0, "pixel {i}'s alpha");
    }
}

/// An output texture the op cannot write to fails the bind group's
/// validation, which the op's error scope catches; a texture of
/// another size is declined before anything runs. The context is
/// still usable afterwards.
#[test]
fn a_device_error_is_an_error_not_a_panic() {
    let Some(ctx) = context() else {
        return;
    };
    let image = strip(96, 64, [0.8, 0.5, 0.3], 6);
    let options = resolve(&image, &manual([0.8, 0.5, 0.3], [0.0; 3], [2.0; 3]));
    let uploaded = ctx.upload(&image).expect("uploads");
    let wrong = ctx.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("not writable by a shader"),
        size: wgpu::Extent3d {
            width: 96,
            height: 64,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let err = ctx
        .negative_to_viewport(&uploaded, &options, &wrong)
        .expect_err("a texture without storage usage is refused");
    println!("caught: {err}");
    assert!(matches!(err, greycard_gpu::Error::Gpu { .. }), "{err}");
    let small = ctx.viewport_texture(10, 10);
    let err = ctx
        .negative_to_viewport(&uploaded, &options, &small)
        .expect_err("a texture of another size is refused");
    assert!(matches!(err, greycard_gpu::Error::Unsupported(_)), "{err}");
    let right = ctx.viewport_texture(96, 64);
    ctx.negative_to_viewport(&uploaded, &options, &right)
        .expect("the context works after a caught error");
}

/// The kinds of picture the random sweep draws.
#[derive(Debug, Clone, Copy)]
enum Scene {
    /// [`strip`] under a drawn base.
    Strip,
    /// Noise about one level, from deep shadow to past white.
    Noise,
    /// One value everywhere: black, a speck, mid grey, white, clipped.
    Flat,
    /// Hard steps of density across the picture.
    Steps,
    /// Blocks of pure primaries, black and bright.
    Saturated,
}

/// A picture of `kind`, its numbers from `seed`.
fn drawn_scene(kind: Scene, seed: u64, w: usize, h: usize, base: [f32; 3]) -> WorkingImage {
    let mut r = Rng::new(seed, 0);
    let mut image = WorkingImage::new(w, h);
    match kind {
        Scene::Strip => return strip(w, h, base, seed),
        Scene::Noise => {
            let level = 10f32.powf(r.range(-4.0, 0.2));
            let amount = r.range(0.0, 0.5);
            let mut noise = Rng::new(seed, 1);
            let (pixels, _) = image.data.as_chunks_mut::<3>();
            for px in pixels.iter_mut() {
                let v = level * (1.0 + amount * (noise.unit() - 0.5));
                *px = [v, v * 0.9, v * 1.1];
            }
        }
        Scene::Flat => {
            let v = r.pick(&[0.0, 1e-7, 0.18, 0.5, 1.0, 1.5]);
            image.data.fill(v);
        }
        Scene::Steps => {
            let level = r.range(0.01, 1.0);
            let (across, down) = (r.between(1, 6), r.between(1, 6));
            let stops: Vec<f32> = (0..across + down).map(|_| r.range(-3.0, 3.0)).collect();
            let cuts: Vec<f32> = (0..across + down).map(|_| r.range(0.0, 1.0)).collect();
            let (pixels, _) = image.data.as_chunks_mut::<3>();
            for (i, px) in pixels.iter_mut().enumerate() {
                let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
                let mut d = 0.0;
                for k in 0..across + down {
                    let t = if k < across { x } else { y };
                    if t >= cuts[k] {
                        d += stops[k] / (across + down) as f32;
                    }
                }
                let v = level * 10f32.powf(-d);
                *px = [v, v, v];
            }
        }
        Scene::Saturated => {
            let block = r.between(1, 24);
            let level = r.range(0.05, 1.5);
            let colors: [[f32; 3]; 7] = [
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                [0.0, 0.0, 0.0],
                [1.0, 1.0, 1.0],
                [0.0, 0.6, 0.6],
                [0.8, 0.0, 0.5],
            ];
            let across = w.div_ceil(block);
            let choice: Vec<usize> = (0..across * h.div_ceil(block))
                .map(|_| r.below(colors.len()))
                .collect();
            let (pixels, _) = image.data.as_chunks_mut::<3>();
            for (i, px) in pixels.iter_mut().enumerate() {
                let (x, y) = (i % w, i / w);
                *px = colors[choice[(y / block) * across + x / block]].map(|c| c * level);
            }
        }
    }
    image
}

/// One random case: the picture, and the conversion's options.
#[derive(Debug)]
struct Drawn {
    width: usize,
    height: usize,
    scene: Scene,
    scene_seed: u64,
    film_type: FilmType,
    base: [f32; 3],
    exposure: f32,
    balance: [f32; 3],
    black: [f32; 3],
    white: [f32; 3],
    auto_black_white: bool,
    black_white_linked: bool,
    roll_points: bool,
    /// A stock curve, or none for the neutral conversion.
    stock_curve: Option<StockCurve>,
}

/// A gentle random stock curve: five points a channel, each
/// channel's outputs monotone, lifted or dropped by up to 0.1 at
/// the quarter and the half, identity at the ends.
fn drawn_curve(r: &mut Rng) -> StockCurve {
    let channel = |r: &mut Rng| {
        let lift = |r: &mut Rng| r.range(-0.1, 0.1);
        let mut q = 0.25 + lift(r);
        let mut h = 0.5 + lift(r);
        if q < 0.0 {
            q = 0.0;
        }
        if h < q {
            h = q;
        }
        if h > 1.0 {
            h = 1.0;
        }
        vec![[0.0, 0.0], [0.25, q], [0.5, h], [0.75, 0.75], [1.0, 1.0]]
    };
    StockCurve::from_points(&[channel(r), channel(r), channel(r)]).expect("a curve")
}

fn draw(r: &mut Rng) -> Drawn {
    let side = |r: &mut Rng| {
        if r.chance(0.1) {
            r.between(1, 17)
        } else {
            r.between(18, 500)
        }
    };
    let (long, short) = match r.below(10) {
        0 => (r.between(1000, 2000), r.between(1, 64)),
        _ => (side(r), side(r)),
    };
    let (width, height) = if r.chance(0.5) {
        (long, short)
    } else {
        (short, long)
    };
    let scene = r.pick(&[
        Scene::Strip,
        Scene::Strip,
        Scene::Noise,
        Scene::Flat,
        Scene::Steps,
        Scene::Saturated,
    ]);
    let film_type = r.pick(&[
        FilmType::ColorNegative,
        FilmType::ColorNegative,
        FilmType::BlackWhiteNegative,
    ]);
    let base = match r.below(3) {
        0 => [0.8, 0.5, 0.3],
        1 => [1.0; 3],
        _ => [r.range(0.3, 1.0), r.range(0.3, 1.0), r.range(0.3, 1.0)],
    };
    let linked = r.chance(0.5);
    let black = if linked {
        [r.slider(-0.5, 0.5); 3]
    } else {
        [
            r.slider(-0.5, 0.5),
            r.slider(-0.5, 0.5),
            r.slider(-0.5, 0.5),
        ]
    };
    let white = if linked {
        [r.slider(1.0, 2.5); 3]
    } else {
        [r.slider(1.0, 2.5), r.slider(1.0, 2.5), r.slider(1.0, 2.5)]
    };
    Drawn {
        width,
        height,
        scene,
        scene_seed: r.next(),
        film_type,
        base,
        exposure: r.signed(-2.0, 2.0),
        balance: [
            r.signed(-1.0, 1.0),
            r.signed(-1.0, 1.0),
            r.signed(-1.0, 1.0),
        ],
        black,
        white,
        auto_black_white: r.chance(0.4),
        black_white_linked: linked,
        roll_points: r.chance(0.3),
        stock_curve: r.chance(0.3).then(|| drawn_curve(r)),
    }
}

/// The GPU negative against the reference at random settings, on
/// random pictures: the film type (color, black and white), the base
/// (the fallback, no mask, or a drawn one), the exposure and the
/// balance over their ranges with their ends, the points manual
/// (linked or per channel, a narrow range among them) or auto, or
/// laid by a roll, and a stock curve in a third of the cases; the
/// picture's size (sides that are not a multiple of the workgroup,
/// tiny pictures, a long edge) and kind (a strip scan with a rebate
/// and sprocket holes, noise, flat from black to clipped, density
/// steps, saturated blocks). Held to [`compare`].
#[test]
fn the_gpu_negative_is_the_reference_over_random_settings() {
    let Some(ctx) = context() else {
        return;
    };
    let device = ctx.device().adapter_info().name;
    let mut worst = 0f64;
    Sweep::from_env(60).run("negative", &device, draw, |what, d| {
        let image = drawn_scene(d.scene, d.scene_seed, d.width, d.height, d.base);
        let (roll_black, roll_white) = if d.roll_points {
            (Some([0.10, 0.12, 0.08]), Some([1.80, 1.85, 1.75]))
        } else {
            (None, None)
        };
        let options = NegativeOptions {
            film_type: d.film_type,
            base: d.base,
            exposure: d.exposure,
            balance: d.balance,
            black: d.black,
            white: d.white,
            auto_black_white: d.auto_black_white,
            roll_black,
            roll_white,
            black_white_linked: d.black_white_linked,
            stock_curve: d.stock_curve,
        };
        let (_, ratio) = compare(&ctx, what, &image, &options);
        worst = worst.max(ratio);
    });
    println!("negative sweep: the GPU's worst apply {worst:.3} of its bound");
}
