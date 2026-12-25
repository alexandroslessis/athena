//! The interface and code fonts, and the decision behind them (CP2.1 step 4, 2026-11-18).
//!
//! **Interface: Inter, bundled** (`assets/fonts/inter/`, SIL OFL 1.1: the variable build, upright
//! and italic). t3code draws its interface in Inter (`@fontsource-variable/inter`, first in
//! `--font-sans`) and the reference screenshots are Inter, so the text widths, the look of numerals
//! and the sidebar's truncation match only with Inter. Rendered side by side at 14 px (Inter, Segoe
//! UI Variable Text, Segoe UI, IBM Plex Sans), Segoe is narrower and draws weight 500 as SemiBold.
//! If Inter cannot be loaded the stack falls back to Segoe UI Variable Text, then Segoe UI (always
//! on Windows).
//!
//! **One family for every weight** (CP12.7). DirectWrite names the variable build "Inter Variable
//! Text", and every weight and the italics come from it. The static files used before had no 500
//! or 600: those drew as Regular and Bold, so titles and row labels meant to be medium looked like
//! body text. Regular, Bold and both italics are exactly as wide as the static files drew them.
//! The one static file left, Inter Bold, is not added to the text system: the taskbar badge takes
//! the outlines of its figures from it. Cost: 2.1 MB in the binary (the static files before were
//! 1.4 MB).
//!
//! **Code: Consolas, a Windows system font, not bundled.** t3code's `--font-mono` stack ends in
//! Consolas, which is what the screenshots show on Windows, and it ships with every Windows. Then
//! Cascadia Mono (Windows Terminal, Windows 11), then Lucida Console.
//!
//! t3code: `apps/web/src/index.css` (`@theme` `--font-sans`, `--font-mono`),
//! `apps/web/src/appearanceFonts.ts` (the default stacks), `apps/web/src/main.tsx` (Inter import).

use std::borrow::Cow;

use gpui_kit::{App, Global};

/// The font families the app draws with, already checked to be installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fonts {
    /// The interface font.
    pub ui: String,
    /// The code, path and terminal font.
    pub mono: String,
}

/// The bundled Inter under the name DirectWrite gives the variable build's text optical size (its
/// default).
pub const INTER: &str = "Inter Variable Text";

/// Interface font candidates, best first.
pub const UI_STACK: &[&str] = &[INTER, "Segoe UI Variable Text", "Segoe UI"];

/// Code font candidates, best first.
pub const MONO_STACK: &[&str] = &["Consolas", "Cascadia Mono", "Lucida Console"];

/// GPUI's own platform UI font, used when no candidate is installed.
pub const SYSTEM_UI: &str = ".SystemUIFont";

/// Inter Bold, static: the taskbar badge draws its figures from it (`crate::taskbar::icon`, which
/// reads the outlines of one weight). Not one of the app's text fonts.
pub const INTER_BOLD: &[u8] = include_bytes!("../../assets/fonts/inter/Inter-Bold.ttf");

/// The bundled font files of the text system (Inter, unmodified; licence in
/// `assets/fonts/inter/OFL.txt`).
const BUNDLED: &[&[u8]] = &[
    include_bytes!("../../assets/fonts/inter/InterVariable.ttf"),
    include_bytes!("../../assets/fonts/inter/InterVariable-Italic.ttf"),
];

/// The bundled fonts were added to this app's text system, and the stacks resolved then (listing
/// every system font is not free, and the gallery's token story asks on each render).
struct Installed(Fonts);

impl Global for Installed {}

impl Fonts {
    /// The first installed candidate of each stack; GPUI's own system UI font and Consolas when
    /// none is installed (naming a font that is missing would fail at draw time, so the stacks
    /// are checked here).
    pub fn resolve(installed: &[String]) -> Self {
        let pick = |stack: &[&str], fallback: &str| {
            stack
                .iter()
                .find(|name| installed.iter().any(|have| have == *name))
                .map_or_else(|| fallback.to_string(), |name| (*name).to_string())
        };
        Self {
            ui: pick(UI_STACK, SYSTEM_UI),
            mono: pick(MONO_STACK, "Consolas"),
        }
    }

    /// Adds the bundled fonts to the text system and resolves the stacks against what is then
    /// installed, once per app; later calls return the same answer. A text system that refuses
    /// them (a failed load) leaves the system fonts in charge.
    pub fn install(cx: &mut App) -> Self {
        if let Some(Installed(fonts)) = cx.try_global::<Installed>() {
            return fonts.clone();
        }
        let files: Vec<Cow<'static, [u8]>> = BUNDLED.iter().map(|f| Cow::Borrowed(*f)).collect();
        if let Err(error) = cx.text_system().add_fonts(files) {
            tracing::warn!("the bundled fonts could not be loaded: {error:#}");
        }
        let fonts = Self::resolve(&cx.text_system().all_font_names());
        cx.set_global(Installed(fonts.clone()));
        fonts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{FontStyle, FontWeight, px};

    fn installed(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_string()).collect()
    }

    #[test]
    fn the_first_installed_candidate_wins() {
        let fonts = Fonts::resolve(&installed(&[
            "Segoe UI",
            INTER,
            "Consolas",
            "Cascadia Mono",
        ]));
        assert_eq!(
            (fonts.ui.as_str(), fonts.mono.as_str()),
            (INTER, "Consolas")
        );
        let fonts = Fonts::resolve(&installed(&["Segoe UI", "Cascadia Mono"]));
        assert_eq!(
            (fonts.ui.as_str(), fonts.mono.as_str()),
            ("Segoe UI", "Cascadia Mono")
        );
    }

    #[test]
    fn nothing_installed_falls_back_to_the_system_fonts() {
        let fonts = Fonts::resolve(&[]);
        assert_eq!(fonts.ui, SYSTEM_UI);
        assert_eq!(fonts.mono, "Consolas");
    }

    #[test]
    fn the_bundled_files_are_truetype_fonts() {
        for file in BUNDLED.iter().copied().chain([INTER_BOLD]) {
            // TrueType scaler tag (0x00010000) at the start of the file.
            assert_eq!(&file[..4], &[0, 1, 0, 0]);
        }
        assert_eq!(BUNDLED.len(), 2);
    }

    /// The point of the variable build: one family draws every weight, each heavier than the
    /// last, and italic text has an italic of its own. Measured with the real DirectWrite text
    /// system, as the app shapes it.
    #[test]
    fn one_family_has_every_weight_and_an_italic() {
        let mut cx = crate::testing::headless_app();
        let width = cx.update(|cx| {
            assert_eq!(Fonts::install(cx).ui, INTER, "the variable build is found");
            let text_system = cx.text_system().clone();
            move |weight: f32, style: FontStyle| {
                let mut font = gpui_kit::font(INTER);
                font.weight = FontWeight(weight);
                font.style = style;
                let id = text_system.resolve_font(&font);
                let size = px(40.);
                "The quick brown fox jumps over the lazy dog"
                    .chars()
                    .map(|c| text_system.layout_width(id, size, c).as_f32())
                    .sum::<f32>()
            }
        });
        let upright = [400., 500., 600., 700.].map(|w| width(w, FontStyle::Normal));
        assert!(
            upright.windows(2).all(|pair| pair[1] > pair[0] + 4.),
            "400, 500, 600, 700: {upright:?}"
        );
        // A slanted copy of the upright would be exactly as wide.
        assert_ne!(width(400., FontStyle::Italic), upright[0]);
    }
}
