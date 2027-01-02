//! The light a film takes with the scene's own exposure: what the masks
//! and a vignette in the scene change of the light itself, the masks'
//! Detail, which is worked out on the scene, and the tone sliders, the
//! picture's own and the masks', which shape the scene.
//!
//! What stands for light goes on before the tonemapper. The display
//! curves are the finish's, which puts it on first; a film prints before
//! the finish, so its light is put on the picture before it, as a filter
//! over part of the lens or a darker lens corner is, and the finish over
//! the print leaves it out.
//!
//! An edit whose tone sliders still act on the print
//! ([`Edit::tone_on_print`]) has none of them here: the finish puts them
//! on.

use crate::{
    Adjustment, Detail, Edit, Geometry, Light, LocalWhite, Look, MAX_MASKS, Tone, Vignette,
};

/// The masks', the vignette's, and the tone sliders' light under a film.
/// Compared by `==` to tell whether a film has to be printed again
/// ([`Edit::film_light`]), so it holds nothing the film does not read.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FilmLight {
    /// The masks that change the scene, in order: their shapes, their
    /// Opacity, their Exposure, tone sliders, white balance, and Detail
    /// but for its Output sharpen, and nothing else of their looks.
    pub masks: Vec<Adjustment>,
    /// The Exposure the masks among them that read the picture read it
    /// at ([`Light::effective`]); zero where none does.
    pub exposure: f32,
    /// The vignette, in the scene, with the geometry its frame is cut
    /// by; none where it does nothing or is on the picture as shown.
    pub vignette: Option<(Vignette, Geometry)>,
    /// The picture's own tone sliders, neutral with the Light section
    /// off; a mask's are in its look.
    pub tone: Tone,
}

impl FilmLight {
    /// Whether a tone slider is set, the picture's own or a mask's: what
    /// reads the scene's regions.
    pub fn tones(&self) -> bool {
        let set = |t: &Tone| *t != Tone::default();
        set(&self.tone) || self.masks.iter().any(|a| set(&a.look.light.tone))
    }

    /// Whether the picture's own tone sliders are all of it: no mask and
    /// no vignette beside them.
    pub fn tone_alone(&self) -> bool {
        self.tone != Tone::default() && self.masks.is_empty() && self.vignette.is_none()
    }
}

/// Whether `a`'s mask reads the picture, its shapes or its Refine edge.
fn reads(a: &Adjustment) -> bool {
    a.mask.reads_picture() || a.mask.refine > 0.0
}

/// Whether `a` does anything.
fn acts(a: &Adjustment) -> bool {
    a.enabled && a.strength() > 0.0 && !a.mask.is_empty()
}

/// What of a mask's Detail `d` is put on the scene: all but the Output
/// sharpen, which is of the finished picture. `sharpened` is whether the
/// picture has a capture sharpen, without which a mask's Sharpen under
/// zero has nothing to take off.
fn detail_of(d: &Detail, sharpened: bool) -> Detail {
    if !d.enabled {
        return Detail::default();
    }
    Detail {
        texture: number(d.texture),
        clarity: number(d.clarity),
        structure: number(d.structure),
        dehaze: number(d.dehaze),
        sharpen: if sharpened {
            number(d.sharpen)
        } else {
            number(d.sharpen).max(0.0)
        },
        ..Detail::default()
    }
}

/// `v`, or none of it where it is not a number, or the light would
/// never compare equal to itself.
fn number(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

/// `light`'s tone sliders as they act, each at neutral where it is not a
/// number.
fn tone_of(light: &Light) -> Tone {
    let t = light.effective().tone;
    Tone {
        contrast: if t.contrast.is_finite() {
            t.contrast
        } else {
            Tone::default().contrast
        },
        highlights: number(t.highlights),
        midtones: number(t.midtones),
        shadows: number(t.shadows),
        whites: number(t.whites),
        blacks: number(t.blacks),
    }
}

/// What of `a` goes on before the film: the mask with its Exposure, tone
/// sliders (`toned`), white balance, and Detail alone, or none where it
/// has none of them or does nothing.
fn light_of(a: &Adjustment, sharpened: bool, toned: bool) -> Option<Adjustment> {
    let exposure = number(a.look.light.effective().exposure);
    let detail = detail_of(&a.look.detail, sharpened);
    let white = match a.look.white_balance {
        on @ (LocalWhite::Absolute { .. } | LocalWhite::Relative { .. }) => on,
        _ => LocalWhite::Off,
    };
    let tone = if toned {
        tone_of(&a.look.light)
    } else {
        Tone::default()
    };
    let lit = exposure != 0.0
        || tone != Tone::default()
        || white != LocalWhite::Off
        || detail != Detail::default();
    (acts(a) && lit).then(|| Adjustment {
        id: a.id,
        mask: a.mask.clone(),
        opacity: a.strength(),
        look: Look {
            light: Light {
                exposure,
                tone,
                ..Light::default()
            },
            white_balance: white,
            detail,
            ..Look::default()
        },
        ..Adjustment::default()
    })
}

impl Edit {
    /// The masks' and the vignette's light and the tone sliders a film
    /// takes before it prints ([`FilmLight`]); none while the film does
    /// not act, or where nothing of the kind is on.
    pub fn film_light(&self) -> Option<FilmLight> {
        if !self.film.acts() {
            return None;
        }
        let toned = !self.tone_on_print();
        let masks: Vec<Adjustment> = self
            .adjustments
            .iter()
            .take(MAX_MASKS)
            .filter_map(|a| light_of(a, self.sharpen.enabled, toned))
            .collect();
        let vignette = (!self.vignette.is_off() && !self.vignette.on_display())
            .then(|| (self.vignette, self.geometry.clone()));
        let exposure = if masks.iter().any(reads) {
            self.light.effective().exposure
        } else {
            0.0
        };
        let tone = if toned {
            tone_of(&self.light)
        } else {
            Tone::default()
        };
        let on = !masks.is_empty() || vignette.is_some() || tone != Tone::default();
        on.then_some(FilmLight {
            masks,
            exposure,
            vignette,
            tone,
        })
    }

    /// Whether this edit's print is one [`crate::key::FILM_LIGHT`]
    /// versions: its film takes a mask's or the vignette's light, or a
    /// mask over it reads the picture.
    pub(crate) fn film_reads_masks(&self) -> bool {
        self.film.acts()
            && (self
                .film_light()
                .is_some_and(|l| !l.masks.is_empty() || l.vignette.is_some())
                || self
                    .adjustments
                    .iter()
                    .take(MAX_MASKS)
                    .any(|a| acts(a) && reads(a)))
    }

    /// Whether this edit's print is one [`crate::key::FILM_TONE`]
    /// versions: its film takes a tone slider, the picture's own or a
    /// mask's.
    pub(crate) fn film_takes_tone(&self) -> bool {
        self.film_light().is_some_and(|l| l.tones())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{mask, vignette};

    fn masked() -> Edit {
        let mut edit = Edit::default();
        edit.adjustments.push(Adjustment {
            id: 1,
            mask: mask::Mask {
                components: vec![mask::Component::default()],
                ..Default::default()
            },
            ..Default::default()
        });
        edit
    }

    /// A film takes the masks' Exposure, tone sliders, white balance, and
    /// Detail and a vignette in the scene, and nothing else of them: a
    /// move of anything else leaves its light as it was.
    #[test]
    fn a_film_takes_the_masks_light_and_nothing_else_of_them() {
        let mut edit = masked();
        edit.adjustments[0].look.light.exposure = -1.35;
        edit.vignette.enabled = true;
        edit.vignette.amount = -1.0;
        edit.tone_before_film = true;
        assert_eq!(edit.film_light(), None, "no film");
        edit.film.enabled = true;
        edit.film.negative = "n".into();
        edit.film.paper = "p".into();
        let light = edit.film_light().expect("a mask's exposure is light");
        assert_eq!(light.masks.len(), 1);
        assert!(light.vignette.is_some());

        // Neither the color, the name, nor the picture's own Exposure,
        // which the film has already.
        let mut same = edit.clone();
        same.adjustments[0].look.color.saturation = 0.5;
        same.adjustments[0].look.detail.output_sharpen = 1.0;
        same.adjustments[0].name = "Sky".into();
        same.light.exposure = 1.0;
        assert_eq!(same.film_light(), Some(light.clone()));
        // A range mask reads the picture at it.
        same.adjustments[0].mask.components[0].shape = mask::Shape::LUMINANCE;
        assert_eq!(same.film_light().unwrap().exposure, 1.0);

        for change in [
            |e: &mut Edit| e.adjustments[0].look.light.exposure = -1.0,
            |e: &mut Edit| e.adjustments[0].look.light.tone.shadows = 1.0,
            |e: &mut Edit| e.light.tone.shadows = 1.0,
            |e: &mut Edit| e.adjustments[0].opacity = 0.5,
            |e: &mut Edit| e.adjustments[0].mask.invert = true,
            |e: &mut Edit| {
                e.adjustments[0].look.white_balance = LocalWhite::Relative {
                    mired: 20.0,
                    tint: 0.0,
                }
            },
            |e: &mut Edit| e.adjustments[0].look.detail.dehaze = 0.5,
            |e: &mut Edit| e.adjustments[0].look.detail.sharpen = -0.5,
            |e: &mut Edit| e.vignette.amount = -0.5,
            |e: &mut Edit| e.geometry.angle = 2.0,
        ] {
            let mut moved = edit.clone();
            change(&mut moved);
            assert_ne!(moved.film_light(), Some(light.clone()));
        }

        // Off, at nothing, or on the picture as shown, there is none.
        edit.vignette.place = vignette::Place::Display;
        assert_eq!(edit.film_light().unwrap().vignette, None);
        for off in [
            |e: &mut Edit| e.adjustments[0].enabled = false,
            |e: &mut Edit| e.adjustments[0].opacity = 0.0,
            |e: &mut Edit| e.adjustments[0].look.light.enabled = false,
            |e: &mut Edit| e.adjustments[0].look.light.exposure = f32::NAN,
        ] {
            let mut none = edit.clone();
            off(&mut none);
            assert_eq!(none.film_light(), None);
        }
    }

    /// Each of the six tone sliders alone is a film's to take, the
    /// picture's own and a mask's: not with its Light section off, nor
    /// one that is not a number.
    #[test]
    fn the_tone_sliders_are_the_films() {
        let mut edit = masked();
        edit.tone_before_film = true;
        edit.light.tone.shadows = 1.0;
        assert!(edit.film_light().is_none() && !edit.film_takes_tone());
        edit.light.tone.shadows = 0.0;
        edit.film.enabled = true;
        edit.film.negative = "n".into();
        edit.film.paper = "p".into();
        let sliders: [fn(&mut Tone, f32); 6] = [
            |t, v| t.contrast = 1.0 + v,
            |t, v| t.highlights = v,
            |t, v| t.midtones = v,
            |t, v| t.shadows = v,
            |t, v| t.whites = v,
            |t, v| t.blacks = v,
        ];
        let owners: [fn(&mut Edit) -> &mut Light; 2] =
            [|e| &mut e.light, |e| &mut e.adjustments[0].look.light];
        for of in owners {
            for set in sliders {
                let mut on = edit.clone();
                set(&mut of(&mut on).tone, 0.2);
                assert!(on.film_light().is_some_and(|l| l.tones()));
                assert!(on.film_takes_tone());
                let mut old = on.clone();
                old.tone_before_film = false;
                assert!(old.film_light().is_none() && !old.film_takes_tone());
                of(&mut on).enabled = false;
                assert_eq!(on.film_light(), None, "the section off");
                let mut none = edit.clone();
                set(&mut of(&mut none).tone, f32::NAN);
                assert_eq!(none.film_light(), None, "not a number");
            }
        }
        // A mask's light with no tone asks nothing of the regions.
        edit.adjustments[0].look.light.exposure = 1.0;
        assert!(edit.film_light().is_some_and(|l| !l.tones()));
        assert!(!edit.film_takes_tone());
        edit.light.tone.whites = 0.5;
        assert!(edit.film_light().is_some_and(|l| !l.tone_alone()));
        edit.adjustments.clear();
        assert!(edit.film_light().is_some_and(|l| l.tone_alone()));
        edit.vignette.enabled = true;
        edit.vignette.amount = -1.0;
        assert!(edit.film_light().is_some_and(|l| !l.tone_alone()));
    }

    /// A mask's Detail alone is a film's to take: not with its section
    /// off, nor its Output sharpen, nor a Sharpen under zero where the
    /// picture has none to take off.
    #[test]
    fn a_masks_detail_is_the_films() {
        let mut edit = masked();
        edit.film.enabled = true;
        edit.film.negative = "n".into();
        edit.film.paper = "p".into();
        let with = |change: &dyn Fn(&mut Edit)| {
            let mut e = edit.clone();
            change(&mut e);
            e.film_light()
        };
        assert_eq!(with(&|_| {}), None);
        for on in [
            |d: &mut Detail| d.texture = 0.5,
            |d: &mut Detail| d.clarity = 0.5,
            |d: &mut Detail| d.structure = 0.5,
            |d: &mut Detail| d.dehaze = 0.5,
            |d: &mut Detail| d.sharpen = 0.5,
        ] {
            assert!(with(&|e| on(&mut e.adjustments[0].look.detail)).is_some());
            let off = with(&|e| {
                on(&mut e.adjustments[0].look.detail);
                e.adjustments[0].look.detail.enabled = false;
            });
            assert_eq!(off, None);
        }
        assert_eq!(
            with(&|e| e.adjustments[0].look.detail.output_sharpen = 1.0),
            None
        );
        assert_eq!(
            with(&|e| e.adjustments[0].look.detail.dehaze = f32::NAN),
            None
        );
        let softened = |sharpened: bool| {
            with(&|e| {
                e.sharpen.enabled = sharpened;
                e.adjustments[0].look.detail.sharpen = -0.5;
            })
        };
        assert!(softened(true).is_some());
        assert_eq!(softened(false), None);
    }

    /// The light's version is in the key of an edit whose film takes
    /// some, or whose masks over the print read the picture, and moves
    /// no other film's.
    #[test]
    fn only_a_film_with_such_light_is_keyed_by_it() {
        let mut edit = masked();
        edit.film.enabled = true;
        edit.film.negative = "n".into();
        edit.film.paper = "p".into();
        edit.adjustments[0].look.color.saturation = 0.5;
        edit.light.tone.shadows = 1.0;
        edit.tone_before_film = true;
        assert!(
            !edit.film_reads_masks(),
            "the picture's own tone has its own"
        );
        assert!(edit.film_takes_tone());
        let mut ranged = edit.clone();
        ranged.adjustments[0].mask.components[0].shape = mask::Shape::LUMINANCE;
        assert!(ranged.film_reads_masks());
        let mut lit = edit.clone();
        lit.adjustments[0].look.light.exposure = 1.0;
        assert!(lit.film_reads_masks());
        lit.film.enabled = false;
        assert!(!lit.film_reads_masks());
        let mut toned = edit.clone();
        toned.adjustments[0].look.light.tone.shadows = 1.0;
        assert!(toned.film_reads_masks());
        // With the sliders on the print they are no light of the film's.
        toned.tone_before_film = false;
        assert!(!toned.film_reads_masks() && !toned.film_takes_tone());
    }
}
