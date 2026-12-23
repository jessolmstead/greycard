//! Develop's tabs as the user arranges them on Settings, Editing,
//! DEVELOP TABS: the sections hidden on Edit and on Effects.
//!
//! What is hidden is the panel's alone, as the order is (`order`): a
//! hidden section's values still develop, and presets, pastes, and
//! sidecars still set them. So nothing hidden ever hides an edit: a
//! hidden section that holds one no tab on show draws is drawn all the
//! same, faded and marked Hidden (`section_ghost`), and gone again once
//! the edit is undone. Favorites draws every section starred for it,
//! hidden or not, so one starred needs no marking.
//!
//! One section stack in app.slint draws Edit, Masks, Effects, Film,
//! and Favorites, and each picture section in it asks `shows`, which
//! asks here (`section-shown`). Each change moves `panels-epoch`, so
//! the window asks again. A slot left empty keeps its place in the
//! order, so a drag on the tab still names the places the order holds.
//!
//! Film's two sections are the negative's conversion and the print,
//! which every frame needs, so they are never hidden; nor are Crop's,
//! Masks', or Retouch's, which are tools on the picture.

use std::cell::RefCell;
use std::collections::BTreeMap;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{App, TabRow, TabSectionRow, tr};

/// A picture section that can be hidden: its name in the order and the
/// slots, the built-in view it belongs to, and its title's words.
pub(crate) struct Section {
    pub(crate) id: &'static str,
    pub(crate) view: &'static str,
    pub(crate) name: fn() -> String,
}

/// Every section that can be hidden, in its view's first order: Edit's,
/// then Effects'.
pub(crate) const SECTIONS: &[Section] = &[
    Section {
        id: "look",
        view: "develop",
        name: || tr!("Look"),
    },
    Section {
        id: "white-balance",
        view: "develop",
        name: || tr!("White balance"),
    },
    Section {
        id: "camera",
        view: "develop",
        name: || tr!("Camera profile"),
    },
    Section {
        id: "light",
        view: "develop",
        name: || tr!("Light"),
    },
    Section {
        id: "color",
        view: "develop",
        name: || tr!("Color"),
    },
    Section {
        id: "curves",
        view: "develop",
        name: || tr!("Curves"),
    },
    Section {
        id: "mixer",
        view: "develop",
        name: || tr!("Color mixer"),
    },
    Section {
        id: "black-and-white",
        view: "develop",
        name: || tr!("Black and white"),
    },
    Section {
        id: "grading",
        view: "develop",
        name: || tr!("Color grading"),
    },
    Section {
        id: "tint",
        view: "develop",
        name: || tr!("Color tint"),
    },
    Section {
        id: "noise",
        view: "develop",
        name: || tr!("Noise"),
    },
    Section {
        id: "lens",
        view: "develop",
        name: || tr!("Lens"),
    },
    Section {
        id: "detail",
        view: "develop",
        name: || tr!("Detail"),
    },
    Section {
        id: "sharpen",
        view: "develop",
        name: || tr!("Sharpen"),
    },
    Section {
        id: "output-sharpen",
        view: "develop",
        name: || tr!("Output sharpen"),
    },
    Section {
        id: "proof",
        view: "develop",
        name: || tr!("Soft proof"),
    },
    Section {
        id: "monitor",
        view: "develop",
        name: || tr!("Monitor"),
    },
    Section {
        id: "demosaic",
        view: "develop",
        name: || tr!("Demosaic"),
    },
    Section {
        id: "vignette",
        view: "effects",
        name: || tr!("Vignette"),
    },
    Section {
        id: "grain",
        view: "effects",
        name: || tr!("Grain"),
    },
    Section {
        id: "bloom",
        view: "effects",
        name: || tr!("Bloom"),
    },
    Section {
        id: "halation",
        view: "effects",
        name: || tr!("Halation"),
    },
    Section {
        id: "diffusion",
        view: "effects",
        name: || tr!("Diffusion"),
    },
    Section {
        id: "lens-blur",
        view: "effects",
        name: || tr!("Lens blur"),
    },
];

/// The built-in tabs whose sections can be hidden, by tool id, and the
/// view their sections are in.
const HIDEABLE: &[(&str, &str)] = &[("edit", "develop"), ("effects", "effects")];

/// What the user has hidden, as the settings keep it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Layout {
    /// A built-in view's hidden sections, by view.
    pub(crate) hidden_sections: BTreeMap<String, Vec<String>>,
}

impl Layout {
    pub(crate) fn from_settings(s: &crate::settings::Settings) -> Self {
        let mut layout = Self {
            hidden_sections: s.hidden_sections.clone(),
        };
        layout.tidy();
        layout
    }

    /// Names no hideable section has any more, and repeats, left out;
    /// a view left with none dropped.
    pub(crate) fn tidy(&mut self) {
        for (view, names) in self.hidden_sections.iter_mut() {
            let mut kept: Vec<String> = Vec::new();
            for n in names.drain(..) {
                if SECTIONS.iter().any(|s| s.id == n && s.view == view) && !kept.contains(&n) {
                    kept.push(n);
                }
            }
            *names = kept;
        }
        self.hidden_sections
            .retain(|view, names| !names.is_empty() && HIDEABLE.iter().any(|(_, v)| v == view));
    }

    pub(crate) fn section_shown(&self, view: &str, section: &str) -> bool {
        !self
            .hidden_sections
            .get(view)
            .is_some_and(|names| names.iter().any(|n| n == section))
    }

    /// Whether `view`'s `section`, which holds an edit or an armed
    /// dropper when `held`, is drawn though hidden: no tab on show
    /// draws it otherwise, as Favorites would when it is `starred`.
    pub(crate) fn section_ghost(
        &self,
        view: &str,
        section: &str,
        held: bool,
        starred: bool,
    ) -> bool {
        held && !starred && !self.section_shown(view, section)
    }

    /// `section` switched on or off in built-in tab `tab`, by tool id.
    /// Whether that changed anything: false for a tab or a section that
    /// cannot be hidden, and for one already so.
    pub(crate) fn set_section(&mut self, tab: &str, section: &str, on: bool) -> bool {
        let Some((_, view)) = HIDEABLE.iter().find(|(t, _)| *t == tab) else {
            return false;
        };
        if !SECTIONS.iter().any(|s| s.id == section && s.view == *view)
            || self.section_shown(view, section) == on
        {
            return false;
        }
        let names = self.hidden_sections.entry(view.to_string()).or_default();
        if on {
            names.retain(|n| n != section);
        } else {
            names.push(section.to_string());
        }
        self.hidden_sections.retain(|_, names| !names.is_empty());
        true
    }
}

thread_local! {
    static LAYOUT: RefCell<Layout> = RefCell::new(Layout::default());
}

pub(crate) fn with<R>(f: impl FnOnce(&Layout) -> R) -> R {
    LAYOUT.with(|l| f(&l.borrow()))
}

/// Whether `section` holds an edit, by the resets the window shows.
fn changed(resets: &crate::SectionResets, section: &str) -> bool {
    match section {
        "look" => resets.look,
        "white-balance" => resets.white_balance,
        "camera" => resets.camera,
        "light" => resets.light,
        "color" => resets.color,
        "curves" => resets.curves,
        "mixer" => resets.mixer,
        "black-and-white" => resets.black_and_white,
        "grading" => resets.grading,
        "tint" => resets.tint,
        "detail" => resets.detail,
        "noise" => resets.noise,
        "lens" => resets.lens,
        "sharpen" => resets.sharpen,
        "output-sharpen" => resets.output_sharpen,
        "demosaic" => resets.demosaic,
        "vignette" => resets.vignette,
        "grain" => resets.grain,
        "bloom" => resets.bloom,
        "halation" => resets.halation,
        "diffusion" => resets.diffusion,
        "lens-blur" => resets.lens_blur,
        _ => false,
    }
}

/// DEVELOP TABS' rows: each tab whose sections can be hidden, by the
/// tool strip's name and icon for it.
fn tab_rows() -> Vec<TabRow> {
    HIDEABLE
        .iter()
        .filter_map(|(id, _)| {
            let tool = crate::sidebars::DEVELOP_TOOLS
                .iter()
                .find(|t| t.id == *id)?;
            Some(TabRow {
                id: SharedString::from(*id),
                name: (tool.name)().into(),
                icon: slint::Image::load_from_svg_data(tool.icon).unwrap_or_default(),
            })
        })
        .collect()
}

/// How many columns DEVELOP TABS lists a tab's sections in.
const COLUMNS: usize = 3;

/// The sections of tab `tab` listed under it, each on or off, in
/// columns that read down in the tab's first order, the last column
/// the shortest.
fn section_rows(layout: &Layout, tab: &str) -> Vec<TabSectionRow> {
    let Some((_, view)) = HIDEABLE.iter().find(|(t, _)| *t == tab) else {
        return Vec::new();
    };
    let sections: Vec<&Section> = SECTIONS.iter().filter(|s| s.view == *view).collect();
    let per = sections.len().div_ceil(COLUMNS).max(1);
    sections
        .iter()
        .enumerate()
        .map(|(i, s)| TabSectionRow {
            id: s.id.into(),
            name: (s.name)().into(),
            on: layout.section_shown(view, s.id),
            col: i32::try_from(i / per).unwrap_or(0),
        })
        .collect()
}

/// DEVELOP TABS' sections drawn again, and the window asked again
/// what each tab shows.
fn show_all(app: &App) {
    let tab = app.get_tab_editing().to_string();
    let rows = with(|l| section_rows(l, &tab));
    app.set_tab_sections(ModelRc::new(VecModel::from(rows)));
    app.set_panels_epoch(app.get_panels_epoch().wrapping_add(1));
}

/// The layout changed by `f`, and, when it did, written to the
/// settings and shown.
fn change(app: &App, f: impl FnOnce(&mut Layout) -> bool) -> bool {
    let changed = LAYOUT.with(|l| f(&mut l.borrow_mut()));
    if !changed {
        return false;
    }
    let layout = with(Layout::clone);
    tracing::info!("tabs: hidden sections {:?}", layout.hidden_sections);
    crate::settings::Settings::change(|s| s.hidden_sections = layout.hidden_sections);
    show_all(app);
    true
}

/// Whether `section` holds something the panel must show: an edit, by
/// the resets the window gives, or its dropper armed, whose button
/// stays on the panel while it is (`viewport::dropper_on_tab`); and
/// whether it is starred, so Favorites shows it.
fn held(app: &App, section: &str, resets: &crate::SectionResets) -> (bool, bool) {
    let picking = crate::panel::viewport::dropper_section(&app.get_picking()) == Some(section);
    (
        changed(resets, section) || picking,
        crate::panel::order::is_favorite(app, section),
    )
}

/// Whether `view`'s `section` is drawn on its own tab: shown, or hidden
/// but holding something.
fn drawn(app: &App, view: &str, section: &str, resets: &crate::SectionResets) -> bool {
    let (held, starred) = held(app, section, resets);
    with(|l| l.section_shown(view, section) || l.section_ghost(view, section, held, starred))
}

/// Whether a section of a built-in view is on show, and whether it is
/// on show only for what it holds.
fn answer_sections(app: &App) {
    let weak = app.as_weak();
    app.on_section_shown(move |view, section, _epoch, resets| {
        weak.upgrade()
            .is_none_or(|app| drawn(&app, &view, &section, &resets))
    });
    let weak = app.as_weak();
    app.on_section_ghost(move |view, section, _epoch, resets| {
        let Some(app) = weak.upgrade() else {
            return false;
        };
        let (held, starred) = held(&app, &section, &resets);
        with(|l| l.section_ghost(&view, &section, held, starred))
    });
}

/// `section` hidden on tab `tab`: if the panel shows that tab and the
/// section is gone from it, what it held there is let go, as when
/// Favorites loses one.
fn hidden_now(app: &App, tab: &str, section: &str) {
    let Some((_, view)) = HIDEABLE.iter().find(|(t, _)| *t == tab) else {
        return;
    };
    let shown = match *view {
        "develop" => "Develop",
        _ => "Effects",
    };
    if app.get_panel_tab() == shown && !drawn(app, view, section, &app.get_section_resets()) {
        crate::panel::viewport::section_gone(app, section);
    }
}

/// The hidden sections the settings keep, put on the window.
pub(crate) fn show(app: &App, settings: &crate::settings::Settings) {
    // Answered from the first frame drawn, before `install`: unset,
    // the callback says false and every section would be hidden.
    answer_sections(app);
    let layout = Layout::from_settings(settings);
    LAYOUT.with(|l| *l.borrow_mut() = layout);
    app.set_tab_rows(ModelRc::new(VecModel::from(tab_rows())));
    show_all(app);
}

pub(crate) fn install(app: &App) {
    answer_sections(app);
    let weak = app.as_weak();
    app.on_tab_edit(move |id| {
        let Some(app) = weak.upgrade() else { return };
        // A second press puts the list away.
        let open = if app.get_tab_editing() == id {
            SharedString::new()
        } else {
            id
        };
        app.set_tab_editing(open);
        show_all(&app);
    });
    let weak = app.as_weak();
    app.on_tab_section_changed(move |tab, section, on| {
        if let Some(app) = weak.upgrade()
            && change(&app, |l| l.set_section(&tab, &section, on))
            && !on
        {
            hidden_now(&app, &tab, &section);
        }
    });
}

#[cfg(test)]
mod tests;
