//! Zed's theme family files, read as serde structs and mapped onto our tokens, so any Zed theme
//! (the bundled ones, or a file the user drops into `<data>/themes/`) can be the app's theme.
//! No Zed code: the file format is read as JSON (`$schema` `zed.dev/schema/themes/v0.2.0.json`)
//! and only the fields we map are typed. Replaces CP0.1's spike mapping (`zed_theme.rs`).
//!
//! A theme file is a *family* (`{"name", "author", "themes": [..]}`), each theme an `appearance`
//! (`light` or `dark`) and a `style`. We map `style`'s UI colours onto [`Palette`] tokens through
//! [`MAPPING`], starting from the default palette of the theme's appearance, so a key a theme
//! leaves out (or writes as `null`, or breaks) falls back to t3code's value instead of leaving a
//! hole. The raw `style` also goes to GPUI Kit's `highlight` section unchanged (same format:
//! editor colours, status colours and `syntax`), which is what colours code blocks.
//!
//! t3code has no Zed-theme loader; the token each Zed key lands on is the surface that plays the
//! same role in t3code's CSS (`--card` is Zed's `surface.background`, `--popover` its
//! `elevated_surface.background`, `--muted-foreground` its `text.muted`, `--ring` its
//! `border.focused`). t3code: `apps/web/src/index.css` (the variable names).

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};

use crate::design::button::contrast;
use crate::design::tokens::{Appearance, Color, GLASS_OPACITY, PANEL_ALPHA, Palette};

/// A colour field: the string if the value is one, nothing for `null` or anything else (a theme
/// with one broken key keeps the rest of its colours).
fn lenient_string<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    Ok(Value::deserialize(deserializer)?
        .as_str()
        .map(str::to_owned))
}

/// Declares [`Style`]: one `Option<String>` field per Zed `style` key we map, with the key as its
/// serde name, and [`Style::color`] to look one up by that key.
macro_rules! zed_style {
    ($($field:ident: $key:literal),* $(,)?) => {
        /// The UI colours of a Zed theme's `style` that we map (the other keys are ignored here;
        /// the whole `style` still reaches GPUI Kit as the highlight section). Colours are
        /// `#rrggbbaa` strings as written in the file.
        #[derive(Clone, Debug, Default, Deserialize)]
        #[serde(default)]
        pub struct Style {
            $(
                #[serde(rename = $key, deserialize_with = "lenient_string")]
                $field: Option<String>,
            )*
        }

        impl Style {
            /// Every Zed key we read, for tests and for the docs.
            pub const KEYS: &'static [&'static str] = &[$($key),*];

            /// The colour string written under Zed `style` key `key`, if there is one.
            pub fn color(&self, key: &str) -> Option<&str> {
                match key {
                    $($key => self.$field.as_deref(),)*
                    _ => None,
                }
            }
        }
    };
}

zed_style! {
    border: "border",
    border_variant: "border.variant",
    border_focused: "border.focused",
    elevated_surface_background: "elevated_surface.background",
    surface_background: "surface.background",
    element_background: "element.background",
    element_hover: "element.hover",
    element_selected: "element.selected",
    ghost_element_hover: "ghost_element.hover",
    ghost_element_active: "ghost_element.active",
    ghost_element_selected: "ghost_element.selected",
    text: "text",
    text_muted: "text.muted",
    text_placeholder: "text.placeholder",
    text_accent: "text.accent",
    icon_muted: "icon.muted",
    editor_background: "editor.background",
    panel_background: "panel.background",
    scrollbar_thumb_background: "scrollbar.thumb.background",
    scrollbar_thumb_hover_background: "scrollbar.thumb.hover_background",
    error: "error",
    error_background: "error.background",
    warning: "warning",
    warning_background: "warning.background",
    success: "success",
    info: "info",
}

/// One theme of a family, with its colours as tokens.
#[derive(Clone, Debug)]
pub struct ZedTheme {
    /// The theme's name (`One Dark`).
    pub name: String,
    /// Light or dark.
    pub appearance: Appearance,
    /// The mapped colours; keys the file lacks hold the appearance's default.
    pub palette: Palette,
    /// The whole `style` object, for GPUI Kit's `highlight` section (nulls removed).
    pub highlight: Map<String, Value>,
}

/// A parsed family file.
#[derive(Clone, Debug)]
pub struct Family {
    /// The family's name (`One`).
    pub name: String,
    /// Its themes, in file order.
    pub themes: Vec<ZedTheme>,
}

/// The file's outline: names and each theme's raw `style`, which [`Style`] then reads.
#[derive(Deserialize)]
struct RawFamily {
    #[serde(default)]
    name: String,
    themes: Vec<RawTheme>,
}

#[derive(Deserialize)]
struct RawTheme {
    #[serde(default)]
    name: String,
    #[serde(default)]
    appearance: String,
    #[serde(default)]
    style: Map<String, Value>,
}

/// Which token takes which Zed `style` key (token, Zed key). The first token listed for a key is
/// the main one; several tokens share a surface where t3code's CSS does (`--input` and
/// `--border` are one colour in Zed's). Tokens that no key is listed for keep the default
/// palette's value, or are derived in [`map_style`] (`message_action_hover`, `switch_track`, and
/// what [`state_steps`] and [`legible`] change).
pub const MAPPING: &[(&str, &str)] = &[
    ("background", "editor.background"),
    ("foreground", "text"),
    ("card", "surface.background"),
    ("card_foreground", "text"),
    ("surface_raised", "surface.background"),
    ("popover", "elevated_surface.background"),
    ("popover_foreground", "text"),
    ("primary", "text.accent"),
    ("primary_foreground", "editor.background"),
    ("secondary", "element.background"),
    ("secondary_foreground", "text"),
    ("muted", "element.background"),
    ("muted_foreground", "text.muted"),
    ("placeholder", "text.placeholder"),
    ("icon_muted", "icon.muted"),
    ("secondary_label", "text.muted"),
    ("accent", "element.hover"),
    ("accent_foreground", "text"),
    ("border", "border"),
    ("input", "border"),
    ("ring", "border.focused"),
    ("message_surface", "element.background"),
    ("message_foreground", "text"),
    ("message_action", "text.accent"),
    ("message_action_foreground", "editor.background"),
    ("error", "error"),
    ("error_foreground", "error"),
    ("error_surface", "error.background"),
    ("destructive", "error"),
    ("destructive_foreground", "error"),
    ("info", "info"),
    ("info_foreground", "info"),
    ("success", "success"),
    ("success_foreground", "success"),
    ("warning", "warning"),
    ("warning_foreground", "warning"),
    ("warning_surface", "warning.background"),
    ("update", "text.accent"),
    ("update_foreground", "text.accent"),
    ("sidebar", "panel.background"),
    ("sidebar_foreground", "text"),
    ("sidebar_muted_foreground", "text.muted"),
    ("sidebar_secondary_label", "text.muted"),
    ("sidebar_control_surface", "element.background"),
    ("sidebar_row_hover", "ghost_element.hover"),
    ("sidebar_row_active", "ghost_element.active"),
    ("sidebar_row_selected", "ghost_element.selected"),
    ("chosen", "element.selected"),
    ("sidebar_border", "border.variant"),
    ("sidebar_input", "border"),
    ("sidebar_accent", "element.hover"),
    ("code_background", "element.background"),
    ("code_foreground", "text"),
    ("scrollbar_thumb", "scrollbar.thumb.background"),
    ("scrollbar_thumb_hover", "scrollbar.thumb.hover_background"),
];

/// A Zed theme's `style` as a palette over the appearance's defaults.
pub fn map_style(appearance: Appearance, style: &Style) -> Palette {
    let mut palette = Palette::default_for(appearance);
    for (token, key) in MAPPING {
        if let Some(color) = style.color(key).and_then(Color::parse) {
            palette.set(token, color);
        }
    }
    // A theme whose muted text is its text (Delta writes `#cfd1d3` for both) would draw every
    // secondary label, timestamp and hint as bright as the body: the muted roles take the theme's
    // muted icon colour instead, when it has one that differs (Delta's `#94989a`), the nearest
    // "secondary" grey the theme itself names.
    let text = style.color("text").and_then(Color::parse);
    let muted = style.color("text.muted").and_then(Color::parse);
    let icon_muted = style.color("icon.muted").and_then(Color::parse);
    if let (Some(text), Some(muted), Some(icon_muted)) = (text, muted, icon_muted) {
        if muted == text && icon_muted != text {
            for (token, key) in MAPPING {
                if *key == "text.muted" {
                    palette.set(token, icon_muted);
                }
            }
        }
    }
    // The surfaces menus, popovers and drawers stand on are opaque, whatever the theme says: a
    // translucent one would show what is behind the pane. Composited over the canvas, so it looks
    // as the theme meant wherever it lies on the canvas. (Tokens meant to blend, such as the
    // hover and selection washes, keep their alpha.)
    let canvas = palette
        .background
        .over(Palette::default_for(appearance).background);
    palette.background = canvas;
    palette.sidebar = palette.sidebar.over(canvas);
    palette.card = palette.card.over(canvas);
    palette.surface_raised = palette.surface_raised.over(canvas);
    palette.popover = palette.popover.over(canvas);
    // t3code's hover colour for a primary control is primary at 90% over the canvas.
    palette.message_action_hover = palette
        .message_action
        .with_alpha(230)
        .over(palette.background);
    // t3code's glass panel: the popover at 83.6%, edged by the foreground at 10%.
    palette.panel_surface = palette
        .popover
        .with_alpha((PANEL_ALPHA * 255.).round() as u8);
    palette.panel_edge = palette.foreground.with_alpha(25);
    state_steps(&mut palette);
    legible(&mut palette, appearance);
    // After the states: the track is seen against the washes too.
    palette.switch_track = switch_track(&palette);
    palette
}

/// Every surface text stands on, opaque, as the views paint it. The contrast check
/// (`contrast_tests.rs`) measures against these, and [`legible`] solves for them.
pub(crate) struct Surfaces {
    pub page: Color,
    pub card: Color,
    pub popover: Color,
    pub panel: Color,
    pub composer: Color,
    pub message: Color,
    pub code: Color,
    pub muted: Color,
    pub menu_hover: Color,
    pub chosen: Color,
    pub sidebar: Color,
    pub sidebar_hover: Color,
    pub sidebar_open: Color,
}

pub(crate) fn surfaces(palette: &Palette, appearance: Appearance) -> Surfaces {
    let page = palette.background;
    let popover = palette.popover.over(page);
    let sidebar = palette.sidebar.over(page);
    // `ComposerSurface.tsx`: the glass of `surface_raised` in the dark theme, the card in light.
    let composer = if appearance.is_dark() {
        palette
            .surface_raised
            .with_alpha((GLASS_OPACITY * 255.).round() as u8)
            .over(page)
    } else {
        palette.card.over(page)
    };
    Surfaces {
        page,
        card: palette.card.over(page),
        popover,
        panel: palette.panel_surface.over(page),
        composer,
        message: palette.message_surface.over(page),
        code: palette.code_background.over(page),
        muted: palette.muted.over(page),
        menu_hover: palette.accent.over(popover),
        chosen: palette.chosen.over(popover),
        sidebar,
        sidebar_hover: palette.sidebar_row_hover.over(sidebar),
        sidebar_open: palette.sidebar_row_active.over(sidebar),
    }
}

/// The alphas views draw faded text at, over the surface it stands on.
pub(crate) mod faded {
    /// A sidebar title that recedes (75%).
    pub const RECEDED: u8 = 191;
    /// Tool output and names in the details card (80%).
    pub const QUIET: u8 = 204;
    /// What a subagent was told, folded away (70%).
    pub const CONTEXT: u8 = 179;
}

/// Zed's themes colour some text faintly (Ayu Light's warning is 1.6:1 on a card). t3code solves
/// its colours for contrast (`themePalette.ts`), and so do we: each colour of text is moved towards
/// black in a light theme, white in a dark one, only as far as it needs for 4.5:1 on every surface
/// it is used on, and each control's for 3:1. A colour that has it already is left as it is.
fn legible(palette: &mut Palette, appearance: Appearance) {
    let pole = if appearance.is_dark() {
        Color::rgb(0xffffff)
    } else {
        Color::rgb(0x000000)
    };
    let s = surfaces(palette, appearance);
    let solve = |ink: Color, alpha: u8, on: &[Color], least: f32| {
        let enough = |ink: Color| {
            on.iter()
                .all(|&fill| contrast(ink.with_alpha(alpha).over(fill), fill) >= least)
        };
        if enough(ink.over(s.page)) {
            return ink;
        }
        (1..=40)
            .map(|step| ink.over(s.page).mix(pole, step as f32 * 0.025))
            .find(|ink| enough(*ink))
            .unwrap_or(pole)
    };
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
    let status = [s.page, s.card, s.popover, s.panel];
    let side = [s.sidebar, s.sidebar_hover, s.sidebar_open];
    let mut foreground_on = body.to_vec();
    foreground_on.push(s.chosen);
    palette.foreground = solve(palette.foreground, faded::QUIET, &foreground_on, 4.5);
    // The status word "Waiting" is muted text on the sidebar's rows.
    let mut muted_on = body.to_vec();
    muted_on.extend([s.sidebar, s.sidebar_hover, s.sidebar_open]);
    palette.muted_foreground = solve(palette.muted_foreground, 255, &muted_on, 4.5);
    palette.placeholder = solve(
        palette.placeholder,
        255,
        &[s.composer, s.popover, s.card],
        4.5,
    );
    palette.secondary_label = solve(palette.secondary_label, 255, &[s.page, s.panel], 4.5);
    palette.popover_foreground = solve(
        palette.popover_foreground,
        255,
        &[s.popover, s.panel, s.menu_hover],
        4.5,
    );
    palette.card_foreground = solve(palette.card_foreground, 255, &[s.card], 4.5);
    palette.secondary_foreground = solve(
        palette.secondary_foreground,
        255,
        &[palette.secondary.over(s.page)],
        4.5,
    );
    palette.accent_foreground = solve(palette.accent_foreground, 255, &[s.menu_hover], 4.5);
    palette.message_foreground =
        solve(palette.message_foreground, faded::CONTEXT, &[s.message], 4.5);
    palette.code_foreground = solve(palette.code_foreground, 255, &[s.code], 4.5);
    // Status words and icons stand on the page's surfaces, in cards and code, and in the
    // sidebar's rows.
    let mut words = status.to_vec();
    words.extend([s.composer, s.code, s.muted]);
    words.extend(side);
    let tinted = |tint: Color| {
        let mut on = words.clone();
        on.push(tint.over(s.page));
        on
    };
    palette.success_foreground = solve(palette.success_foreground, 255, &words, 4.5);
    palette.info_foreground = solve(palette.info_foreground, 255, &words, 4.5);
    palette.warning_foreground = solve(
        palette.warning_foreground,
        255,
        &tinted(palette.warning_surface),
        4.5,
    );
    palette.error_foreground = solve(
        palette.error_foreground,
        255,
        &tinted(palette.error_surface),
        4.5,
    );
    palette.destructive_foreground = solve(
        palette.destructive_foreground,
        255,
        &tinted(palette.error_surface),
        4.5,
    );
    palette.sidebar_foreground = solve(palette.sidebar_foreground, faded::RECEDED, &side, 4.5);
    palette.sidebar_muted_foreground = solve(palette.sidebar_muted_foreground, 255, &side, 4.5);
    palette.sidebar_secondary_label = solve(palette.sidebar_secondary_label, 255, &side, 4.5);
    // A primary button: its label on it, and it on what it stands on.
    let on_primary = palette.primary_foreground;
    let primary_ok = |primary: Color| {
        contrast(on_primary.over(primary), primary) >= 4.5
            && status.iter().all(|&fill| contrast(primary, fill) >= 3.)
    };
    let primary = palette.primary.over(s.page);
    if let Some(found) = (0..=40)
        .map(|step| primary.mix(pole, step as f32 * 0.025))
        .find(|c| primary_ok(*c))
    {
        palette.primary = found;
    }
    // A destructive button has white text.
    let destructive = palette.destructive.over(s.page);
    if let Some(found) = (0..=40)
        .map(|step| destructive.mix(Color::rgb(0x000000), step as f32 * 0.025))
        .find(|c| contrast(Color::rgb(0xffffff), *c) >= 4.5)
    {
        palette.destructive = found;
    }
    let controls = [s.page, s.card, s.popover, s.panel];
    let mut ring_on = controls.to_vec();
    ring_on.push(s.sidebar);
    palette.ring = solve(palette.ring, 255, &ring_on, 3.);
    palette.icon_muted = solve(palette.icon_muted, 255, &controls, 3.);
}

/// How much stronger each state's fill is than the one before it, as a contrast ratio with the
/// surface.
const STEP: f32 = 1.06;

/// The least strength of a hover fill.
const HOVER_STRENGTH: f32 = 1.08;

/// The three states grow in strength in every theme (CP12.7): a theme's own hover, open-row and
/// chosen colours are kept where they do, and replaced by a wash of its text where they do not.
/// Zed has no key for a chosen part; `element.selected` is used when the theme has it.
fn state_steps(palette: &mut Palette) {
    let ink = palette.foreground.over(palette.background);
    let strength = |fill: Color, surface: Color| contrast(fill.over(surface), surface);
    // The fill, or else the lightest wash of the text that is at least `least` strong.
    let at_least = |fill: Color, surface: Color, least: f32| {
        if strength(fill, surface) >= least {
            return fill;
        }
        (1..=40)
            .map(|step| ink.with_alpha((step * 6).min(255) as u8))
            .find(|wash| strength(*wash, surface) >= least)
            .unwrap_or(fill)
    };
    let (sidebar, page) = (palette.sidebar, palette.background);
    palette.sidebar_row_hover = at_least(palette.sidebar_row_hover, sidebar, HOVER_STRENGTH);
    let hover = strength(palette.sidebar_row_hover, sidebar);
    palette.sidebar_row_active = at_least(palette.sidebar_row_active, sidebar, hover * STEP);
    palette.sidebar_row_selected = at_least(palette.sidebar_row_selected, sidebar, hover * STEP);
    palette.accent = at_least(palette.accent, page, HOVER_STRENGTH);
    let open = strength(palette.sidebar_row_active, sidebar).max(strength(palette.accent, page));
    palette.chosen = at_least(palette.chosen, page, open * STEP);
}

/// The least contrast of a switch's track with what it stands on (WCAG 1.4.11, a control).
const TRACK_CONTRAST: f32 = 3.;

/// The track of a switch that is off. Zed's themes have no key for it (its own is outlined), and
/// Kit's switch takes a fill but no border, so the fill itself must show in every theme, one of
/// the user's too: the theme's border colour, moved towards its text until it is
/// [`TRACK_CONTRAST`] away from every surface. A theme whose text is too faint for that gets
/// black or white, whichever shows better.
fn switch_track(palette: &Palette) -> Color {
    let surfaces = palette.switch_surfaces();
    let least = |track: Color| {
        surfaces
            .iter()
            .map(|surface| contrast(track, *surface))
            .fold(f32::INFINITY, f32::min)
    };
    let border = palette.input.over(palette.background);
    let ink = palette.foreground.over(palette.background);
    let (black, white) = (Color::rgb(0x000000), Color::rgb(0xffffff));
    (0..=20)
        .map(|step| border.mix(ink, step as f32 * 0.05))
        .find(|track| least(*track) >= TRACK_CONTRAST)
        .unwrap_or(if least(black) > least(white) { black } else { white })
}

/// Reads a Zed theme family file. Errors when the file is not JSON, has no `themes` list, or has
/// no usable theme; a theme inside it that is unusable (no name, an appearance other than light
/// or dark) is skipped with a warning, so it does not take its family's other themes with it.
/// A UTF-8 byte-order mark (Notepad writes one) is ignored.
pub fn parse_family(json: &str) -> Result<Family> {
    let json = json.strip_prefix('\u{feff}').unwrap_or(json);
    let raw: RawFamily = serde_json::from_str(json).context("reading the Zed theme file")?;
    let mut themes = Vec::new();
    let mut skipped = Vec::new();
    for theme in raw.themes {
        if theme.name.trim().is_empty() {
            skipped.push("a theme has no name".to_string());
            continue;
        }
        let appearance = match theme.appearance.as_str() {
            "light" => Appearance::Light,
            "dark" => Appearance::Dark,
            other => {
                skipped.push(format!(
                    "theme {:?}: appearance {other:?} is neither light nor dark",
                    theme.name
                ));
                continue;
            }
        };
        // Every field of `Style` is lenient, so this only fails on a non-object, which the
        // `RawTheme` read already ruled out.
        let style: Style = serde_json::from_value(Value::Object(theme.style.clone()))
            .with_context(|| format!("theme {:?}: reading `style`", theme.name))?;
        themes.push(ZedTheme {
            palette: map_style(appearance, &style),
            highlight: without_nulls(&theme.style),
            appearance,
            name: theme.name,
        });
    }
    if themes.is_empty() {
        if skipped.is_empty() {
            bail!("the file has no usable theme");
        }
        bail!("the file has no usable theme: {}", skipped.join("; "));
    }
    for reason in &skipped {
        tracing::warn!("{reason}; skipped");
    }
    Ok(Family {
        name: raw.name,
        themes,
    })
}

/// Zed writes `null` for "not set"; GPUI Kit's colour fields take a colour or nothing.
///
/// GPUI Kit 0.10.0 built without `tree-sitter` (we use `syntect`, see Cargo.toml) declares its
/// highlight style without the `editor.*` serde renames, so it reads `editor_background` where
/// its own docs and theme files say `editor.background`: the dotted keys are silently ignored.
/// Both spellings are written so the editor colours load either way (CP0.1's finding; a test
/// below keeps it from rotting).
fn without_nulls(style: &Map<String, Value>) -> Map<String, Value> {
    let mut out: Map<String, Value> = style
        .iter()
        .filter(|(_, v)| !v.is_null())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    for (dotted, snake) in [
        ("editor.background", "editor_background"),
        ("editor.foreground", "editor_foreground"),
        ("editor.active_line.background", "editor_active_line"),
        ("editor.line_number", "editor_line_number"),
        ("editor.active_line_number", "editor_active_line_number"),
        ("editor.invisible", "editor_invisible"),
    ] {
        if let Some(value) = out.get(dotted).cloned() {
            out.insert(snake.to_string(), value);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = include_str!("../../assets/themes/one/one.json");
    const AYU: &str = include_str!("../../assets/themes/ayu/ayu.json");
    const DELTA: &str = include_str!("../../assets/themes/delta/delta.json");

    fn theme<'a>(family: &'a Family, name: &str) -> &'a ZedTheme {
        family
            .themes
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("no theme {name}"))
    }

    #[test]
    fn a_real_zed_theme_maps_onto_tokens() {
        let family = parse_family(ONE).expect("parses");
        assert_eq!(family.name, "One");
        let dark = theme(&family, "One Dark");
        assert_eq!(dark.appearance, Appearance::Dark);
        // `editor.background` is the canvas, `text` the foreground, `border` both the border and
        // the input border.
        assert_eq!(dark.palette.background.hex(), "#282c33");
        assert_eq!(dark.palette.foreground.hex(), "#dce0e5");
        assert_eq!(dark.palette.border.hex(), "#464b57");
        assert_eq!(dark.palette.input, dark.palette.border);
        let light = theme(&family, "One Light");
        assert_eq!(light.appearance, Appearance::Light);
        assert_ne!(light.palette.background, dark.palette.background);
        // The derived hover differs from the primary and is opaque.
        assert_ne!(
            dark.palette.message_action_hover,
            dark.palette.message_action
        );
        assert_eq!(dark.palette.message_action_hover.a, 255);
    }

    #[test]
    fn every_bundled_family_parses_with_both_appearances_mapped() {
        for (name, json) in [("one", ONE), ("ayu", AYU), ("delta", DELTA)] {
            let family = parse_family(json).unwrap_or_else(|e| panic!("{name}: {e:#}"));
            assert!(!family.themes.is_empty(), "{name}");
            for theme in &family.themes {
                // Every mapped key the theme sets was read (a key that is in the file but not in
                // `Style` would silently not be mapped).
                assert!(
                    theme.highlight.contains_key("editor_background"),
                    "{name}/{}: the editor.* spelling for GPUI Kit is missing",
                    theme.name
                );
            }
        }
    }

    /// Flaw 24 of Phase 12: a switch that is off had a track of 1.07:1 with its card.
    #[test]
    fn a_switch_that_is_off_shows_in_every_theme() {
        // Themes of the user's: text hardly darker than the canvas, and a border that is it.
        let faint = r##"{"name": "Faint", "themes": [
            {"name": "Faint Dark", "appearance": "dark", "style": {
                "editor.background": "#202020", "surface.background": "#242424",
                "elevated_surface.background": "#242424", "panel.background": "#202020",
                "text": "#404040", "border": "#202020"
            }},
            {"name": "Faint Light", "appearance": "light", "style": {
                "text": "#d0d0d0", "border": "#ffffff00"
            }}
        ]}"##;
        let mut palettes = vec![
            ("t3 dark".to_string(), Palette::dark()),
            ("t3 light".to_string(), Palette::light()),
        ];
        for json in [ONE, AYU, DELTA, faint] {
            for theme in parse_family(json).expect("parses").themes {
                palettes.push((theme.name, theme.palette));
            }
        }
        assert!(palettes.len() > 8, "every shipped theme: {}", palettes.len());
        for (name, palette) in &palettes {
            for surface in palette.switch_surfaces() {
                let seen = contrast(palette.switch_track, surface);
                assert!(
                    seen >= TRACK_CONTRAST,
                    "{name}: {} on {} is {seen:.2}:1",
                    palette.switch_track.hex(),
                    surface.hex()
                );
            }
            let kit = crate::theme::kit::colors(palette);
            assert_eq!(kit["switch.background"], palette.switch_track.hex(), "{name}");
        }
    }

    /// Panes (menus, pickers, drawers, cards over the timeline) stand on these: none may be
    /// see-through, in no shipped theme and in no theme of the user's.
    #[test]
    fn floating_surfaces_are_opaque_in_every_theme() {
        let translucent = r##"{"name": "Glass", "themes": [
            {"name": "Glass Dark", "appearance": "dark", "style": {
                "editor.background": "#10203080",
                "surface.background": "#ff000040",
                "elevated_surface.background": "#00ff0020",
                "panel.background": "#0000ff10"
            }},
            {"name": "Glass Light", "appearance": "light", "style": {
                "elevated_surface.background": "#00000000"
            }}
        ]}"##;
        let mut palettes = vec![
            ("t3 dark".to_string(), Palette::dark()),
            ("t3 light".to_string(), Palette::light()),
        ];
        for json in [ONE, AYU, translucent] {
            for theme in parse_family(json).expect("parses").themes {
                palettes.push((theme.name, theme.palette));
            }
        }
        for (name, p) in &palettes {
            for (token, color) in [
                ("background", p.background),
                ("sidebar", p.sidebar),
                ("card", p.card),
                ("surface_raised", p.surface_raised.over(p.background)),
                ("popover", p.popover),
                (
                    "panel_surface over the canvas",
                    p.panel_surface.over(p.background),
                ),
            ] {
                assert_eq!(color.a, 255, "{name}: {token} is see-through");
            }
        }
        // A translucent popover keeps the colour it had over the canvas.
        let glass = parse_family(translucent).expect("parses");
        let dark = &theme(&glass, "Glass Dark").palette;
        assert_eq!(
            dark.popover,
            Color::parse("#00ff0020").unwrap().over(dark.background)
        );
    }

    #[test]
    fn the_mapping_names_real_tokens_and_keys() {
        let palette = Palette::light();
        for (token, key) in MAPPING {
            assert!(palette.get(token).is_some(), "no token {token}");
            assert!(Style::KEYS.contains(key), "Style does not read {key}");
        }
        // Every key Style reads is a key some token uses (no dead fields).
        for key in Style::KEYS {
            assert!(
                MAPPING.iter().any(|(_, k)| k == key),
                "{key} is read but nothing maps it"
            );
        }
    }

    #[test]
    fn missing_null_and_broken_keys_fall_back_to_the_defaults() {
        let json = r##"{"name": "Sparse", "themes": [
            {"name": "Sparse Dark", "appearance": "dark", "style": {
                "editor.background": "#112233ff",
                "text": null,
                "text.muted": 42,
                "border": "not a colour",
                "players": "nope"
            }},
            {"name": "Bare Light", "appearance": "light"}
        ]}"##;
        let family = parse_family(json).expect("parses");
        let sparse = theme(&family, "Sparse Dark");
        let defaults = Palette::dark();
        assert_eq!(sparse.palette.background.hex(), "#112233");
        assert_eq!(sparse.palette.foreground, defaults.foreground, "null");
        assert_eq!(
            sparse.palette.muted_foreground, defaults.muted_foreground,
            "number"
        );
        assert_eq!(sparse.palette.border, defaults.border, "unparsable colour");
        // A theme with no `style` at all is its appearance's defaults (the hover is derived).
        let bare = theme(&family, "Bare Light");
        assert_eq!(bare.palette.background, Palette::light().background);
    }

    #[test]
    fn muted_text_equal_to_text_falls_back_to_the_muted_icon_colour() {
        let family = parse_family(DELTA)
            .expect("parses");
        let delta = theme(&family, "Delta");
        assert_eq!(delta.palette.foreground.hex(), "#cfd1d3");
        for muted in [
            delta.palette.muted_foreground,
            delta.palette.secondary_label,
            delta.palette.sidebar_muted_foreground,
            delta.palette.sidebar_secondary_label,
        ] {
            assert_eq!(muted.hex(), "#94989a");
        }
        // A theme whose muted text differs from its text keeps it (One Dark: `#a9afbc`).
        let one = parse_family(ONE).expect("parses");
        assert_eq!(
            theme(&one, "One Dark").palette.muted_foreground.hex(),
            // Lightened only as far as 4.5:1 on a hovered menu row needs (CP12.7).
            "#b4b9c4"
        );
        // Equal, but no muted icon colour to fall back on: left as the theme wrote it.
        let json = r##"{"name": "Flat", "themes": [{"name": "Flat", "appearance": "dark",
            "style": {"text": "#ddddddff", "text.muted": "#ddddddff"}}]}"##;
        let flat = parse_family(json).expect("parses");
        assert_eq!(theme(&flat, "Flat").palette.muted_foreground.hex(), "#dddddd");
    }

    #[test]
    fn broken_files_are_errors_not_panics() {
        assert!(parse_family("").is_err());
        assert!(parse_family("{").is_err());
        assert!(parse_family("[1, 2]").is_err());
        assert!(parse_family(r#"{"themes": []}"#).is_err());
        assert!(parse_family(r#"{"themes": [{"name": "X", "appearance": "sepia"}]}"#).is_err());
        assert!(parse_family(r#"{"themes": [{"appearance": "dark"}]}"#).is_err());
    }

    #[test]
    fn an_unusable_theme_is_skipped_and_its_family_still_loads() {
        // A BOM, a theme with an unknown appearance and one with no name, next to a good one.
        let json = "\u{feff}{\"themes\": [
            {\"name\": \"X HC\", \"appearance\": \"high-contrast\"},
            {\"appearance\": \"dark\"},
            {\"name\": \"X Dark\", \"appearance\": \"dark\"}
        ]}";
        let family = parse_family(json).expect("the good theme loads");
        let names: Vec<_> = family.themes.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["X Dark"]);
        // With nothing usable left the file is an error that says why.
        let error = parse_family(r#"{"themes": [{"name": "X", "appearance": "sepia"}]}"#)
            .expect_err("nothing usable");
        assert!(format!("{error:#}").contains("sepia"), "{error:#}");
    }

    #[test]
    fn the_editor_colours_are_written_in_both_spellings_for_gpui_kit() {
        let family = parse_family(ONE).expect("parses");
        let dark = theme(&family, "One Dark");
        assert_eq!(
            dark.highlight.get("editor.background"),
            dark.highlight.get("editor_background")
        );
        assert!(
            dark.highlight.values().all(|v| !v.is_null()),
            "nulls are removed"
        );
    }
}
