//! The contrast check (CP12.7): every text colour against each surface it is used on (4.5:1),
//! every control and state (3:1), and the three state steps, in every theme Athena ships. It keeps
//! flaws like a switch nobody can see (flaw 24) from coming back. What fails and stays is in
//! [`ALLOWED`], each with its reason; an entry nothing needs any more fails the test too.
//!
//! A new faded text colour or a new surface a text stands on gets a line here. The bright status
//! colours (`success`, `warning`, `info`, `error`, `destructive`) are fills and tints only, and
//! text and icons take their `_foreground`; a test reads the views for that.

use super::zed::{self, faded};
use super::{ThemeDef, Themes};
use crate::design::button::contrast;
use crate::design::tokens::{Color, Palette};

/// The least contrast of text (WCAG 1.4.3) and of a control or state (1.4.11).
const TEXT: f32 = 4.5;
const CONTROL: f32 = 3.0;

/// A named colour of a palette, composited as it is drawn.
type Surface = (&'static str, Color);

/// Every surface text stands on ([`zed::surfaces`]), named.
struct Surfaces {
    page: Surface,
    card: Surface,
    popover: Surface,
    panel: Surface,
    composer: Surface,
    message: Surface,
    code: Surface,
    muted: Surface,
    menu_hover: Surface,
    sidebar: Surface,
    sidebar_hover: Surface,
    sidebar_open: Surface,
    warning: Surface,
    error: Surface,
    chosen: Surface,
}

fn surfaces(theme: &ThemeDef) -> Surfaces {
    let p = &theme.palette;
    let s = zed::surfaces(p, theme.appearance);
    Surfaces {
        page: ("page", s.page),
        card: ("card", s.card),
        popover: ("popover", s.popover),
        panel: ("panel", s.panel),
        composer: ("composer", s.composer),
        message: ("message", s.message),
        code: ("code", s.code),
        muted: ("muted", s.muted),
        menu_hover: ("menu hover", s.menu_hover),
        sidebar: ("sidebar", s.sidebar),
        sidebar_hover: ("sidebar hover", s.sidebar_hover),
        sidebar_open: ("sidebar open row", s.sidebar_open),
        warning: ("warning tint", p.warning_surface.over(s.page)),
        error: ("error tint", p.error_surface.over(s.page)),
        chosen: ("chosen", s.chosen),
    }
}

/// One use of a colour: what it is, the colour as written (composited over its surface by the
/// check), the surfaces and the least contrast.
struct Use {
    what: &'static str,
    ink: Color,
    on: Vec<Surface>,
    least: f32,
}

fn text(what: &'static str, ink: Color, on: &[Surface]) -> Use {
    Use {
        what,
        ink,
        on: on.to_vec(),
        least: TEXT,
    }
}

fn control(what: &'static str, ink: Color, on: &[Surface]) -> Use {
    Use {
        what,
        ink,
        on: on.to_vec(),
        least: CONTROL,
    }
}

/// Every text colour and control of a theme with the surfaces it is drawn on.
fn uses(p: &Palette, s: &Surfaces) -> Vec<Use> {
    let body = [
        s.page,
        s.card,
        s.popover,
        s.panel,
        s.composer,
        s.message,
        s.code,
        s.muted,
        s.menu_hover,
    ];
    // Status words and icons: in the conversation's cards and code, the panel and the dialogs.
    let status = [
        s.page, s.card, s.popover, s.panel, s.composer, s.code, s.muted,
    ];
    let side = [s.sidebar, s.sidebar_hover, s.sidebar_open];
    let mut uses = vec![
        text("foreground", p.foreground, &body),
        text("muted_foreground", p.muted_foreground, &body),
        text("placeholder", p.placeholder, &[s.composer, s.popover, s.card]),
        text("secondary_label", p.secondary_label, &[s.page, s.panel]),
        text("success_foreground", p.success_foreground, &status),
        text("warning_foreground", p.warning_foreground, &status),
        text("error_foreground", p.error_foreground, &status),
        text("info_foreground", p.info_foreground, &status),
        text("destructive_foreground", p.destructive_foreground, &status),
        text("popover_foreground", p.popover_foreground, &[s.popover, s.panel, s.menu_hover]),
        text("card_foreground", p.card_foreground, &[s.card]),
        text("secondary_foreground", p.secondary_foreground, &[("secondary", p.secondary.over(s.page.1))]),
        text("accent_foreground", p.accent_foreground, &[s.menu_hover]),
        text("message_foreground", p.message_foreground, &[s.message]),
        text("code_foreground", p.code_foreground, &[s.code]),
        text("primary_foreground", p.primary_foreground, &[("primary", p.primary)]),
        text("white on destructive", Color::rgb(0xffffff), &[("destructive", p.destructive)]),
        text("warning on its tint", p.warning_foreground, &[s.warning]),
        text("error on its tint", p.error_foreground, &[s.error]),
        text("chosen part's text", p.foreground, &[s.chosen]),
        // The sidebar.
        text("sidebar_foreground", p.sidebar_foreground, &side),
        text("sidebar_muted_foreground", p.sidebar_muted_foreground, &side),
        text("sidebar_secondary_label", p.sidebar_secondary_label, &side),
        text("sidebar title, receded (75%)", p.sidebar_foreground.with_alpha(faded::RECEDED), &side),
        text("sidebar header text (80%)", p.sidebar_foreground.with_alpha(faded::QUIET), &side),
        text("status word Working", p.info_foreground, &side),
        text("status word Failed", p.error_foreground, &side),
        text("status word Done", p.success_foreground, &side),
        text("status word Approval", p.warning_foreground, &side),
        text("status word Waiting", p.muted_foreground, &side),
        // Faded text in the conversation and the panel.
        text("tool output (85%)", p.foreground.with_alpha(217), &[s.page, s.muted]),
        text("details card name (80%)", p.foreground.with_alpha(faded::QUIET), &[s.panel, s.popover]),
        text("subagent context (70%)", p.message_foreground.with_alpha(faded::CONTEXT), &[s.message]),
        // Controls.
        control("switch track", p.switch_track, &[s.page, s.card, s.popover, s.sidebar]),
        control("focus ring", p.ring, &[s.page, s.card, s.popover, s.panel, s.sidebar]),
        control("icon_muted", p.icon_muted, &[s.page, s.card, s.popover, s.panel]),
        control("sidebar icons", p.sidebar_muted_foreground, &side),
        control("warning fill of a full bar", p.warning, &[("bar track", p.border.over(s.page.1))]),
        // The folder dots and the tabs' marks use the status words' colours.
        control("primary as an icon", p.primary, &[s.popover, s.sidebar]),
        control("navigator mark (25%)", p.muted_foreground.with_alpha(64), &[s.page]),
        control("primary fill", p.primary, &[s.page, s.card, s.popover]),
        control("input border", p.input, &[s.page, s.popover]),
        control("chosen fill", p.chosen, &[s.popover, s.page]),
        control("open row fill", p.sidebar_row_active, &[s.sidebar]),
        control("hover fill", p.sidebar_row_hover, &[s.sidebar]),
        control("menu hover fill", p.accent, &[s.popover, s.page]),
    ];
    uses.retain(|u| !u.on.is_empty());
    uses
}

/// What fails and stays: (theme name, or `*` for every theme; what; surface, or `*`; reason).
const ALLOWED: &[(&str, &str, &str, &str)] = &[
    (
        "*",
        "navigator mark (25%)",
        "*",
        "a map of the turns beside the conversation, faint as t3code's until pointed at; the \
         turns in view are stronger, and every turn is also reached by scrolling",
    ),
    (
        "*",
        "warning fill of a full bar",
        "*",
        "amber, as t3code's; the bar's numbers are written beside it",
    ),
    (
        "*",
        "input border",
        "*",
        "the theme's (t3code's `--input`, Zed's `border`) border colour; a field also shows by its \
         fill, its label and its place, so its edge is not what identifies it",
    ),
    (
        "*",
        "chosen fill",
        "*",
        "a fill at 3:1 would outshout its own text; the chosen part also has full-strength text \
         while the others are muted, and the steps are checked below",
    ),
    (
        "*",
        "open row fill",
        "*",
        "a wash, as t3code's and Zed's; the three steps are checked below",
    ),
    (
        "*",
        "hover fill",
        "*",
        "a wash that follows the pointer, which is its own sign",
    ),
    (
        "*",
        "menu hover fill",
        "*",
        "a wash that follows the pointer, which is its own sign",
    ),
];

fn allowed(theme: &str, what: &str, surface: &str) -> Option<usize> {
    ALLOWED.iter().position(|(t, w, s, _)| {
        (*t == "*" || *t == theme) && *w == what && (*s == "*" || *s == surface)
    })
}

#[test]
fn every_text_and_control_has_its_contrast_in_every_shipped_theme() {
    let mut failures = Vec::new();
    let mut needed = vec![false; ALLOWED.len()];
    for theme in Themes::new(Vec::new()).all() {
        let s = surfaces(theme);
        for u in uses(&theme.palette, &s) {
            for (surface, fill) in &u.on {
                let got = contrast(u.ink.over(*fill), *fill);
                if got >= u.least {
                    continue;
                }
                match allowed(&theme.name, u.what, surface) {
                    Some(ix) => needed[ix] = true,
                    None => failures.push(format!(
                        "{}: {} on {surface}: {got:.2} < {}",
                        theme.name, u.what, u.least
                    )),
                }
            }
        }
    }
    let stale: Vec<_> = ALLOWED
        .iter()
        .zip(needed)
        .filter(|(_, needed)| !needed)
        .map(|((t, w, s, _), _)| format!("{t}: {w} on {s}"))
        .collect();
    assert!(
        failures.is_empty() && stale.is_empty(),
        "{} failures:\n{}\nallowed but not needed:\n{}",
        failures.len(),
        failures.join("\n"),
        stale.join("\n")
    );
}

/// Hover, the open row and the chosen part grow in strength, in every theme (flaws 32 and 33).
#[test]
fn hover_open_and_chosen_grow_in_strength_in_every_shipped_theme() {
    for theme in Themes::new(Vec::new()).all() {
        let p = &theme.palette;
        let s = surfaces(theme);
        let strength = |fill: Color, on: Color| contrast(fill.over(on), on);
        let hover = strength(p.sidebar_row_hover, s.sidebar.1);
        let open = strength(p.sidebar_row_active, s.sidebar.1);
        let chosen = strength(p.chosen, s.page.1);
        let menu_hover = strength(p.accent, s.page.1);
        let name = &theme.name;
        assert!(hover >= 1.05, "{name}: a hovered row shows ({hover:.3})");
        assert!(menu_hover >= 1.05, "{name}: a hovered button shows ({menu_hover:.3})");
        assert!(open > hover * 1.03, "{name}: the open row ({open:.3}) over hover ({hover:.3})");
        assert!(
            chosen > open.max(menu_hover) * 1.03,
            "{name}: chosen ({chosen:.3}) over the open row ({open:.3})"
        );
    }
}

/// Where a bright status colour is named outside the themes, with how often: each a fill, a tint,
/// an edge or a highlight. A colour of text or of an icon is the `_foreground` one.
const BRIGHT_FILLS: &[(&str, usize)] = &[
    // The tints of the badges.
    ("design/badge.rs", 4),
    // The destructive button's fill, its edge, its hover, and the outline one's hover wash.
    ("design/button.rs", 4),
    // The tints of the gallery's session-row pills.
    ("design/list_row.rs", 3),
    // The square of a subagent's Stop.
    ("panel/subagents.rs", 1),
    // The edge of a field that failed, and the fill of a budget bar that is nearly full.
    ("settings/render.rs", 3),
    // The edge of the project dialog's name field with a mistake under it.
    ("sidebar/project_dialog.rs", 1),
    // The tint and the edge of an approval.
    ("thread/composer/panel.rs", 2),
    // The fill of the composer's Stop.
    ("thread/composer/view.rs", 1),
    // The fill of a full context bar.
    ("thread/details.rs", 1),
    // The highlights of Find.
    ("thread/view.rs", 1),
];

/// Whether `line` names one of the bright status colours of a palette.
fn names_bright(line: &str) -> bool {
    ["success", "warning", "info", "error", "destructive"]
        .iter()
        .any(|name| {
            let named = format!("palette.{name}");
            line.match_indices(&named).any(|(at, _)| {
                !line[at + named.len()..]
                    .starts_with(|c: char| c == '_' || c == '(' || c.is_alphanumeric())
            })
        })
}

/// The check above is of the palettes; this one is of the views, which the palettes cannot tell
/// apart: a bright status colour as text is under 4.5:1 (amber is 2.1:1 on white).
#[test]
fn the_bright_status_colours_are_only_fills() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = std::collections::BTreeMap::new();
    let mut folders = vec![root.clone()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).expect("read the sources").flatten() {
            let path = entry.path();
            let name = path
                .strip_prefix(&root)
                .expect("under src")
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                if !matches!(name.as_str(), "theme" | "gallery") && !name.ends_with("tests") {
                    folders.push(path);
                }
            } else if name.ends_with(".rs")
                && name != "design/tokens.rs"
                && !name.ends_with("tests.rs")
            {
                let source = std::fs::read_to_string(&path).expect("read a source file");
                // Unit tests at the end of a module compare fills.
                let count = source
                    .replace("\r", "")
                    .split("#[cfg(test)]\nmod tests")
                    .next()
                    .unwrap_or("")
                    .lines()
                    .filter(|line| names_bright(line))
                    .count();
                if count > 0 {
                    found.insert(name, count);
                }
            }
        }
    }
    let allowed = BRIGHT_FILLS
        .iter()
        .map(|(name, count)| (name.to_string(), *count))
        .collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(
        found, allowed,
        "a new use of a bright status colour: text and icons take `..._foreground`; a new fill \
         is listed in BRIGHT_FILLS"
    );
}
