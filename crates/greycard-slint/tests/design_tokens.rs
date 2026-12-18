//! `ui/theme.slint` says what the design system says (note studio-themes-and-their-tokens): every
//! token of `docs/design/tokens.json` the code has is compared with
//! the value `theme.slint` gives it under the Studio themes, dark and
//! light. A token the code lacks is named in [`NOT_IN_CODE`], so a
//! token added to the design system and never carried over fails here
//! too. `theme.slint` is read as text: a property's binding is a value
//! (`#hex`, `Npx`), a palette field (`now.x`, from the `macos` and
//! `macos-light` palettes), another property, or a `cond ? a : b` over
//! `mac`, `light` and their negations.

use std::collections::HashMap;
use std::path::Path;

/// The design system's tokens the code names otherwise, by the
/// property of `Theme` that holds each.
const PROPERTY: [(&str, &str); 76] = [
    // Colours.
    ("window", "base"),
    ("sheet", "sheet"),
    ("toolbar", "bar"),
    ("sidebar", "surface"),
    ("canvas", "canvas"),
    ("card", "section-card"),
    ("plate", "plate"),
    ("scope", "hist"),
    ("scope-text", "scope-text"),
    ("scope-text-strong", "scope-text-strong"),
    ("scope-segment-on", "scope-segment-on"),
    ("scope-line", "scope-line"),
    ("field", "control-off"),
    ("control", "control"),
    ("control-hover", "control-hover"),
    ("control-pressed", "control-pressed"),
    ("segment-on", "seg-on"),
    ("line", "border"),
    ("line-strong", "border-strong"),
    ("track", "track"),
    ("text", "text"),
    ("text-secondary", "text-secondary"),
    ("text-tertiary", "text-muted"),
    ("accent", "accent"),
    ("accent-text", "accent-text"),
    ("on-accent", "on-row"),
    ("on-accent-muted", "on-row-muted"),
    ("knob", "knob"),
    ("focus-ring", "focus-ring"),
    ("red", "warn-red"),
    ("yellow", "warn-yellow"),
    ("green", "ok-green"),
    // Spacing.
    ("space-0", "space-0"),
    ("space-1", "space-1"),
    ("space-2", "space-2"),
    ("space-3", "space-3"),
    ("space-4", "space-4"),
    ("space-5", "space-5"),
    ("inset-panel", "inset-panel"),
    ("inset-toolbar", "inset-toolbar"),
    // Radii.
    ("radius-sm", "radius-sm"),
    ("radius-md", "radius-md"),
    ("radius-group", "radius-group"),
    ("radius-lg", "radius-lg"),
    // Sizes.
    ("toolbar-height", "toolbar-height"),
    ("toolbar-button", "toolbar-button"),
    ("toolbar-button-width", "toolbar-button-width"),
    ("toolbar-action", "toolbar-action"),
    ("view-segment", "view-segment"),
    ("traffic-lights", "traffic-lights"),
    ("control-height", "control-height"),
    ("segment-height", "segment-height"),
    ("list-row", "list-row"),
    ("sidebar-head", "sidebar-head"),
    ("card-header", "card-header"),
    ("slider-row", "slider-row"),
    ("slider-words", "slider-words"),
    ("slider-row-inline", "slider-row-inline"),
    ("section-row", "section-row"),
    ("section-title", "section-title"),
    ("edited-dot", "edited-dot"),
    ("hue-bars", "hue-bars"),
    ("checkbox", "checkbox"),
    ("status-dot", "status-dot"),
    ("knob-size", "knob-size"),
    ("track-height", "track-height"),
    ("icon", "icon"),
    ("icon-small", "icon-small"),
    ("icon-xs", "icon-xs"),
    ("status-bar", "status-bar"),
    ("size-slider", "size-slider"),
    ("scope-height", "scope-height"),
    ("row-action", "row-action"),
    ("section-strip", "section-strip"),
    ("icon-button", "icon-button"),
    // The text styles, by their size.
    ("title-large", "title-large"),
];

/// The text styles' sizes, by the property of `Theme` that holds each.
const STYLE_SIZE: [(&str, &str); 8] = [
    ("title", "font-lg"),
    ("headline", "font-md"),
    ("body", "font-md"),
    ("body-medium", "font-md"),
    ("callout", "font-sm"),
    ("callout-medium", "font-sm"),
    ("caption", "font-xs"),
    ("caption-strong", "font-xs"),
];

/// Tokens of the design system with no property of their own: drawn
/// by the system (the window buttons), a stroke or a shape rather than
/// a measure, or a shadow, which `theme.slint` holds as its colour only.
const NOT_IN_CODE: [&str; 7] = [
    "traffic-red",
    "traffic-yellow",
    "traffic-green",
    "radius-full",
    "lift",
    "photo",
    "menu",
];

/// `theme.slint`, read for its bindings and the Studio palettes.
struct Theme {
    bindings: HashMap<String, String>,
    dark: HashMap<String, String>,
    light: HashMap<String, String>,
}

impl Theme {
    fn read(source: &str) -> Theme {
        let code: String = source
            .lines()
            .map(|l| l.split("//").next().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n");
        let mut bindings = HashMap::new();
        for statement in code.split(';') {
            let s = statement.trim();
            let Some(rest) = s
                .rsplit("out property <")
                .next()
                .filter(|_| s.contains("out property <"))
            else {
                continue;
            };
            let Some((_, after)) = rest.split_once('>') else {
                continue;
            };
            let Some((name, expr)) = after.split_once(':') else {
                continue;
            };
            bindings.insert(
                name.trim().to_string(),
                expr.split_whitespace().collect::<Vec<_>>().join(" "),
            );
        }
        Theme {
            bindings,
            dark: palette(&code, "macos"),
            light: palette(&code, "macos-light"),
        }
    }

    /// The value property `name` takes under the Studio theme, light or
    /// dark, lower-cased.
    fn value(&self, name: &str, light: bool) -> String {
        let expr = self
            .bindings
            .get(name)
            .unwrap_or_else(|| panic!("theme.slint has no `{name}`"));
        self.eval(expr, light)
    }

    fn eval(&self, expr: &str, light: bool) -> String {
        let expr = expr.trim();
        if let Some((cond, then, other)) = conditional(expr) {
            return if holds(cond, light) {
                self.eval(then, light)
            } else {
                self.eval(other, light)
            };
        }
        if let Some(field) = expr.strip_prefix("now.") {
            let palette = if light { &self.light } else { &self.dark };
            return palette
                .get(field)
                .unwrap_or_else(|| panic!("no palette field `{field}`"))
                .clone();
        }
        if expr.starts_with('#') || expr.ends_with("px") || expr.parse::<f64>().is_ok() {
            return expr.to_lowercase();
        }
        self.value(expr, light)
    }
}

/// The fields of the palette `name` (`property <Tones> name: { … }`).
fn palette(code: &str, name: &str) -> HashMap<String, String> {
    let head = format!("property <Tones> {name}:");
    let start = code
        .find(&head)
        .unwrap_or_else(|| panic!("no palette `{name}`"))
        + head.len();
    let body = &code[start..];
    let body =
        &body[body.find('{').expect("a palette's brace") + 1..body.find('}').expect("its end")];
    body.split(',')
        .filter_map(|f| f.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_lowercase()))
        .collect()
}

/// `cond ? then : other` split at its top level.
fn conditional(expr: &str) -> Option<(&str, &str, &str)> {
    let q = expr.find('?')?;
    let rest = &expr[q + 1..];
    let mut open = 0;
    for (i, c) in rest.char_indices() {
        match c {
            '?' => open += 1,
            ':' if open == 0 => return Some((&expr[..q], &rest[..i], &rest[i + 1..])),
            ':' => open -= 1,
            _ => {}
        }
    }
    None
}

/// Whether `cond` holds under a Studio theme, light or not.
fn holds(cond: &str, light: bool) -> bool {
    cond.split("&&").all(|term| match term.trim() {
        "mac" => true,
        "!mac" => false,
        "light" => light,
        "!light" => !light,
        other => panic!("a condition this test does not read: `{other}`"),
    })
}

/// A token's value in `theme`, light or dark, lower-cased; a plain
/// string is both.
fn token_value(value: &serde_json::Value, light: bool) -> String {
    match value {
        serde_json::Value::String(s) => s.to_lowercase(),
        serde_json::Value::Object(o) => o
            .get(if light { "light" } else { "dark" })
            .or_else(|| o.get("dark"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_lowercase(),
        other => panic!("a token value this test does not read: {other}"),
    }
}

#[test]
fn theme_slint_says_what_the_design_system_says() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tokens: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("../../docs/design/tokens.json"))
            .expect("tokens.json reads"),
    )
    .expect("tokens.json parses");
    let theme = Theme::read(
        &std::fs::read_to_string(root.join("ui/theme.slint")).expect("theme.slint reads"),
    );
    let property: HashMap<&str, &str> = PROPERTY.into_iter().collect();
    let style: HashMap<&str, &str> = STYLE_SIZE.into_iter().collect();
    let mut report = String::new();
    for family in ["color", "spacing", "radius", "shadow", "size"] {
        for token in tokens[family]["tokens"]
            .as_array()
            .expect("a family's tokens")
        {
            let name = token["name"].as_str().expect("a token's name");
            if NOT_IN_CODE.contains(&name) {
                continue;
            }
            let Some(prop) = property.get(name) else {
                report.push_str(&format!(
                    "  {name}: no property of Theme named for it (PROPERTY or NOT_IN_CODE)\n"
                ));
                continue;
            };
            for light in [false, true] {
                let (want, got) = (
                    token_value(&token["value"], light),
                    theme.value(prop, light),
                );
                if want != got {
                    let which = if light { "Studio Light" } else { "Studio" };
                    report.push_str(&format!(
                        "  {name} ({which}): design {want}, Theme.{prop} {got}\n"
                    ));
                }
            }
        }
    }
    for group in tokens["type"]["groups"].as_array().expect("type groups") {
        for s in group["styles"].as_array().expect("a group's styles") {
            let name = s["name"].as_str().expect("a style's name");
            let prop = style.get(name).or_else(|| property.get(name));
            let Some(prop) = prop else {
                report.push_str(&format!(
                    "  style {name}: no property of Theme named for it\n"
                ));
                continue;
            };
            let want = s["fontSize"].as_str().unwrap_or_default().to_lowercase();
            let got = theme.value(prop, false);
            if want != got {
                report.push_str(&format!(
                    "  style {name}: design {want}, Theme.{prop} {got}\n"
                ));
            }
        }
    }
    assert!(
        report.is_empty(),
        "theme.slint and the design system (docs/design/tokens.json) differ; \
         change the design system first, then theme.slint (note studio-themes-and-their-tokens):\n{report}"
    );
}

#[test]
fn the_reading_follows_a_binding_through_its_conditions() {
    let theme = Theme::read(
        "property <Tones> macos: { text: #F3F3F6, };\n\
         property <Tones> macos-light: { text: #1D1D1F, };\n\
         out property <bool> mac: name == \"Studio\";\n\
         out property <color> text: now.text;\n\
         out property <color> hist: !mac ? now.base : light ? #1c1c1e : #121214;\n\
         out property <length> row: mac ? 28px : control-height - 8px;\n\
         out property <length> body: font-md;\n\
         out property <length> font-md: 13px;\n",
    );
    assert_eq!(theme.value("text", false), "#f3f3f6");
    assert_eq!(theme.value("text", true), "#1d1d1f");
    assert_eq!(theme.value("hist", false), "#121214");
    assert_eq!(theme.value("hist", true), "#1c1c1e");
    assert_eq!(theme.value("row", true), "28px");
    assert_eq!(theme.value("body", true), "13px");
}
