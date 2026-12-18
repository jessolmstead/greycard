//! The Studio themes draw with the design system's tokens alone
//! (`Theme` in `ui/theme.slint`, after the design system's
//! `tokens.json`; note studio-themes-and-their-tokens): a scan of the Slint files for a length or a
//! colour written out where only the Studio themes draw: the `then` of
//! a `Theme.mac ? … : …` (the `else` of a `!Theme.mac ? … : …`), and
//! the element under an `if` whose condition holds only under them
//! (`if Theme.mac: …`, `if Theme.mac && …: …`). A bool bound to
//! `Theme.mac` or `Theme.mac && …` counts as `Theme.mac` itself in its
//! file. A stroke's width (0, 0.5, 1, 1.5 or 2 px)
//! is no measure and passes; a size, a gap, a radius or a colour must
//! be a token, so a value changes in one place and every site follows.
//! `theme.slint` is where the tokens are written, and is not scanned.

use std::path::{Path, PathBuf};

/// The widths a hairline, a ring or a focus border is drawn at: no
/// measure of the layout, so no token.
const STROKES: [f64; 5] = [0.0, 0.5, 1.0, 1.5, 2.0];

/// A literal found in a Studio branch: its line and what it says.
#[derive(Debug, PartialEq)]
struct Literal {
    line: usize,
    text: String,
}

/// The literals in the Studio branches of one file's `source`.
fn studio_literals(source: &str) -> Vec<Literal> {
    let code = without_comments(source);
    let bytes = code.as_bytes();
    let mut names = vec!["Theme.mac".to_string()];
    for alias in studio_aliases(&code) {
        names.push(format!("root.{alias}"));
        names.push(alias);
    }
    let mut found = Vec::new();
    for name in &names {
        for start in mentions(&code, name) {
            let at = start + name.len();
            let negated = start > 0 && bytes[start - 1] == b'!';
            if let Some(then) = branch_start(bytes, at) {
                let end = branch_end(bytes, then);
                if negated {
                    if bytes.get(end) == Some(&b':') {
                        found.extend(literals_in(&code, end + 1, otherwise_end(bytes, end + 1)));
                    }
                } else {
                    found.extend(literals_in(&code, then, end));
                }
            } else if !negated && let Some((from, to)) = studio_element(&code, start) {
                found.extend(literals_in(&code, from, to));
            }
        }
    }
    found.sort_by_key(|l| l.line);
    found.dedup();
    found
}

/// Where `name` stands in `code` as a name of its own: not part of a
/// longer one, nor a property's own declaration.
fn mentions(code: &str, name: &str) -> Vec<usize> {
    let bytes = code.as_bytes();
    let part = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = code[at..].find(name) {
        let start = at + i;
        at = start + name.len();
        let before = start.checked_sub(1).map(|p| bytes[p]);
        if before.is_some_and(|b| part(b) || b == b'.') || bytes.get(at).is_some_and(|&b| part(b)) {
            continue;
        }
        if code[at..].trim_start().starts_with(':') && !code[..start].trim_end().ends_with("if") {
            continue;
        }
        out.push(start);
    }
    out
}

/// The bools of a file bound to `Theme.mac` or `Theme.mac && …`: true
/// only under the Studio themes.
fn studio_aliases(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, _) in code.match_indices("property <bool> ") {
        let rest = &code[i + "property <bool> ".len()..];
        let Some(colon) = rest.find(':') else {
            continue;
        };
        let name = rest[..colon].trim();
        let Some(end) = rest[colon..].find(';') else {
            continue;
        };
        let binding = rest[colon + 1..colon + end].trim();
        let studio = binding == "Theme.mac"
            || (binding.starts_with("Theme.mac")
                && binding["Theme.mac".len()..].trim_start().starts_with("&&")
                && !binding.contains("||"));
        if studio
            && !name.is_empty()
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            out.push(name.to_string());
        }
    }
    out
}

/// The element an `if` holds when its condition, which mentions the
/// Studio name at `at`, holds only under the Studio themes: a
/// conjunction with that name not negated. Its body's span, braces in.
fn studio_element(code: &str, at: usize) -> Option<(usize, usize)> {
    let head = code[..at].rfind([';', '{', '}']).map_or(0, |p| p + 1);
    let lead = code[head..at].trim_start();
    if !lead.starts_with("if ") {
        return None;
    }
    let bytes = code.as_bytes();
    let mut depth = 0i32;
    let mut colon = at;
    while colon < bytes.len() {
        match bytes[colon] {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b':' if depth == 0 => break,
            b';' | b'{' | b'}' => return None,
            _ => {}
        }
        colon += 1;
    }
    if code[head..colon].contains("||") {
        return None;
    }
    let open = colon + code[colon..].find('{')?;
    let mut depth = 0i32;
    let mut end = open;
    while end < bytes.len() {
        match bytes[end] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((open, end));
                }
            }
            b'"' => {
                end += 1;
                while end < bytes.len() && bytes[end] != b'"' {
                    end += usize::from(bytes[end] == b'\\') + 1;
                }
            }
            _ => {}
        }
        end += 1;
    }
    None
}

/// Where the `else` that starts at `from` ends: the binding's end.
fn otherwise_end(bytes: &[u8], from: usize) -> usize {
    let mut depth = 0i32;
    let mut at = from;
    while at < bytes.len() {
        match bytes[at] {
            b'(' | b'[' => depth += 1,
            b')' | b']' if depth > 0 => depth -= 1,
            b')' | b']' | b';' | b'}' => return at,
            _ => {}
        }
        at += 1;
    }
    at
}

/// Where the `then` of the conditional `Theme.mac` stands in begins:
/// past its `?`, if one comes before the binding ends.
fn branch_start(bytes: &[u8], from: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut at = from;
    while at < bytes.len() {
        match bytes[at] {
            b'(' | b'[' => depth += 1,
            b')' | b']' => {
                if depth == 0 {
                    return None;
                }
                depth -= 1;
            }
            b'?' if depth == 0 => return Some(at + 1),
            b';' | b'{' | b'}' | b':' if depth == 0 => return None,
            _ => {}
        }
        at += 1;
    }
    None
}

/// Where the `then` that starts at `from` ends: its `:`, past any
/// conditional nested in it.
fn branch_end(bytes: &[u8], from: usize) -> usize {
    let (mut depth, mut open) = (0i32, 0i32);
    let mut at = from;
    while at < bytes.len() {
        match bytes[at] {
            b'(' | b'[' => depth += 1,
            b')' | b']' if depth > 0 => depth -= 1,
            b')' | b']' | b';' | b'}' => return at,
            b'?' if depth == 0 => open += 1,
            b':' if depth == 0 => {
                if open == 0 {
                    return at;
                }
                open -= 1;
            }
            b'"' => {
                at += 1;
                while at < bytes.len() && bytes[at] != b'"' {
                    at += usize::from(bytes[at] == b'\\') + 1;
                }
            }
            _ => {}
        }
        at += 1;
    }
    at
}

/// The lengths past a stroke's and the colours written out in
/// `code[from..to]`.
fn literals_in(code: &str, from: usize, to: usize) -> Vec<Literal> {
    let bytes = code.as_bytes();
    let line = |at: usize| code[..at].matches('\n').count() + 1;
    let mut found = Vec::new();
    let mut at = from;
    while at < to {
        let before = at.checked_sub(1).map(|p| bytes[p]);
        let starts = !before
            .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.' || b == b'_');
        if bytes[at] == b'#' {
            let end = (at + 1..to)
                .find(|&p| !bytes[p].is_ascii_hexdigit())
                .unwrap_or(to);
            if (4..=9).contains(&(end - at)) {
                found.push(Literal {
                    line: line(at),
                    text: code[at..end].to_string(),
                });
            }
            at = end;
            continue;
        }
        if starts && bytes[at].is_ascii_digit() {
            let end = (at..to)
                .find(|&p| !(bytes[p].is_ascii_digit() || bytes[p] == b'.'))
                .unwrap_or(to);
            let unit = &code[end..to.min(end + 2)];
            if unit == "px" {
                let value: f64 = code[at..end].parse().unwrap_or(f64::NAN);
                if !STROKES.contains(&value) {
                    found.push(Literal {
                        line: line(at),
                        text: code[at..end + 2].to_string(),
                    });
                }
            }
            at = end;
            continue;
        }
        at += 1;
    }
    found
}

/// `source` with its comments blanked to spaces, its lines kept, its
/// strings as they are.
fn without_comments(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = bytes.to_vec();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => {
                at += 1;
                while at < bytes.len() && bytes[at] != b'"' {
                    at += usize::from(bytes[at] == b'\\') + 1;
                }
                at += 1;
            }
            b'/' if bytes.get(at + 1) == Some(&b'/') => {
                while at < bytes.len() && bytes[at] != b'\n' {
                    out[at] = b' ';
                    at += 1;
                }
            }
            b'/' if bytes.get(at + 1) == Some(&b'*') => {
                while at < bytes.len() && !(bytes[at] == b'*' && bytes.get(at + 1) == Some(&b'/')) {
                    if bytes[at] != b'\n' {
                        out[at] = b' ';
                    }
                    at += 1;
                }
                out[at..(at + 2).min(bytes.len())].fill(b' ');
                at += 2;
            }
            _ => at += 1,
        }
    }
    String::from_utf8(out).expect("blanking keeps UTF-8: only ASCII bytes are replaced")
}

/// The Slint files under `dir`, `theme.slint` aside.
fn slint_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("the ui folder reads") {
        let path = entry.expect("an entry reads").path();
        if path.is_dir() {
            slint_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "slint")
            && path.file_name().is_some_and(|n| n != "theme.slint")
        {
            out.push(path);
        }
    }
}

#[test]
fn the_studio_themes_draw_with_tokens_alone() {
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut files = Vec::new();
    slint_files(&ui, &mut files);
    files.sort();
    assert!(!files.is_empty(), "no Slint files under {}", ui.display());
    let mut report = String::new();
    for path in &files {
        let source = std::fs::read_to_string(path).expect("a Slint file reads");
        for literal in studio_literals(&source) {
            let name = path.strip_prefix(&ui).unwrap_or(path).display();
            report.push_str(&format!("  {name}:{}: {}\n", literal.line, literal.text));
        }
    }
    assert!(
        report.is_empty(),
        "a length or a colour written out where the Studio themes draw; \
         name a token of theme.slint (one the design system has, or add it there first):\n{report}"
    );
}

#[test]
fn the_scan_finds_a_studio_branch_s_literals_and_passes_the_rest() {
    let found = |s: &str| {
        studio_literals(s)
            .into_iter()
            .map(|l| l.text)
            .collect::<Vec<_>>()
    };
    // A measure and a colour in the branch Studio takes.
    assert_eq!(found("height: Theme.mac ? 34px : 28px;"), ["34px"]);
    assert_eq!(
        found("background: Theme.mac ? #ffffff : Theme.text;"),
        ["#ffffff"]
    );
    // A nested conditional in that branch is scanned too, the other
    // themes' branch is not.
    assert_eq!(
        found("x: Theme.mac && a ? (b ? 9px : Theme.space-2) : 12px;"),
        ["9px"]
    );
    assert_eq!(
        found("x: Theme.mac ? Theme.space-3 : 12px;"),
        Vec::<String>::new()
    );
    // Strokes, tokens, `if Theme.mac:` and comments pass.
    assert_eq!(
        found("border-width: Theme.mac ? 1.5px : 0;"),
        Vec::<String>::new()
    );
    // Under an `if` only the Studio themes pass, the element and what
    // it holds; under one the others pass too, nothing.
    assert_eq!(
        found("if Theme.mac: Rectangle { height: 10px; Text { x: 3px; } }"),
        ["10px", "3px"]
    );
    assert_eq!(
        found("if Theme.mac && root.flat: Rectangle { width: 6px; }"),
        ["6px"]
    );
    assert_eq!(
        found("if !Theme.mac: Rectangle { height: 10px; }"),
        Vec::<String>::new()
    );
    assert_eq!(
        found("if Theme.mac || wide: Rectangle { height: 10px; }"),
        Vec::<String>::new()
    );
    // The other themes' branch of a negated condition is the Studio one.
    assert_eq!(found("w: !Theme.mac ? 12px : 14px;"), ["14px"]);
    // A bool bound to Theme.mac is Theme.mac.
    assert_eq!(
        found(
            "property <bool> box: Theme.mac && !root.flat;\nif root.box: Rectangle { width: 14px; }\nr: box ? 4px : 2px;"
        ),
        ["14px", "4px"]
    );
    assert_eq!(
        found(
            "property <bool> wide: Theme.mac || root.flat;\nif root.wide: Rectangle { width: 14px; }"
        ),
        Vec::<String>::new()
    );
    assert_eq!(found("// Theme.mac ? 40px\nx: 1;"), Vec::<String>::new());
    assert_eq!(found("y: Theme.mac ? Theme.icon + 4px : 0px;"), ["4px"]);
}
