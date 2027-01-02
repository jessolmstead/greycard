//! The light a film takes with the scene's exposure: a mask's Exposure
//! and white balance, and a vignette in the scene
//! ([`greycard_edit::FilmLight`]), put on the developed picture before
//! the film prints it; before them a mask's Detail, whose bands, haze,
//! and airlight are measured on the scene and say nothing of a print;
//! and after them the tone sliders, the picture's own and the masks',
//! which shape the scene by its regions ([`finish::SceneTone`]).
//!
//! What stands for light goes on before the tonemapper, whichever it is.
//! Before the per-channel curve, AgX, and a camera profile's curve the
//! finish does it (`finish::finish_pixel_display`). A film is a
//! tonemapper that runs before the finish, so its light goes on here,
//! and the finish over its print leaves it out: a stop off a print is a
//! grey veil, where a stop off the scene is a sky exposed for.

use rayon::prelude::*;

use crate::detail::DetailPlanes;
use crate::finish::{self, Baked, Local, MAX_LOCALS};
use greycard_core::WorkingImage;
use greycard_core::color::apply3;

/// `image`, the developed picture in the scene, with the masks' Detail
/// from `planes`, their white balances, and their exposures on it and
/// `stops` more at each place, a fraction of the picture's width and
/// height, and then the tone sliders, where there is a `tone`: its own
/// and the masks'. In the finish's order, and with each mask's weight read
/// as the finish reads it: a range mask's from `sampled` (else `image`) at
/// the global `exposure`, its color the mean about the pixel, `reach` the
/// picture's scale of the full one. `size` is what the masks and `stops`
/// are placed on, in `image`'s pixels: its own, but for a held slider's
/// picture, whose far pixels stand past the full one's edge
/// ([`crate::reduce::reduce_to_cover`]).
#[allow(clippy::too_many_arguments)]
pub fn expose(
    image: &WorkingImage,
    locals: &[Local],
    exposure: f32,
    sampled: Option<&WorkingImage>,
    reach: f32,
    size: (f32, f32),
    planes: Option<&DetailPlanes>,
    tone: Option<&finish::SceneTone<'_>>,
    stops: impl Fn(f32, f32) -> f32 + Sync,
) -> WorkingImage {
    let tone = tone.map(|t| t.placed());
    let locals = &locals[..locals.len().min(MAX_LOCALS)];
    let (w, h) = (image.width, image.height);
    let source = sampled
        .filter(|s| (s.width, s.height) == (w, h))
        .unwrap_or(image);
    let planes =
        planes.filter(|p| crate::detail::fits((p.width, p.height), w, h, "the film's light"));
    let reads = locals.iter().any(Local::reads_picture);
    let mean = locals
        .iter()
        .any(Local::reads_color)
        .then(|| finish::local_ab_at(source, reach));
    let mut out = image.clone();
    out.data
        .par_chunks_mut((w * 3).max(1))
        .enumerate()
        .for_each(|(y, row)| {
            let mut on: Vec<(&Baked, f32)> = Vec::with_capacity(locals.len());
            for (x, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                on.clear();
                let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                let (u, v) = (cx / size.0, cy / size.0);
                let s = reads.then(|| {
                    let ab = mean.as_ref().map(|m| m[y * w + x]);
                    finish::sample(source.pixel(x, y), ab, exposure)
                });
                let scene = *px;
                let mut gain = stops(u, cy / size.1);
                for local in locals.iter().filter(|l| l.enabled) {
                    let k = local.weight_sampled(u, v, s) * local.opacity;
                    if k > 0.0 {
                        on.push((&local.baked, k));
                        gain += k * local.baked.light.exposure;
                    }
                }
                if let Some(p) = planes
                    && let Some(k) = crate::detail::amounts(&on)
                {
                    let admitted = px.map(greycard_core::image::admit);
                    *px = crate::detail::apply(admitted, p.at(x, y), k, &p.meta);
                }
                let white = finish::white_at(&on);
                if white.is_some() || gain != 0.0 {
                    let lit = match &white {
                        Some(m) => apply3(m, *px),
                        None => *px,
                    };
                    *px = lit.map(|v| v * gain.exp2());
                }
                if let Some(tone) = &tone {
                    *px = tone.apply(*px, scene, (cx, cy), gain, &on);
                }
            }
        });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finish::{FilmPrint, Source, finish_pixel_with};
    use greycard_edit::mask::{Component, Shape};
    use greycard_edit::{Adjustment, DisplayCurve, Edit, LocalWhite, Look, Mask};

    const W: usize = 48;
    const H: usize = 32;
    const SIZE: (f32, f32) = (W as f32, H as f32);

    fn image() -> WorkingImage {
        let mut out = WorkingImage::new(W, H);
        for (i, px) in out.data.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let v = 0.02 + 0.9 * i as f32 / (W * H) as f32;
            *px = [v, 0.9 * v, 1.2 * v];
        }
        out
    }

    /// A mask of `shape` at `exposure`, over a picture [`W`] by [`H`].
    fn local(shape: Shape, exposure: f32, white: LocalWhite) -> Local {
        let mut look = Look::default();
        look.light.exposure = exposure;
        look.white_balance = white;
        let a = Adjustment {
            id: 1,
            mask: Mask {
                components: vec![Component {
                    shape,
                    ..Default::default()
                }],
                ..Default::default()
            },
            look,
            ..Default::default()
        };
        let shift = crate::testing::white_shift();
        Local::of(&a, H as f32 / W as f32, vec![None], Some(&shift))
    }

    /// Full over the top quarter, nothing under the middle.
    fn sky() -> Shape {
        let a = H as f32 / W as f32;
        Shape::Linear {
            from: [0.5, 0.25 * a],
            to: [0.5, 0.5 * a],
            curvature: 0.0,
        }
    }

    /// A mask's stop off is a stop off the scene where the mask is
    /// whole, nothing where it is none, and part of it between.
    #[test]
    fn a_masks_exposure_is_the_scenes_under_it() {
        let image = image();
        let lit = expose(
            &image,
            &[local(sky(), -1.0, LocalWhite::Off)],
            0.0,
            None,
            1.0,
            SIZE,
            None,
            None,
            |_, _| 0.0,
        );
        let ratio = |y: usize| lit.pixel(20, y)[1] / image.pixel(20, y)[1];
        assert!((ratio(0) - 0.5).abs() < 1e-3, "{}", ratio(0));
        assert_eq!(lit.pixel(20, H - 1), image.pixel(20, H - 1));
        assert!(ratio(12) > 0.5 && ratio(12) < 1.0, "{}", ratio(12));
    }

    /// The vignette's stops go on beside the masks', at each place as a
    /// fraction of the picture.
    #[test]
    fn the_vignettes_stops_add_to_the_masks() {
        let image = image();
        let lit = expose(
            &image,
            &[local(sky(), -1.0, LocalWhite::Off)],
            0.0,
            None,
            1.0,
            SIZE,
            None,
            None,
            |u, _| if u < 0.5 { -1.0 } else { 0.0 },
        );
        let ratio = |x: usize| lit.pixel(x, 0)[1] / image.pixel(x, 0)[1];
        assert!((ratio(2) - 0.25).abs() < 1e-3, "{}", ratio(2));
        assert!((ratio(W - 2) - 0.5).abs() < 1e-3, "{}", ratio(W - 2));
    }

    /// A range mask reads its picture at the global Exposure, as the
    /// finish does, not the one being exposed.
    #[test]
    fn a_range_mask_reads_the_picture_it_is_given() {
        let image = image();
        let bright = Shape::Luminance {
            low: 0.7,
            high: 1.5,
            low_feather: 0.01,
            high_feather: 0.01,
        };
        let on = [local(bright, 1.0, LocalWhite::Off)];
        let moved = |exposure: f32, sampled: Option<&WorkingImage>| {
            let out = expose(
                &image,
                &on,
                exposure,
                sampled,
                1.0,
                SIZE,
                None,
                None,
                |_, _| 0.0,
            );
            let n = out.data.iter().zip(&image.data).filter(|(a, b)| a != b);
            n.count()
        };
        let at_none = moved(0.0, None);
        assert!(at_none > 0 && at_none < image.data.len());
        assert!(moved(1.0, None) > at_none);
        let dark = WorkingImage::new(W, H);
        assert_eq!(moved(0.0, Some(&dark)), 0);
    }

    /// A held slider's picture, reduced with its far blocks filled out,
    /// takes the light where the whole one takes it: a mask and a
    /// vignette lie on the whole picture's place, not stretched over the
    /// reduced one's.
    #[test]
    fn a_reduced_picture_is_lit_where_the_whole_one_is() {
        let (w, h, k) = (100, 70, 9);
        let mut whole = WorkingImage::new(w, h);
        whole.data.fill(0.3);
        let across = Shape::Linear {
            from: [0.55, 0.0],
            to: [0.95, 0.0],
            curvature: 0.0,
        };
        let on = [local(across, -1.5, LocalWhite::Off)];
        let light = |image: &WorkingImage, size: (f32, f32)| {
            let reach = image.width as f32 / w as f32;
            expose(image, &on, 0.0, None, reach, size, None, None, |_, v| -v)
        };
        let want = crate::reduce::reduce_to_cover(&light(&whole, (w as f32, h as f32)), k);
        let small = crate::reduce::reduce_to_cover(&whole, k);
        let worst = |got: &WorkingImage| {
            // The last blocks are filled out with the edge's own pixel.
            (0..h / k)
                .flat_map(|y| (0..w / k).map(move |x| (x, y)))
                .map(|(x, y)| (got.pixel(x, y)[1] / want.pixel(x, y)[1]).log2().abs())
                .fold(0.0f32, f32::max)
        };
        let placed = worst(&light(&small, (w as f32 / k as f32, h as f32 / k as f32)));
        assert!(placed < 0.02, "{placed} stops off");
        let stretched = worst(&light(&small, (small.width as f32, small.height as f32)));
        assert!(stretched > 0.1, "{stretched}");
    }

    /// The masks' Detail goes on as the finish puts it on for a curve:
    /// on the scene before their white balance and Exposure, by their
    /// weights, so the picture lit here and finished with no mask is the
    /// one the finish lights itself. Planes of the sharpen alone act too,
    /// and nothing but a mask that asks reads them.
    #[test]
    fn a_masks_detail_goes_on_first_as_in_the_finish() {
        let m = crate::export::Space::Srgb.matrix();
        let image = image();
        let every = greycard_edit::DetailWants {
            texture: true,
            clarity: true,
            haze: true,
            structure: true,
            ..Default::default()
        };
        let deltas: Vec<f32> = (0..W * H).map(|i| (i % 7) as f32 / 10.0 - 0.3).collect();
        let delta = crate::detail::sharpen_delta(&deltas);
        let whole = DetailPlanes::make(&image, None, 1.0, every)
            .expect("the bands")
            .with_sharpen(delta.clone());
        let alone = DetailPlanes::sharpen_only(W, H, 1.0, delta);
        let white = LocalWhite::Absolute {
            temperature: 3200.0,
            tint: 0.0,
        };
        let mut on = local(sky(), -0.7, white);
        on.baked.detail = [0.6, 0.5, 0.7, 0.4, -0.8];
        for planes in [&whole, &alone] {
            let lit = expose(
                &image,
                std::slice::from_ref(&on),
                0.0,
                None,
                1.0,
                SIZE,
                Some(planes),
                None,
                |_, _| 0.0,
            );
            let global = Baked::global(&Edit::default(), Source::SCENE);
            let mut moved = 0;
            for i in 0..W * H {
                let (x, y) = (i % W, i / W);
                let px = image.pixel(x, y);
                let (u, v) = ((x as f32 + 0.5) / W as f32, (y as f32 + 0.5) / W as f32);
                let k = on.weight_sampled(u, v, None);
                if k == 0.0 {
                    assert_eq!(lit.pixel(x, y), px);
                    continue;
                }
                let bands = Some((planes.at(x, y), &planes.meta));
                let finish = |px, locals: &[_], bands| {
                    finish_pixel_with(px, &global, locals, 0.0, None, None, None, bands, None, &m)
                };
                let own = finish(px, &[(&on.baked, k)], bands);
                let here = finish(lit.pixel(x, y), &[], None);
                for c in 0..3 {
                    assert!((own[c] - here[c]).abs() < 1e-3, "{own:?} {here:?}");
                }
                let without = finish(px, &[(&on.baked, k)], None);
                moved += usize::from((without[1] - own[1]).abs() > 0.005);
            }
            assert!(moved > W, "the Detail acts: {moved}");
        }
        on.baked.detail = [0.0; 5];
        let of = |planes| {
            let on = std::slice::from_ref(&on);
            expose(&image, on, 0.0, None, 1.0, SIZE, planes, None, |_, _| 0.0)
        };
        assert!(of(Some(&whole)).data == of(None).data);
    }

    /// A print takes none of a mask's Detail, whatever planes it is
    /// handed: they are the scene's.
    #[test]
    fn a_print_takes_no_masks_detail() {
        let m = crate::export::Space::Srgb.matrix();
        let mut on = local(sky(), 0.0, LocalWhite::Off);
        on.baked.detail = [0.6, 0.5, 0.7, 0.4, -0.8];
        let planes = DetailPlanes::sharpen_only(1, 1, 1.0, crate::detail::sharpen_delta(&[0.3]));
        let finish = |source, detail| {
            finish_pixel_with(
                [0.4, 0.35, 0.3],
                &Baked::global(&Edit::default(), source),
                &[(&on.baked, 1.0)],
                0.0,
                None,
                None,
                None,
                detail,
                None,
                &m,
            )
        };
        let bands = Some(([0.4, 0.3, 0.5, 0.2, 0.3], &planes.meta));
        let film = Source::Film(FilmPrint::default());
        assert_eq!(finish(film, bands), finish(film, None));
        assert_ne!(finish(Source::SCENE, bands), finish(Source::SCENE, None));
    }

    /// The tone sliders on the scene are the ones the finish
    /// puts on before a display curve, the picture's and a mask's at its
    /// weight, beside a mask's Exposure: the picture toned here and
    /// finished with none comes out as the finish tones it.
    #[test]
    fn the_tone_on_the_scene_is_the_one_before_a_curve() {
        let m = crate::export::Space::Srgb.matrix();
        let image = image();
        let guide = finish::guide_plane(&image);
        let tones = [
            greycard_edit::Tone {
                contrast: 1.3,
                highlights: -1.0,
                midtones: 0.5,
                shadows: 0.8,
                whites: -0.6,
                blacks: 0.1,
            },
            greycard_edit::Tone {
                contrast: 0.8,
                highlights: 0.7,
                midtones: -0.4,
                shadows: -0.5,
                whites: 0.5,
                blacks: -0.1,
            },
        ];
        for (own, masks) in [(tones[0], tones[1]), (tones[1], tones[0])] {
            let mut on = local(sky(), -0.7, LocalWhite::Off);
            on.baked.light.tone = masks;
            let mut edit = Edit::default();
            edit.light.exposure = 0.4;
            let bare = Baked::global(&edit, Source::SCENE);
            edit.light.tone = own;
            let toned = Baked::global(&edit, Source::SCENE);
            let baseline = Source::SCENE.baseline(&edit.light);
            let tone = finish::SceneTone {
                tone: own,
                guide: &guide,
                factor: 1.0,
                exposure: baseline + 0.4,
                headroom: 0.0,
                baseline,
            };
            let lit = expose(
                &image,
                std::slice::from_ref(&on),
                0.0,
                None,
                1.0,
                SIZE,
                None,
                Some(&tone),
                |_, _| 0.0,
            );
            let mut moved = 0;
            for i in 0..W * H {
                let (x, y) = (i % W, i / W);
                let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                let k = on.weight_sampled(cx / W as f32, cy / W as f32, None);
                let g = |px| {
                    let own = finish::guide_luminance(px);
                    Some((guide.at(cx, cy, own), guide.frame_range()))
                };
                let px = image.pixel(x, y);
                let locals = [(&on.baked, k)];
                let locals = if k > 0.0 { &locals[..] } else { &[] };
                let finish = |px, global, locals: &[_]| {
                    finish_pixel_with(px, global, locals, 0.0, None, None, g(px), None, None, &m)
                };
                let want = finish(px, &toned, locals);
                let got = finish(lit.pixel(x, y), &bare, &[]);
                for c in 0..3 {
                    assert!((want[c] - got[c]).abs() < 2e-3, "{x} {y}: {want:?} {got:?}");
                }
                moved += usize::from((finish(px, &bare, &[])[1] - want[1]).abs() > 0.01);
            }
            assert!(moved > W * H / 2, "the tone acts: {moved}");
        }
    }

    /// Tone sliders at neutral leave every pixel as it was, to the bit.
    #[test]
    fn a_neutral_tone_moves_nothing() {
        let image = image();
        let guide = finish::guide_plane(&image);
        let tone = finish::SceneTone {
            tone: greycard_edit::Tone::default(),
            guide: &guide,
            factor: 1.0,
            exposure: 1.1,
            headroom: 0.0,
            baseline: 0.8,
        };
        let on = [local(sky(), -0.7, LocalWhite::Off)];
        let of = |tone| {
            expose(&image, &on, 0.0, None, 1.0, SIZE, None, tone, |u, _| {
                0.1 * u
            })
        };
        assert!(of(Some(&tone)).data == of(None).data);
    }

    /// A print takes no tone slider, the picture's own or a mask's: the
    /// scene took them before the film.
    #[test]
    fn a_print_takes_no_tone_slider() {
        let m = crate::export::Space::Srgb.matrix();
        let tone = greycard_edit::Tone {
            contrast: 1.4,
            highlights: -1.5,
            midtones: 0.6,
            shadows: 1.2,
            whites: -1.0,
            blacks: -0.1,
        };
        let print = Source::Film(FilmPrint::of(0.8, 2.2));
        let finish = |source, own, mask| {
            let mut edit = Edit::default();
            edit.light.tone = own;
            let mut on = local(sky(), 0.0, LocalWhite::Off);
            on.baked.light.tone = mask;
            [0.01f32, 0.1, 0.3, 0.8].map(|v| {
                finish_pixel_with(
                    [v, 0.9 * v, 0.8 * v],
                    &Baked::global(&edit, source),
                    &[(&on.baked, 1.0)],
                    0.0,
                    None,
                    None,
                    Some((-1.0, [-2.0, 1.5])),
                    None,
                    None,
                    &m,
                )
            })
        };
        let none = greycard_edit::Tone::default();
        let bare = finish(print, none, none);
        assert_eq!(finish(print, tone, none), bare);
        assert_eq!(finish(print, none, tone), bare);
        let scene = finish(Source::SCENE, none, none);
        assert_ne!(finish(Source::SCENE, tone, none), scene);
        assert_ne!(finish(Source::SCENE, none, tone), scene);
    }

    /// What stands for light goes on before the tonemapper, whichever it
    /// is: under the per-channel curve, AgX, and a film, a mask's
    /// Exposure where it is whole is the picture's own Exposure there,
    /// and so are a vignette's stops and a mask's white balance as the
    /// develop's. A film here is a curve that crushes what it is given,
    /// so light over its print would not come to the same.
    #[test]
    fn light_goes_on_before_the_tonemapper() {
        let m = crate::export::Space::Srgb.matrix();
        let print = |px: [f32; 3]| px.map(|v: f32| 0.05 + 0.9 * v / (v + 0.18));
        let white = LocalWhite::Absolute {
            temperature: 3200.0,
            tint: 0.0,
        };
        let everywhere = Shape::Linear {
            from: [0.0, 8.0],
            to: [0.0, 9.0],
            curvature: 0.0,
        };
        let image = image();
        for stops in [-1.35f32, 0.8] {
            let on = local(everywhere.clone(), stops, white);
            let to = on.baked.white.expect("a white");
            for curve in [
                Some(DisplayCurve::Channels),
                Some(DisplayCurve::Agx),
                None, // a film
            ] {
                let edit = |exposure: f32| {
                    let mut e = Edit {
                        display_curve: curve.unwrap_or_default(),
                        ..Edit::default()
                    };
                    e.light.exposure = exposure;
                    e
                };
                let finish = |px: [f32; 3], e: &Edit, local: Option<&Baked>, stops: f32| {
                    let source = match curve {
                        Some(_) => Source::SCENE,
                        None => Source::Film(FilmPrint::default()),
                    };
                    let global = Baked::global(e, source);
                    let locals: Vec<_> = local.map(|l| (l, 1.0)).into_iter().collect();
                    finish_pixel_with(
                        px, &global, &locals, stops, None, None, None, None, None, &m,
                    )
                };
                let vignetted = 0.4f32;
                let lit = expose(
                    &image,
                    std::slice::from_ref(&on),
                    0.0,
                    None,
                    1.0,
                    SIZE,
                    None,
                    None,
                    |_, _| vignetted,
                );
                for i in (0..W * H).step_by(37) {
                    let (x, y) = (i % W, i / W);
                    let px = image.pixel(x, y);
                    let balanced = apply3(&to, px);
                    let (masked, own) = match curve {
                        Some(_) => (
                            finish(px, &edit(0.0), Some(&on.baked), vignetted),
                            finish(balanced, &edit(stops + vignetted), None, 0.0),
                        ),
                        None => (
                            finish(
                                print(lit.pixel(x, y)),
                                &edit(0.0),
                                Some(&on.baked),
                                vignetted,
                            ),
                            finish(
                                print(balanced.map(|v| v * (stops + vignetted).exp2())),
                                &edit(0.0),
                                None,
                                0.0,
                            ),
                        ),
                    };
                    for k in 0..3 {
                        assert!(
                            (masked[k] - own[k]).abs() < 1e-3,
                            "{curve:?} at {stops}: {masked:?} {own:?}"
                        );
                    }
                }
            }
        }
    }
}
