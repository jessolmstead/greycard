//! Export groups refer to saved presets, independently of the sheet being inspected.

use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::sheet::{self, ExportPreset};
use crate::{App, ExportTreeRow, Shared, State};

#[derive(Default)]
pub(crate) struct Tree {
    pub(crate) groups: BTreeMap<String, String>,
    checked: HashSet<String>,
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

    fn move_checked(&mut self, name: &str) {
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
        for key in &self.checked {
            if name.is_empty() {
                self.groups.remove(key);
            } else {
                self.groups.insert(key.clone(), name.clone());
            }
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

    pub(super) fn batch(&self, presets: &[ExportPreset]) -> Vec<ExportPreset> {
        self.ordered(presets)
            .into_iter()
            .filter(|p| self.selected(p))
            .cloned()
            .collect()
    }

    fn rows(&mut self, presets: &[ExportPreset]) -> Vec<ExportTreeRow> {
        let keys: HashSet<_> = presets
            .iter()
            .filter(|p| !sheet::reserved(&p.name))
            .map(|p| p.name.to_ascii_lowercase())
            .collect();
        self.checked.retain(|k| keys.contains(k));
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
                let size = crate::export::long_edge(&p.sheet.size, &p.sheet.custom)
                    .map_or_else(|| crate::i18n::text("Full"), |px| format!("{px} px"));
                rows.push(ExportTreeRow {
                    name: p.name.as_str().into(),
                    nested: group.is_some(),
                    state: if self.selected(p) { 2 } else { 0 },
                    detail: format!("{} · {size}", p.sheet.format).into(),
                    ..Default::default()
                });
            }
        }
        rows
    }
}

// Checked children of a folded group are absent from the displayed rows.
pub(super) fn show_checked(tree: &Tree, app: &App) {
    app.set_export_preset_checked(
        tree.checked
            .contains(&app.get_export_preset().to_ascii_lowercase()),
    );
}

pub(super) fn refresh(st: &mut State, app: &App) {
    let work = &mut st.work;
    let rows = work.export_tree.rows(&work.export_presets);
    show_checked(&work.export_tree, app);
    app.set_export_tree_problem(Default::default());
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
    let fold = update.clone();
    app.on_export_tree_fold(move |name| {
        fold(
            &|t| {
                if !t.collapsed.remove(name.as_str()) {
                    t.collapsed.insert(name.to_string());
                }
            },
            false,
        )
    });
    let group = update.clone();
    app.on_export_tree_group(move |name| group(&|t| t.move_checked(&name), true));
    app.on_export_tree_clear(move || update(&|t| t.checked.clear(), false));
}
