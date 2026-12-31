//! Export groups refer to saved presets, independently of the sheet being inspected.

use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::sheet::{self, ExportPreset, NO_PRESET, Sheet};
use crate::{App, ExportTreeRow, Shared, State};

#[derive(Default)]
pub(crate) struct Tree {
    pub(crate) groups: BTreeMap<String, String>,
    checked: HashSet<String>,
    // Only for this session. The reserved key holds the one-off Custom sheet.
    drafts: BTreeMap<String, Sheet>,
    collapsed: HashSet<String>,
}

impl Tree {
    fn group(&self, name: &str) -> Option<&str> {
        self.groups
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    fn toggle(&mut self, name: &str, group: bool) {
        let keys = if group {
            self.groups
                .iter()
                .filter(|(_, g)| *g == name)
                .map(|(k, _)| k.clone())
                .collect::<Vec<_>>()
        } else {
            vec![name.to_ascii_lowercase()]
        };
        if keys.iter().all(|k| self.checked.contains(k)) {
            for key in keys {
                self.checked.remove(&key);
            }
        } else {
            self.checked.extend(keys);
        }
    }

    fn move_to(&mut self, target: Option<&str>, name: &str) {
        if !name.is_empty() && name.trim().is_empty() {
            return;
        }
        let name = name.trim();
        let name = self
            .groups
            .values()
            .find(|g| g.eq_ignore_ascii_case(name))
            .cloned()
            .unwrap_or_else(|| name.to_owned());
        self.collapsed.remove(&name);
        let mut assign = |key: &String| {
            if name.is_empty() {
                self.groups.remove(key);
            } else {
                self.groups.insert(key.clone(), name.clone());
            }
        };
        if let Some(target) = target {
            if !sheet::reserved(target) {
                assign(&target.to_ascii_lowercase());
            }
        } else {
            self.checked
                .iter()
                .filter(|key| !sheet::reserved(key))
                .for_each(assign);
        }
    }

    fn selected(&self, p: &ExportPreset) -> bool {
        self.checked.contains(&p.name.to_ascii_lowercase())
    }

    // The run follows the visible order, including the children of closed groups.
    fn ordered<'a>(&self, presets: &'a [ExportPreset]) -> Vec<&'a ExportPreset> {
        let mut rows: Vec<_> = presets
            .iter()
            .filter(|p| !sheet::reserved(&p.name))
            .collect();
        rows.sort_by_key(|p| (self.group(&p.name).is_none(), self.group(&p.name)));
        rows
    }

    pub(super) fn remember(&mut self, app: &App, presets: &[ExportPreset]) {
        let name = super::deliver::chosen_preset(app).unwrap_or_else(|| NO_PRESET.into());
        let current = super::deliver::read_sheet(app);
        let saved = sheet::find(presets, &name);
        let matches_saved = saved.is_some_and(|p| p.sheet.same(&current));
        // Loading a row into the editor also fires sheet change callbacks.
        // Only a different output for a checked row cancels a pending press.
        if self.checked.contains(&name.to_ascii_lowercase()) {
            let unchanged = match self.draft(&name) {
                Some(previous) => previous.same(&current),
                None if saved.is_some() => matches_saved,
                None => Sheet::default().same(&current),
            };
            if !unchanged {
                changed(app);
            }
        }
        if matches_saved {
            self.forget(&name);
        } else {
            self.drafts.insert(name.to_ascii_lowercase(), current);
        }
    }

    pub(super) fn forget(&mut self, name: &str) {
        self.drafts.remove(&name.to_ascii_lowercase());
    }

    pub(super) fn draft(&self, name: &str) -> Option<&Sheet> {
        self.drafts.get(&name.to_ascii_lowercase())
    }

    fn custom(&self) -> ExportPreset {
        ExportPreset {
            name: NO_PRESET.into(),
            sheet: self.draft(NO_PRESET).cloned().unwrap_or_default(),
        }
    }

    pub(super) fn batch(&self, presets: &[ExportPreset]) -> Vec<ExportPreset> {
        std::iter::once(&self.custom())
            .chain(self.ordered(presets))
            .filter(|p| self.selected(p))
            .map(|p| ExportPreset {
                name: p.name.clone(),
                sheet: self.draft(&p.name).unwrap_or(&p.sheet).clone(),
            })
            .collect()
    }

    fn preset_row(&self, p: &ExportPreset) -> ExportTreeRow {
        let draft = self.draft(&p.name);
        let sheet = draft.unwrap_or(&p.sheet);
        let settings = sheet.settings();
        let size = if settings.enlarges() {
            settings.enlarge.name().to_owned()
        } else {
            settings
                .long_edge
                .map_or_else(|| crate::i18n::text("Full"), |px| format!("{px} px"))
        };
        let detail = if matches!(sheet.format.as_str(), "JPEG" | "JPEG XL") {
            format!(
                "{} · {size} · {} {:.0}",
                sheet.format,
                crate::i18n::text("Quality"),
                sheet.quality
            )
        } else {
            format!("{} · {size}", sheet.format)
        };
        ExportTreeRow {
            name: p.name.as_str().into(),
            edited: !sheet::reserved(&p.name) && draft.is_some(),
            nested: self.group(&p.name).is_some(),
            state: if self.selected(p) { 2 } else { 0 },
            detail: detail.into(),
            ..Default::default()
        }
    }

    fn rows(&mut self, presets: &[ExportPreset]) -> Vec<ExportTreeRow> {
        let keys: HashSet<_> = presets
            .iter()
            .filter(|p| !sheet::reserved(&p.name))
            .map(|p| p.name.to_ascii_lowercase())
            .collect();
        self.checked
            .retain(|k| keys.contains(k) || (!keys.is_empty() && sheet::reserved(k)));
        self.groups.retain(|k, g| keys.contains(k) && !g.is_empty());
        // Older settings can contain several spellings of a single group.
        let mut spellings = BTreeMap::new();
        for group in self.groups.values_mut() {
            let first = spellings
                .entry(group.to_ascii_lowercase())
                .or_insert_with(|| group.clone());
            group.clone_from(first);
        }
        let ordered = self.ordered(presets);
        let mut rows = Vec::new();
        for part in ordered.chunk_by(|a, b| self.group(&a.name) == self.group(&b.name)) {
            let group = self.group(&part[0].name);
            if let Some(name) = group {
                let count = part.iter().filter(|p| self.selected(p)).count();
                let collapsed = self.collapsed.contains(name);
                rows.push(ExportTreeRow {
                    name: name.into(),
                    group: true,
                    collapsed,
                    detail: format!("{count}/{}", part.len()).into(),
                    state: if count == 0 {
                        0
                    } else if count == part.len() {
                        2
                    } else {
                        1
                    },
                    ..Default::default()
                });
                if collapsed {
                    continue;
                }
            }
            for p in part {
                rows.push(self.preset_row(p));
            }
        }
        rows
    }
}

// An edit, a different selection or a new press supersedes a pending
// submission, even if the folder is still being checked off-thread.
pub(super) fn changed(app: &App) {
    app.set_export_sheet_turn(app.get_export_sheet_turn().wrapping_add(1));
    app.set_export_tree_problem(Default::default());
}

pub(super) fn superseded(app: &App, turn: Option<i32>) -> bool {
    turn.is_some_and(|turn| !app.get_export_open() || app.get_export_sheet_turn() != turn)
}

// A slider can change on every pointer move. Only the active row's
// summary and edit mark can change, even if its group is folded.
pub(super) fn edited(st: &mut State, app: &App) {
    let work = &mut st.work;
    let tree = &mut work.export_tree;
    tree.remember(app, &work.export_presets);
    let Some(p) = sheet::find(&work.export_presets, &app.get_export_preset()) else {
        app.set_export_custom_row(tree.preset_row(&tree.custom()));
        return;
    };
    let shown = app.get_export_tree_rows();
    if let Some(i) = shown
        .iter()
        .position(|row| !row.group && row.name == p.name.as_str())
    {
        let row = tree.preset_row(p);
        if shown.row_data(i).as_ref() != Some(&row) {
            shown.set_row_data(i, row);
        }
    }
}

pub(super) fn refresh(st: &mut State, app: &App) {
    changed(app);
    redraw(st, app);
}

// Browsing changes which rows are visible, not the submitted selection.
pub(super) fn redraw(st: &mut State, app: &App) {
    let work = &mut st.work;
    work.export_tree.remember(app, &work.export_presets);
    let rows = work.export_tree.rows(&work.export_presets);
    let groups: Vec<_> = rows
        .iter()
        .filter(|row| row.group)
        .map(|row| row.name.clone())
        .collect();
    if app
        .get_export_tree_groups()
        .iter()
        .ne(groups.iter().cloned())
    {
        app.set_export_tree_groups(ModelRc::new(VecModel::from(groups)));
    }
    app.set_export_custom_row(work.export_tree.preset_row(&work.export_tree.custom()));
    app.set_export_tree_count(work.export_tree.checked.len() as i32);
    // Replacing the model destroys the focused group header when it folds.
    // Keep the existing controls through that row and resize at the end.
    let shown = app.get_export_tree_rows();
    let Some(model) = shown.as_any().downcast_ref::<VecModel<ExportTreeRow>>() else {
        app.set_export_tree_rows(ModelRc::new(VecModel::from(rows)));
        return;
    };
    while model.row_count() > rows.len() {
        model.remove(model.row_count() - 1);
    }
    for (index, row) in rows.into_iter().enumerate() {
        match model.row_data(index) {
            None => model.push(row),
            Some(old) if old != row => model.set_row_data(index, row),
            _ => {}
        }
    }
}

pub(super) fn install(app: &App, state: &Rc<Shared>) {
    let (weak, folding) = (app.as_weak(), state.clone());
    app.on_export_tree_fold(move |name| {
        let Some(app) = weak.upgrade() else { return };
        let mut st = folding.borrow_mut();
        let collapsed = &mut st.work.export_tree.collapsed;
        if !collapsed.remove(name.as_str()) {
            collapsed.insert(name.to_string());
        }
        redraw(&mut st, &app);
    });
    let (weak, state) = (app.as_weak(), state.clone());
    let update = move |edit: &dyn Fn(&mut Tree), persist: bool| {
        if let Some(app) = weak.upgrade() {
            let mut st = state.borrow_mut();
            edit(&mut st.work.export_tree);
            refresh(&mut st, &app);
            if persist {
                super::deliver::keep_presets(&st, &app);
            }
        }
    };
    let toggle = update.clone();
    app.on_export_tree_toggle(move |name, group| toggle(&|t| t.toggle(&name, group), false));
    let group = update.clone();
    app.on_export_tree_group(move |name| group(&|t| t.move_to(None, &name), true));
    let single = update.clone();
    app.on_export_tree_move(move |target, name| single(&|t| t.move_to(Some(&target), &name), true));
    app.on_export_tree_clear(move || update(&|t| t.checked.clear(), false));
}
