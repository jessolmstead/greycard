//! Which side of a film the tone sliders act on. Contrast, Shadows,
//! Midtones, Highlights, Whites, and Blacks, the picture's own and the
//! masks', shape the scene before the film ([`crate::FilmLight`]). Before
//! 0.16.0 they shaped the film's print, and an edit made then keeps its
//! look: it holds no [`Edit::tone_before_film`], and is rendered as it
//! was.
//!
//! Such an edit goes over when one of the six moves, by hand, by Auto,
//! by a preset, or by a paste, all six at once, and by nothing else: not
//! by the film's own controls, the Exposure, a mask's shape or Opacity,
//! nor by the Film, the Light section, or a mask switched off and on. A
//! mask duplicated in the picture moves no slider and keeps it too. An
//! undo goes back to the state before, and to its look.

use crate::{Adjustment, Edit, Tone};

/// The tone sliders `a` has: none for a quick brush nothing was painted
/// with yet, which goes again if nothing is.
fn tone_of(a: &Adjustment) -> Tone {
    match &a.quick_brush {
        Some(brush) if brush.fresh => Tone::default(),
        _ => a.look.light.tone,
    }
}

/// The order an edit had before settings were laid on it, for what lays
/// them in place ([`crate::Preset::apply`]).
pub(crate) struct ToneOrder {
    before_film: bool,
    had: bool,
}

impl ToneOrder {
    pub(crate) fn of(edit: &Edit) -> Self {
        Self {
            before_film: edit.tone_before_film,
            had: edit.has_tone_order(),
        }
    }

    /// Settle `edit`'s order after the change, `moved` whether it set a
    /// tone slider.
    pub(crate) fn settle(self, edit: &mut Edit, moved: bool) {
        edit.tone_before_film = self.before_film || !self.had || moved;
        edit.tidy_tone_order();
    }
}

impl Edit {
    /// Whether a tone slider is set, the picture's own or a mask's,
    /// whatever is switched off over it.
    fn sets_tone(&self) -> bool {
        let set = |t: Tone| t != Tone::default();
        set(self.light.tone) || self.adjustments.iter().any(|a| set(tone_of(a)))
    }

    /// Whether a film was chosen and a tone slider is set: what makes
    /// their order mean something.
    fn has_tone_order(&self) -> bool {
        self.film.chosen() && self.sets_tone()
    }

    /// Whether the tone sliders act on the film's print and not on the
    /// scene before it: the film acts, and the edit was made while they
    /// did.
    pub fn tone_on_print(&self) -> bool {
        self.film.acts() && !self.tone_before_film && self.sets_tone()
    }

    /// The marker taken off where it says nothing, so two edits that are
    /// otherwise the same are the same.
    pub(crate) fn tidy_tone_order(&mut self) {
        self.tone_before_film &= self.has_tone_order();
    }

    /// Settle the tone sliders' order after a change to the edit: `was`
    /// is it before. They go before the film where one of them moved, a
    /// mask that came with one included (a quick brush's first stroke),
    /// and where there was no order before (the first film, the first
    /// slider); otherwise the order is `was`'s.
    pub fn settle_tone_order(&mut self, was: &Edit) {
        let moved = self.tone_moved(was);
        ToneOrder::of(was).settle(self, moved);
    }

    /// The order of a state Compress history makes of the settings of
    /// `run`, which stands for the one at `at` there: that of a state of
    /// the run with these tone sliders, the same in everything if there is
    /// one, else the first. Where there is none, that of the nearest before
    /// it, or after.
    pub(crate) fn take_tone_order_in(&mut self, run: &[&Edit], at: usize) {
        let ordered = |s: &&&Edit| s.has_tone_order();
        let alike =
            || (run.iter().filter(ordered)).filter(|s| !self.tone_moved(s) && !s.tone_moved(self));
        let from = alike()
            .find(|s| crate::setting::moved(s, self).is_empty())
            .or_else(|| alike().next())
            .or_else(|| run[..=at].iter().rev().find(ordered))
            .or_else(|| run[at..].iter().find(ordered));
        self.tone_before_film = from.is_none_or(|s| s.tone_before_film);
        self.tidy_tone_order();
    }

    /// The tone sliders of `from`, the picture's and its masks', and their
    /// order, onto the same masks here.
    pub fn take_tones(&mut self, from: &Edit) {
        self.light.tone = from.light.tone;
        for a in &mut self.adjustments {
            if let Some(b) = from.adjustments.iter().find(|b| b.id == a.id) {
                a.look.light.tone = b.look.light.tone;
            }
        }
        self.tone_before_film = from.tone_before_film;
    }

    /// Whether a tone slider is not where `was` has it: the picture's
    /// own, or a mask's. A mask taken out moves none.
    fn tone_moved(&self, was: &Edit) -> bool {
        self.light.tone != was.light.tone
            || self.adjustments.iter().any(|a| {
                let before = was.adjustments.iter().find(|b| b.id == a.id);
                tone_of(a) != before.map_or_else(Tone::default, tone_of)
            })
    }

    /// `from`'s order, for an edit made of `from`'s settings that is to
    /// look as it does.
    pub(crate) fn take_tone_order(&mut self, from: &Edit) {
        self.tone_before_film = from.tone_before_film;
        self.tidy_tone_order();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Adjustment, Line, Preset, Section, Sidecar, levels, mask, overlay_changes, preset::Part,
        setting,
    };

    fn film(edit: &mut Edit) {
        edit.film.enabled = true;
        edit.film.negative = "n".into();
        edit.film.paper = "p".into();
    }

    /// An edit as 0.15.0 left it: a film, a tone slider of the picture's
    /// and one of a mask's, and no marker.
    fn old() -> Edit {
        let mut edit = Edit::default();
        film(&mut edit);
        edit.light.tone.contrast = 1.3;
        edit.adjustments.push(Adjustment {
            id: 4,
            mask: mask::Mask {
                components: vec![mask::Component::default()],
                ..Default::default()
            },
            ..Default::default()
        });
        edit.adjustments[0].look.light.tone.shadows = 0.5;
        assert!(edit.tone_on_print());
        edit
    }

    /// `was` after `change`, settled as the panel settles it.
    fn after(was: &Edit, change: impl FnOnce(&mut Edit)) -> Edit {
        let mut now = was.clone();
        change(&mut now);
        now.settle_tone_order(was);
        now
    }

    type Change = fn(&mut Edit);

    /// Each of the six, the picture's or a mask's, takes an old edit's
    /// sliders before the film, and nothing else does.
    #[test]
    fn an_old_edit_goes_over_at_a_tone_slider_and_at_nothing_else() {
        let was = old();
        let moves: [fn(&mut Tone); 6] = [
            |t| t.contrast = 1.1,
            |t| t.highlights = -0.4,
            |t| t.midtones = 0.4,
            |t| t.shadows = 0.7,
            |t| t.whites = 0.4,
            |t| t.blacks = 0.4,
        ];
        for set in moves {
            let own = after(&was, |e| set(&mut e.light.tone));
            assert!(own.tone_before_film && !own.tone_on_print());
            let mask = after(&was, |e| set(&mut e.adjustments[0].look.light.tone));
            assert!(mask.tone_before_film);
        }
        let added = after(&was, |e| {
            let mut a = e.adjustments[0].clone();
            a.id = 9;
            e.adjustments.push(a);
        });
        assert!(added.tone_before_film, "a mask that came with a slider set");
        let others: [Change; 17] = [
            |e| e.light.exposure = 0.5,
            |e| e.light.enabled = false,
            |e| e.film.enabled = false,
            |e| e.film.exposure = 0.5,
            |e| e.film.negative = "other".into(),
            |e| e.film.paper = "other".into(),
            |e| e.film.paper_white = 0.5,
            |e| e.curves.enabled = false,
            |e| e.geometry.angle = 2.0,
            |e| e.white_balance = crate::WhiteBalance::default(),
            |e| e.adjustments[0].enabled = false,
            |e| e.adjustments[0].opacity = 0.5,
            |e| e.adjustments[0].mask.invert = true,
            |e| e.adjustments[0].look.light.exposure = 1.0,
            |e| e.adjustments.clear(),
            |e| {
                e.adjustments.push(Adjustment {
                    id: 9,
                    ..Default::default()
                })
            },
            |e| e.vignette.amount = -1.0,
        ];
        for (i, change) in others.into_iter().enumerate() {
            let same = after(&was, change);
            assert!(!same.tone_before_film, "change {i}");
        }
    }

    /// A quick brush with a tone slider takes an old edit over at its
    /// first stroke, and not as it is taken up, to be put down unused.
    #[test]
    fn a_quick_brush_counts_from_its_first_stroke() {
        let was = old();
        let taken_up = after(&was, |e| {
            let mut a = e.adjustments[0].clone();
            a.id = 9;
            a.mask.components.clear();
            a.quick_brush = Some(crate::brush::QuickBrush {
                fresh: true,
                ..Default::default()
            });
            e.adjustments.push(a);
        });
        assert!(!taken_up.tone_before_film);
        let painted = after(&taken_up, |e| {
            e.adjustments[1].quick_brush.as_mut().unwrap().fresh = false;
        });
        assert!(painted.tone_before_film);
    }

    /// The film or the Light section off and on again keeps the order.
    #[test]
    fn a_switch_off_and_on_keeps_the_order() {
        for was in [old(), after(&old(), |e| e.light.tone.whites = 0.3)] {
            for toggle in [
                |e: &mut Edit, on: bool| e.film.enabled = on,
                |e: &mut Edit, on: bool| e.light.enabled = on,
                |e: &mut Edit, on: bool| e.adjustments[0].enabled = on,
            ] {
                let off = after(&was, |e| toggle(e, false));
                assert_eq!(after(&off, |e| toggle(e, true)), was);
            }
        }
    }

    /// A new edit has them before the film, whichever came first, and
    /// says so only while it has both.
    #[test]
    fn a_new_edit_has_its_sliders_before_the_film() {
        let plain = Edit::default();
        let toned = after(&plain, |e| e.light.tone.shadows = 0.5);
        assert!(!toned.tone_before_film, "no film to come before");
        let filmed = after(&plain, film);
        assert!(!filmed.tone_before_film, "no slider to come before it");
        let both = after(&toned, film);
        assert!(both.tone_before_film);
        assert_eq!(after(&filmed, |e| e.light.tone.shadows = 0.5), both);
        assert_eq!(after(&both, |e| e.light.tone.shadows = 0.0), filmed);
        assert_eq!(after(&both, |e| e.film = Default::default()), toned);
        // An old edit's sliders put back to nothing, and one moved again.
        let cleared = after(&old(), |e| {
            e.light.tone = Tone::default();
            e.adjustments.clear();
        });
        assert!(!cleared.tone_before_film);
        assert!(after(&cleared, |e| e.light.tone.blacks = 0.2).tone_before_film);
    }

    /// Settings laid on a frame have their tone sliders before its film,
    /// whichever order it or their own edit had; settings without one
    /// leave the order be.
    #[test]
    fn a_preset_brings_its_sliders_before_the_film() {
        let source = old();
        let whole = Preset::from_edit("p", &source, &[Section::Light, Section::Film]);
        assert!(whole.applied(&Edit::default()).tone_before_film);
        assert!(whole.applied(&source).tone_before_film);
        let masks = Preset::from_edit("p", &source, &[Section::Adjustments]);
        assert!(masks.applied(&source).tone_before_film);
        assert!(!masks.applied(&Edit::default()).tone_before_film, "no film");
        // A mask pasted to join the picture's: not where it is there already.
        let mask = Preset::of_mask(&source, 4);
        assert_eq!(mask.applied(&source), source);
        let mut other = source.clone();
        other.adjustments.clear();
        assert!(other.tone_on_print() && mask.applied(&other).tone_before_film);
        let part = |part: Part| {
            let choice = crate::preset::Choice {
                parts: vec![part],
                ..crate::preset::Choice::whole(&[])
            };
            Preset::from_choice("p", &source, &choice)
        };
        assert!(part(Part::LightWhites).applied(&source).tone_before_film);
        assert!(!part(Part::LightExposure).applied(&source).tone_before_film);
        for section in [Section::Film, Section::Color, Section::Crop] {
            let p = Preset::from_edit("p", &Edit::default(), &[section]);
            assert!(!p.applied(&source).tone_before_film, "{section:?}");
        }
        // A film laid on a frame that had none.
        let film = Preset::from_edit("p", &source, &[Section::Film]);
        let toned = after(&Edit::default(), |e| e.light.tone.shadows = 0.5);
        assert!(film.applied(&toned).tone_before_film);
    }

    /// A control moved in culling settles the order of the frame it goes
    /// over, and not that of the edit the panel last held.
    #[test]
    fn a_control_over_a_frame_settles_that_frames_order() {
        let frame = old();
        let before = after(&frame, |e| e.light.tone.whites = 0.3);
        let exposed = after(&before, |e| e.light.exposure = 0.5);
        let kept = overlay_changes(&before, &exposed, &frame).unwrap();
        assert!(kept.tone_on_print());
        let toned = after(&before, |e| e.light.tone.whites = 0.6);
        let moved = overlay_changes(&before, &toned, &frame).unwrap();
        assert!(moved.tone_before_film);
    }

    /// A slider's first move is one step, named by the slider, and an
    /// undo of it is the old edit again, to the key. A state with nothing
    /// for the marker to say is recorded without it.
    #[test]
    fn a_step_over_the_order_is_one_and_an_undo_takes_it_back() {
        let was = old();
        let now = after(&was, |e| e.light.tone.contrast = 1.5);
        let moved: Vec<_> = setting::moved(&was, &now)
            .iter()
            .map(setting::Setting::path)
            .collect();
        assert_eq!(moved, ["light/tone/contrast"]);
        let mut sidecar = Sidecar::default();
        assert!(sidecar.record(was.clone()));
        assert!(sidecar.record(now.clone()));
        assert!(sidecar.undo());
        assert_eq!(*sidecar.current(), was);
        assert!(sidecar.redo());
        assert_eq!(*sidecar.current(), now);

        // Moved and brought back, it still says what changed.
        let back = after(&now, |e| e.light.tone.contrast = 1.3);
        assert!(back.tone_before_film);
        assert_ne!(crate::history::describe(&was, &back, &[]), "No change");

        let mut line = Line::default();
        let mut bare = now.clone();
        bare.film = Default::default();
        assert!(line.record(bare, 0));
        assert!(!line.current().tone_before_film);
    }

    /// The states Compress history makes again have the order they had:
    /// an older build's history gets no marker, and one that goes over in
    /// a run does so where it did.
    #[test]
    fn a_compressed_history_keeps_each_states_order() {
        type Step = (bool, Change);
        let on: Change = film;
        let off: Change = |e| e.film = Default::default();
        let step = |e: &mut Edit, (new, change): Step| {
            let was = e.clone();
            change(e);
            e.settle_tone_order(&was);
            e.tone_before_film &= new;
        };
        let whites: Change = |e| e.light.tone.whites = 0.3;
        let (ev1, ev2): (Change, Change) = (|e| e.light.exposure = 0.1, |e| e.light.exposure = 0.2);
        let (c1, c2): (Change, Change) = (
            |e| e.light.tone.contrast = 1.2,
            |e| e.light.tone.contrast = 1.1,
        );
        let runs: [&[Step]; 5] = [
            &[
                (false, on),
                (false, c1),
                (false, c2),
                (false, ev1),
                (false, ev2),
            ],
            &[
                (false, whites),
                (false, on),
                (true, c1),
                (true, ev1),
                (true, c2),
            ],
            &[
                (false, c1),
                (false, whites),
                (false, c2),
                (false, on),
                (true, ev1),
                (true, ev2),
            ],
            &[
                (false, whites),
                (false, on),
                (false, ev1),
                (false, ev2),
                (false, off),
            ],
            &[(true, on), (true, c1), (true, ev1), (true, c2), (true, ev2)],
        ];
        for (n, steps) in runs.into_iter().enumerate() {
            let mut line = Sidecar::default();
            let mut edit = Edit::default();
            let mut had = vec![edit.clone()];
            for s in steps {
                step(&mut edit, *s);
                line.record(edit.clone());
                had.push(line.current().clone());
            }
            assert!(line.compress_history(&[]), "{n}");
            let (mut met, mut marked) = (0, false);
            for s in line.history.iter().map(|s| &s.edit).chain([line.current()]) {
                marked |= s.tone_before_film;
                let was: Vec<_> = (had.iter())
                    .filter(|h| setting::moved(h, s).is_empty())
                    .collect();
                met += was.len();
                let same = |h: &&Edit| h.tone_before_film == s.tone_before_film;
                assert!(was.is_empty() || was.iter().any(same), "{n}: {s:?}");
            }
            assert!(met >= 3, "{n}");
            assert_eq!(marked, had.iter().any(|h| h.tone_before_film), "{n}");
        }
    }

    /// A state made of settings no state of the run had together is as the
    /// one it stands for, or the nearest with an order.
    #[test]
    fn a_state_no_one_had_takes_the_order_of_its_neighbour() {
        let was = old();
        let now = after(&was, |e| e.light.tone.whites = 0.4);
        let bare = Edit::default();
        let order = |run: &[&Edit], at: usize| {
            let mut made = old();
            made.light.tone.blacks = 0.2;
            made.take_tone_order_in(run, at);
            made.tone_before_film
        };
        assert!(!order(&[&was, &now], 0) && order(&[&was, &now], 1));
        assert!(!order(&[&was, &bare, &now], 1), "the one before");
        assert!(order(&[&bare, &bare, &now], 1), "the one after");
        assert!(order(&[&bare], 0), "none");
    }

    /// An edit from before the marker reads, keys, and is written as it
    /// was; one with it is held from a build that would drop it.
    #[test]
    fn the_marker_is_written_only_when_set_and_holds_its_level() {
        let was = old();
        assert!(!was.to_json().contains("tone_before_film"));
        assert_eq!(Edit::from_json(&was.to_json()).unwrap(), was);
        let now = after(&was, |e| e.light.tone.contrast = 1.5);
        assert_eq!(Edit::from_json(&now.to_json()).unwrap(), now);
        assert!(levels::write_floor([&was]) < levels::TONE_BEFORE_FILM_LEVEL);
        assert_eq!(levels::write_floor([&now]), levels::TONE_BEFORE_FILM_LEVEL);
    }
}
