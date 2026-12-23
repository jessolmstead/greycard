use super::*;

fn names_of(list: &[&str]) -> Vec<String> {
    list.iter().map(|n| n.to_string()).collect()
}

fn hidden(view: &str, names: &[&str]) -> Layout {
    Layout {
        hidden_sections: [(view.to_string(), names_of(names))].into(),
    }
}

// tidy

#[test]
fn tidy_keeps_a_hidden_section_of_its_own_view_once() {
    let mut layout = hidden("develop", &["light", "gone", "light", "vignette", "tint"]);

    layout.tidy();

    assert_eq!(layout, hidden("develop", &["light", "tint"]));
}

#[test]
fn tidy_drops_a_view_whose_sections_cannot_be_hidden() {
    let mut layout = Layout {
        hidden_sections: [
            ("film".to_string(), names_of(&["film"])),
            ("crop".to_string(), names_of(&["crop"])),
            ("effects".to_string(), names_of(&["grain"])),
        ]
        .into(),
    };

    layout.tidy();

    assert_eq!(layout, hidden("effects", &["grain"]));
}

#[test]
fn tidy_drops_a_view_left_with_no_hidden_section() {
    let mut layout = hidden("develop", &["gone"]);

    layout.tidy();

    assert_eq!(layout, Layout::default());
}

#[test]
fn a_tidy_layout_is_left_as_it_is() {
    let mut layout = hidden("develop", &["light", "tint"]);
    let before = layout.clone();

    layout.tidy();

    assert_eq!(layout, before);
}

// Hiding and showing

#[test]
fn every_section_is_shown_until_hidden() {
    let layout = Layout::default();

    assert!(SECTIONS.iter().all(|s| layout.section_shown(s.view, s.id)));
}

#[test]
fn a_section_hidden_on_edit_is_hidden_in_the_develop_view_and_shown_again() {
    let mut layout = Layout::default();

    assert!(layout.set_section("edit", "light", false));
    assert!(!layout.section_shown("develop", "light"));
    assert!(layout.section_shown("develop", "color"));
    assert!(layout.section_shown("effects", "light"));

    assert!(layout.set_section("edit", "light", true));
    assert!(layout.section_shown("develop", "light"));
}

#[test]
fn a_section_hidden_on_effects_is_hidden_in_the_effects_view() {
    let mut layout = Layout::default();

    assert!(layout.set_section("effects", "grain", false));

    assert!(!layout.section_shown("effects", "grain"));
    assert_eq!(layout, hidden("effects", &["grain"]));
    // The mask's grain, in the develop view, is another section.
    assert!(layout.section_shown("develop", "grain"));
}

#[test]
fn hiding_or_showing_a_section_already_so_changes_nothing() {
    let mut layout = Layout::default();

    assert!(!layout.set_section("edit", "light", true));
    assert!(layout.set_section("edit", "light", false));
    assert!(!layout.set_section("edit", "light", false));
    assert_eq!(layout, hidden("develop", &["light"]));
}

#[test]
fn a_tab_refuses_a_section_of_another_view() {
    let mut layout = Layout::default();

    assert!(!layout.set_section("edit", "vignette", false));
    assert!(!layout.set_section("effects", "light", false));
    assert!(!layout.set_section("edit", "gone", false));
    assert_eq!(layout, Layout::default());
}

#[test]
fn a_tab_whose_sections_cannot_be_hidden_refuses_them() {
    let mut layout = Layout::default();

    assert!(!layout.set_section("crop", "crop", false));
    assert!(!layout.set_section("film", "film", false));
    assert!(!layout.set_section("favorites", "light", false));
    assert_eq!(layout, Layout::default());
}

#[test]
fn the_last_section_shown_again_takes_its_view_out_of_the_map() {
    let mut layout = Layout::default();
    layout.set_section("edit", "light", false);
    layout.set_section("edit", "color", false);

    layout.set_section("edit", "light", true);
    assert_eq!(layout, hidden("develop", &["color"]));
    layout.set_section("edit", "color", true);

    assert_eq!(layout, Layout::default());
}

// Drawn for an edit

#[test]
fn a_hidden_section_with_an_edit_is_drawn_unless_favorites_has_it() {
    let layout = hidden("develop", &["light"]);

    assert!(layout.section_ghost("develop", "light", true, false));
    assert!(!layout.section_ghost("develop", "light", false, false));
    assert!(!layout.section_ghost("develop", "light", true, true));
    // On show, a section is never marked.
    assert!(!layout.section_ghost("develop", "color", true, false));
}

// The section list

#[test]
fn every_section_id_is_listed_once() {
    for (i, s) in SECTIONS.iter().enumerate() {
        assert!(
            SECTIONS[i + 1..]
                .iter()
                .all(|t| t.id != s.id || t.view != s.view),
            "{} listed twice",
            s.id
        );
    }
}

/// The list follows each view's first order, less the sections only
/// a mask has, so DEVELOP TABS lists them as a fresh install draws them.
#[test]
fn the_sections_are_their_views_first_orders() {
    for (_, view) in HIDEABLE {
        let first = crate::panel::order::VIEWS
            .iter()
            .find(|v| v.name == *view)
            .expect("a view")
            .first;
        let want: Vec<&str> = first
            .iter()
            .copied()
            .filter(|n| !(*view == "develop" && matches!(*n, "mask" | "grain")))
            .collect();
        let listed: Vec<&str> = SECTIONS
            .iter()
            .filter(|s| s.view == *view)
            .map(|s| s.id)
            .collect();
        assert_eq!(listed, want, "{view}");
    }
}

/// DEVELOP TABS lists a tab's sections in three columns read down in
/// the tab's order, the last no longer than the others.
#[test]
fn a_tabs_sections_are_listed_in_three_columns_read_down() {
    let layout = hidden("develop", &["light"]);

    let rows = section_rows(&layout, "edit");
    let cols: Vec<i32> = rows.iter().map(|r| r.col).collect();
    assert_eq!(cols, [[0; 6], [1; 6], [2; 6]].concat());
    assert_eq!(rows[0].id, "look");
    assert!(rows.iter().all(|r| r.on == (r.id != "light")));

    let effects: Vec<i32> = section_rows(&layout, "effects")
        .iter()
        .map(|r| r.col)
        .collect();
    assert_eq!(effects, [0, 0, 1, 1, 2, 2]);
    assert!(section_rows(&layout, "film").is_empty());
}
