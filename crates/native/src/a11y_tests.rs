//! Accessibility checks (CP8.1). Two nets, because the headless window builds no AccessKit tree
//! (GPUI asks the platform to switch it on, and the test platform never does):
//!
//! 1. **The walk**: every gallery story in every state is rendered and every observed element
//!    (Kit's controls and our probed ones, which report their native role and label) is checked:
//!    a control has a name, and a focusable element that is a control has a role.
//! 2. **The source**: an element with a click handler that is not observed would slip through the
//!    walk, so every `.on_click(` / `.on_mouse_down(` in a view is on a design-layer or Kit
//!    control, or its builder says `.control(` / `.named(`, or the line above says why not
//!    (`// a11y: ...`).
//!
//! The real tree, as Windows UI Automation reads it, is checked on our own instance by
//! `scripts/native/a11y-check.ps1`; Narrator is checked by hand (gaps: GAPS.md, 3.12).

use std::path::{Path, PathBuf};

use crate::dev::Entry;
use crate::gallery::{all, open_story};
use crate::testing::{headless_app, layout};
use crate::theme::ThemeChoice;

/// Roles a person acts on: each needs a name.
pub(crate) const INTERACTIVE: &[&str] = &[
    "Button",
    "DefaultButton",
    "CheckBox",
    "RadioButton",
    "Switch",
    "ComboBox",
    "EditableComboBox",
    "TextInput",
    "MultilineTextInput",
    "PasswordInput",
    "SearchInput",
    "NumberInput",
    "Link",
    "MenuItem",
    "MenuItemCheckBox",
    "MenuItemRadio",
    "ListBoxOption",
    "ListBox",
    "Tab",
    "TabList",
    "Tree",
    "TreeItem",
    "Slider",
    "Terminal",
    "Dialog",
    "AlertDialog",
];

/// Why `entry` fails the walk, if it does.
pub(crate) fn problem(entry: &Entry) -> Option<String> {
    let role = entry.role.as_deref()?;
    let named = entry.label.as_deref().is_some_and(|l| !l.trim().is_empty());
    // GPUI Kit's own, which it gives no name and offers no way to name: the folding arrows in
    // the gutter of its code editor (the file viewer). Listed in GAPS.md, 3.12.
    if entry
        .path
        .iter()
        .any(|segment| segment.starts_with("fold-icon:"))
    {
        return None;
    }
    // GPUI Kit's menu separators: it gives the hairline the role of a menu item, with no name.
    // Only that shape is let through (a real entry is a row of text high).
    if role == "MenuItem"
        && entry.path.iter().any(|segment| segment == "popup-menu")
        && entry.bounds.size.height <= gpui_kit::px(4.)
    {
        return None;
    }
    (INTERACTIVE.contains(&role) && !named)
        .then(|| format!("{}: a {role} without a name", entry.name()))
}

#[core::prelude::v1::test]
fn every_control_of_every_gallery_story_has_a_name() {
    let mut cx = headless_app();
    let mut problems = std::collections::BTreeSet::new();
    let (mut controls, mut stories) = (0usize, 0usize);
    for story in all() {
        stories += 1;
        for state in 0..story.states.len() {
            let window = open_story(&mut cx, story, state, ThemeChoice::T3Dark);
            let frame = layout(&mut cx, window);
            for entry in &frame.dump().entries {
                if entry
                    .role
                    .as_deref()
                    .is_some_and(|r| INTERACTIVE.contains(&r))
                {
                    controls += 1;
                }
                if let Some(problem) = problem(entry) {
                    problems.insert(format!(
                        "{} / {}: {problem}",
                        story.name, story.states[state].name
                    ));
                }
            }
            cx.update_window(window, |_, window, _| window.remove_window())
                .expect("close the story window");
            cx.run_until_parked();
        }
    }
    // The walk saw the app, not an empty frame.
    assert!(stories > 50, "only {stories} stories");
    assert!(controls > 1000, "only {controls} controls seen");
    assert!(
        problems.is_empty(),
        "{} unnamed control(s):\n  {}",
        problems.len(),
        problems.into_iter().collect::<Vec<_>>().join("\n  ")
    );
}

/// What may begin the builder a click handler hangs on, without saying `.control(` itself: these
/// are controls already (a role, a name from their label or tooltip, a Tab stop).
const CONTROLS: &[&str] = &[
    "Button::new",
    "Button::icon_only",
    "icon_button(",
    "base::Button::new",
    "ListRow::new",
    "Switch::new",
    "PopupMenuItem::new",
    "details_toggle(",
];

/// How far up a builder chain may begin from its click handler.
const REACH: usize = 90;

/// The click handlers of `source` that are on no control, as `(line number, line)`.
fn unnamed_handlers(source: &str) -> Vec<(usize, String)> {
    let lines: Vec<&str> = source.lines().collect();
    // A file's own test module is not a view.
    let end = lines
        .windows(2)
        .position(|w| w[0].trim() == "#[cfg(test)]" && w[1].trim_start().starts_with("mod "))
        .unwrap_or(lines.len());
    let mut found = Vec::new();
    for at in 0..end {
        let line = lines[at].trim();
        if line.starts_with("//")
            || !(line.contains(".on_click(") || line.contains(".on_mouse_down("))
        {
            continue;
        }
        // Up to where the element is made; a few lines past the handler belong to the chain too.
        let mut covered = false;
        let mut start = at;
        loop {
            let above = lines[start];
            if above.contains(".control(")
                || above.contains(".named(")
                || above.contains("// a11y:")
            {
                covered = true;
                break;
            }
            if CONTROLS.iter().any(|c| above.contains(c)) {
                covered = true;
                break;
            }
            // A `div()` starts the chain: what is not found by here must follow the handler.
            if above.contains("div()") || start == 0 || at - start >= REACH {
                break;
            }
            start -= 1;
        }
        // The lines right above the `div()` (a comment) and the rest of the chain.
        if !covered {
            let before = lines[start.saturating_sub(3)..start]
                .iter()
                .any(|l| l.contains("// a11y:"));
            let after = lines[at..(at + 6).min(end)]
                .iter()
                // Not a child's: that is another element.
                .take_while(|l| !l.contains(".child("))
                .any(|l| l.contains(".control(") || l.contains(".named("));
            covered = before || after;
        }
        if !covered {
            found.push((at + 1, line.to_string()));
        }
    }
    found
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read the sources") {
        let path = entry.expect("a source entry").path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        if path.is_dir() {
            // Not views of the app: the stories and the developer tools; and GPUI Kit's menu as
            // copied (`design/kit_menu`: its rows take their role and name in
            // `MenuItemElement::render`, apart from the handlers this scan reads).
            if !matches!(name.as_str(), "gallery" | "dev" | "tests" | "kit_menu") {
                sources(&path, out);
            }
        } else if name.ends_with(".rs")
            && !name.ends_with("tests.rs")
            && !matches!(name.as_str(), "spike.rs" | "testing.rs")
        {
            out.push(path);
        }
    }
}

#[core::prelude::v1::test]
fn every_click_handler_is_on_a_control_or_says_why_not() {
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    assert!(files.len() > 50, "only {} source files", files.len());
    let mut problems = Vec::new();
    for file in files {
        let source = std::fs::read_to_string(&file).expect("read a source file");
        for (line, text) in unnamed_handlers(&source) {
            problems.push(format!("{}:{line}: {text}", file.display()));
        }
    }
    assert!(
        problems.is_empty(),
        "{} click handler(s) on an element with no role and name (use `AccessibleExt::control` or \
         `named`, or write `// a11y: <why>` above it):\n  {}",
        problems.len(),
        problems.join("\n  ")
    );
}

#[core::prelude::v1::test]
fn the_source_check_catches_a_bare_clickable_div() {
    let bad = "fn f() {\n    div()\n        .id(\"x\")\n        .on_click(|_, _, _| {})\n}\n";
    assert_eq!(unnamed_handlers(bad).len(), 1);
    let good = "fn f() {\n    div()\n        .id(\"x\")\n        .named(Role::Button, \"x\")\n        .on_click(|_, _, _| {})\n}\n";
    assert!(unnamed_handlers(good).is_empty());
    let excused = "fn f() {\n    // a11y: a backdrop, Escape does the same\n    div()\n        .on_mouse_down(MouseButton::Left, |_, _, _| {})\n}\n";
    assert!(unnamed_handlers(excused).is_empty());
}

#[core::prelude::v1::test]
fn the_walk_catches_an_unnamed_control() {
    let mut cx = headless_app();
    cx.update(|cx| crate::theme::apply_theme(ThemeChoice::T3Dark, cx));
    let window = crate::testing::open_window(
        &mut cx,
        gpui_kit::size(gpui_kit::px(200.), gpui_kit::px(100.)),
        |_, cx| gpui_kit::AppContext::new(cx, |_| Unnamed),
    );
    let frame = layout(&mut cx, window.into());
    let found: Vec<String> = frame.dump().entries.iter().filter_map(problem).collect();
    assert_eq!(found.len(), 1, "{found:?}\n{}", frame.dump().to_text());
}

struct Unnamed;

impl gpui_kit::Render for Unnamed {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        use gpui_kit::{
            InteractiveElement as _, ParentElement as _, StatefulInteractiveElement as _,
            Styled as _,
        };

        use crate::dev::ProbeExt as _;
        gpui_kit::div().child(
            gpui_kit::div()
                .id("nameless")
                .role(gpui_kit::Role::Button)
                .size(gpui_kit::px(40.))
                .probe(),
        )
    }
}
