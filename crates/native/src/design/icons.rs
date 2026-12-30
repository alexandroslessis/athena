//! Icons: Lucide, as t3code uses it. GPUI Kit's default bundle (`Assets`) holds 101 of them (the
//! caption buttons, panels, chevrons, search, settings…); the few more t3code's chrome and rows
//! use are compiled in here on top of it ([`AppAssets`], what every window and test registers as
//! its asset source). Adding an icon is a name in the list below: one that is in neither draws
//! nothing, so a test looks for every name the app's source has.
//!
//! t3code: `apps/web/src/components/Icons.tsx` and the `lucide-react` imports of the sidebar,
//! the header and the buttons.

use std::borrow::Cow;

use gpui_kit::{
    AnyElement, AssetSource, Hsla, IntoElement as _, ParentElement as _, Result, SharedString,
    Styled as _,
    assets::{Assets, IconName, icon_assets},
    component::Icon,
    component::Sizable as _,
    component::Size as KitSize,
    div, img, px,
    prelude::InteractiveElement as _,
};

use crate::dev::ProbeExt as _;

icon_assets!(
    ExtraIcons,
    [
        Archive,
        // The `/` menu's app and report commands (CP12.14).
        CircleGauge,
        Coins,
        Cpu,
        Shrink,
        ArrowUp,
        Brain,
        ChevronsDownUp,
        Columns2,
        ChartColumn,
        CloudUpload,
        // A to-do step to do and one cancelled (CP12.12).
        Circle,
        CircleSlash,
        CircleDashed,
        CircleDot,
        CircleDotDashed,
        // A subagent that was stopped, and one that failed (CP12.1).
        CircleStop,
        X,
        ClipboardList,
        Clock,
        Command,
        CornerDownLeft,
        CornerUpRight,
        Download,
        ExternalLink,
        FileCode,
        FileDiff,
        FileImage,
        FilePen,
        FileSearch,
        // A context compaction, live and in the history (CP10.4).
        FoldVertical,
        FolderPlus,
        GitBranch,
        Lightbulb,
        ListFilter,
        // The `@` menu's kinds (CP12.9).
        ListChecks,
        GitCommitHorizontal,
        ListTree,
        ListPlus,
        Lock,
        // The line of the subagents that have a question (CP12.4).
        MessageCircle,
        MessageCircleQuestionMark,
        MessageSquare,
        MessageSquareWarning,
        OctagonAlert,
        Paperclip,
        Pencil,
        Pin,
        PinOff,
        RotateCcw,
        Rows3,
        ShieldAlert,
        ShieldCheck,
        ShieldOff,
        ShieldQuestionMark,
        Sparkles,
        SquarePen,
        Trash,
        Undo2,
        TextWrap,
        Wrench,
        // The right-click menus and the file view's "Copy path" (CP8.6).
        ClipboardPaste,
        Link,
        // The tree menu's "Open in default app".
        AppWindow,
        Scissors,
        TextCursor,
        // The Files tab's tree menu (CP10.11): New file, Duplicate, Mention in the message.
        AtSign,
        FilePlus,
        Files,
        // A project's glyph icons (CP8.3, `athena_core::project_data::GLYPHS`; the rest of the
        // list is in Kit's bundle or above) and the edit dialog's buttons.
        Code,
        Database,
        FlaskConical,
        FolderCode,
        Gamepad2,
        Image,
        ImagePlus,
        Layers,
        Monitor,
        Music,
        Package,
        Rocket,
        Server,
        Smartphone,
        Terminal,
        // Agents from other folders (CP11.26): the settings page, the composer's chip, the card's row.
        Users,
        Workflow,
        // The palette's actions (CP12.10, `keymap::COMMANDS`).
        AArrowDown,
        AArrowUp,
        ArrowLeftToLine,
        ArrowRightToLine,
        FolderTree,
        SunMoon,
        TextSearch,
    ]
);

/// The Lucide icon of a project glyph name (`athena_core::project_data::GLYPHS`).
pub fn project_glyph(name: &str) -> Option<IconName> {
    Some(match name {
        "folder-code" => IconName::FolderCode,
        "code" => IconName::Code,
        "terminal" => IconName::Terminal,
        "globe" => IconName::Globe,
        "server" => IconName::Server,
        "database" => IconName::Database,
        "bot" => IconName::Bot,
        "sparkles" => IconName::Sparkles,
        "smartphone" => IconName::Smartphone,
        "monitor" => IconName::Monitor,
        "package" => IconName::Package,
        "book-open" => IconName::BookOpen,
        "flask-conical" => IconName::FlaskConical,
        "shield-check" => IconName::ShieldCheck,
        "rocket" => IconName::Rocket,
        "gamepad-2" => IconName::Gamepad2,
        "music" => IconName::Music,
        "image" => IconName::Image,
        "git-branch" => IconName::GitBranch,
        "workflow" => IconName::Workflow,
        "wrench" => IconName::Wrench,
        "layers" => IconName::Layers,
        _ => return None,
    })
}

/// The logos of the editors the details card's "Open in" button and its menu name: t3code's SVGs
/// (`apps/web/src/components/Icons.tsx` and `JetBrainsIcons.tsx` at `b387e3a1`, MIT,
/// `licenses/MIT-t3code.txt`), one file per editor. The names and logos belong to their owners.
pub const EDITOR_ICONS: &[(&str, &str)] = &[
    (
        "icons/editor-zed.svg",
        include_str!("../../assets/icons/editor-zed.svg"),
    ),
    (
        "icons/editor-vscode.svg",
        include_str!("../../assets/icons/editor-vscode.svg"),
    ),
    (
        "icons/editor-vscode-insiders.svg",
        include_str!("../../assets/icons/editor-vscode-insiders.svg"),
    ),
    (
        "icons/editor-vscodium.svg",
        include_str!("../../assets/icons/editor-vscodium.svg"),
    ),
    (
        "icons/editor-cursor.svg",
        include_str!("../../assets/icons/editor-cursor.svg"),
    ),
    (
        "icons/editor-idea.svg",
        include_str!("../../assets/icons/editor-idea.svg"),
    ),
    (
        "icons/editor-pycharm.svg",
        include_str!("../../assets/icons/editor-pycharm.svg"),
    ),
    (
        "icons/editor-webstorm.svg",
        include_str!("../../assets/icons/editor-webstorm.svg"),
    ),
    (
        "icons/editor-rider.svg",
        include_str!("../../assets/icons/editor-rider.svg"),
    ),
    (
        "icons/editor-clion.svg",
        include_str!("../../assets/icons/editor-clion.svg"),
    ),
    (
        "icons/editor-goland.svg",
        include_str!("../../assets/icons/editor-goland.svg"),
    ),
    (
        "icons/editor-rustrover.svg",
        include_str!("../../assets/icons/editor-rustrover.svg"),
    ),
    (
        "icons/editor-phpstorm.svg",
        include_str!("../../assets/icons/editor-phpstorm.svg"),
    ),
    (
        "icons/editor-file-explorer.svg",
        include_str!("../../assets/icons/editor-file-explorer.svg"),
    ),
];

/// An editor's logo, how it is drawn: a picture in its own colours, or, for a logo of one colour
/// (Zed, Cursor: GPUI paints it as a mask), tinted with `tint`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditorLogo {
    /// One of [`EDITOR_ICONS`].
    pub path: &'static str,
    pub tint: Option<Hsla>,
}

/// The logo at `size` px: what the button and the menu row both draw.
pub fn editor_logo(logo: EditorLogo, size: f32) -> AnyElement {
    let drawn = match logo.tint {
        Some(tint) => Icon::empty()
            .path(logo.path)
            .with_size(KitSize::Size(px(size)))
            .text_color(tint)
            .into_any_element(),
        None => img(logo.path).size(px(size)).into_any_element(),
    };
    // The id names the editor of the file (`logo:zed`), so a layout test can tell which logo was
    // drawn.
    let name = logo.path.trim_start_matches("icons/editor-").trim_end_matches(".svg");
    div()
        .id(SharedString::from(format!("logo:{name}")))
        .flex_shrink_0()
        .size(px(size))
        .child(drawn)
        .probe()
        .into_any_element()
}

/// The Python logo in one colour (the details card's Python row, CP11.9): Zed's outline
/// (`assets/icons/file_icons/python.svg` at `dae18d9`, GPL-3.0-or-later), a single-colour mask like
/// the logos above. The logo is the Python Software Foundation's trademark.
pub const PYTHON_PATH: &str = "icons/python.svg";
const PYTHON_SVG: &str = include_str!("../../assets/icons/python.svg");

/// The Python logo at `size` px in `color`; its id (`logo:python`) is for the layout checks.
pub fn python_logo(size: f32, color: Hsla) -> AnyElement {
    div()
        .id("logo:python")
        .flex_shrink_0()
        .size(px(size))
        .text_color(color)
        .child(Icon::empty().path(PYTHON_PATH).with_size(KitSize::Size(px(size))))
        .probe()
        .into_any_element()
}

/// Athena's mark (the glyph of the app icon, no background: `scripts/make-app-icon.py` makes it
/// from `assets/athena/`), a single-colour mask like the logos above.
pub const MARK_PATH: &str = "icons/athena-mark.svg";
const MARK_SVG: &str = include_str!("../../assets/athena/mark.svg");

/// The mark at `size` px in `color`: the in-app logo of the welcome page. (The title bar and the
/// sidebar show the name alone since v0.5.1: the user found the icon at the top left redundant.)
pub fn brand_mark(size: f32, color: Hsla) -> AnyElement {
    div()
        .flex_shrink_0()
        .text_color(color)
        .child(Icon::empty().path(MARK_PATH).with_size(KitSize::Size(px(size))))
        .into_any_element()
}

/// GPUI Kit's default icons plus [`ExtraIcons`], [`EDITOR_ICONS`], [`PYTHON_PATH`] and
/// [`MARK_PATH`]: the app's asset source.
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, svg)) = EDITOR_ICONS.iter().find(|(name, _)| *name == path) {
            return Ok(Some(Cow::Borrowed(svg.as_bytes())));
        }
        if path == MARK_PATH {
            return Ok(Some(Cow::Borrowed(MARK_SVG.as_bytes())));
        }
        if path == PYTHON_PATH {
            return Ok(Some(Cow::Borrowed(PYTHON_SVG.as_bytes())));
        }
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.extend(
            EDITOR_ICONS
                .iter()
                .filter(|(name, _)| name.starts_with(path))
                .map(|(name, _)| SharedString::from(*name)),
        );
        for own in [MARK_PATH, PYTHON_PATH] {
            if own.starts_with(path) {
                paths.push(SharedString::from(own));
            }
        }
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

/// An icon of the shared Lucide catalogue, ready to size and colour.
pub fn icon(name: IconName) -> Icon {
    Icon::new(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `IconName::...` in `text`, a comment's too.
    fn icon_names(text: &str) -> impl Iterator<Item = &str> {
        text.split("IconName::").skip(1).filter_map(|rest| {
            let end = rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len());
            // An icon and not `IconName::ALL` or `IconName::path`.
            let name = &rest[..end];
            let icon = name.starts_with(|c: char| c.is_ascii_uppercase()) && name != "ALL";
            icon.then_some(name)
        })
    }

    /// An icon that is not bundled draws a blank and says so only in the log ("Failed" and
    /// "Stopped" had none in v0.5.13): each one the source names has to be in the app's assets.
    #[test]
    fn every_icon_the_app_names_is_bundled() {
        let known: std::collections::HashMap<String, IconName> =
            IconName::ALL.iter().map(|icon| (format!("{icon:?}"), *icon)).collect();
        let mut folders = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        let (mut seen, mut blank) = (std::collections::HashSet::new(), Vec::new());
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                for name in icon_names(&text) {
                    let bundled = known
                        .get(name)
                        .is_some_and(|icon| AppAssets.load(&icon.path()).is_ok_and(|i| i.is_some()));
                    if seen.insert(name.to_string()) && !bundled {
                        blank.push(format!("{name} ({})", path.display()));
                    }
                }
            }
        }
        assert!(blank.is_empty(), "not in `ExtraIcons`, so drawn as nothing: {blank:#?}");
        // The command table names its icons without `IconName::` (CP12.10: seven rows of the
        // palette had a blank), so they are looked for by value.
        let blank: Vec<&str> = crate::keymap::COMMANDS
            .iter()
            .filter(|c| !AppAssets.load(&c.icon.path()).is_ok_and(|i| i.is_some()))
            .map(|c| c.title)
            .collect();
        assert!(blank.is_empty(), "palette actions without a bundled icon: {blank:#?}");
        assert!(seen.len() > 100, "the source was not read: {}", seen.len());
        let two = "IconName::X, IconName::ALL, IconName::Undo2.path()";
        assert_eq!(icon_names(two).collect::<Vec<_>>(), ["X", "Undo2"]);
    }

    #[test]
    fn every_extra_icon_loads_and_the_defaults_still_do() {
        let assets = AppAssets;
        for name in [
            IconName::SquarePen,
            IconName::FolderPlus,
            IconName::ListFilter,
            IconName::GitBranch,
            IconName::Download,
            IconName::MessageSquare,
            IconName::Command,
            IconName::CircleDashed,
            IconName::CircleDot,
            IconName::CircleDotDashed,
            // The menus' and the file view's (CP8.6): one not bundled draws as a blank.
            IconName::Copy,
            IconName::ClipboardPaste,
            IconName::ExternalLink,
            IconName::Link,
            IconName::Scissors,
            IconName::TextCursor,
            IconName::FoldVertical,
            IconName::Users,
            // From GPUI Kit's own bundle.
            IconName::Settings,
            IconName::PanelLeft,
            IconName::WindowClose,
        ] {
            let path = name.path();
            assert!(
                assets.load(&path).unwrap().is_some(),
                "{path} is not in the app's assets"
            );
        }
        // Every project glyph has its icon, and it loads.
        for name in athena_core::project_data::GLYPHS {
            let icon = project_glyph(name).unwrap_or_else(|| panic!("no icon for {name}"));
            assert!(assets.load(&icon.path()).unwrap().is_some(), "{name}");
        }
        for (path, _) in EDITOR_ICONS {
            assert!(assets.load(path).unwrap().is_some(), "{path}");
        }
        assert!(assets.load(MARK_PATH).unwrap().is_some());
        assert!(assets.load(PYTHON_PATH).unwrap().is_some());
        assert!(assets.list("icons/").unwrap().iter().any(|p| p.as_ref() == PYTHON_PATH));
        assert!(assets.list("icons/").unwrap().iter().any(|p| p.as_ref() == MARK_PATH));
        // An unknown path is an error from the asset source, never a blank icon.
        assert!(assets.load("icons/not-an-icon.svg").is_err());
    }

    /// Every editor logo is an SVG GPUI's renderer can read (CP11.2: converted from t3code's
    /// components), and draws something.
    #[test]
    fn every_editor_logo_renders() {
        let renderer = gpui_kit::SvgRenderer::new(std::sync::Arc::new(AppAssets));
        // The Python logo of the details card too.
        for (path, svg) in EDITOR_ICONS.iter().chain([&(PYTHON_PATH, PYTHON_SVG)]) {
            let image = renderer
                .render_single_frame(svg.as_bytes(), 1.)
                .unwrap_or_else(|e| panic!("{path}: {e}"));
            let pixels = image.as_bytes(0).expect("a frame");
            assert!(pixels.chunks_exact(4).any(|p| p[3] > 0), "{path} draws nothing");
        }
    }

    /// The `.ico`'s frames: (side, PNG bytes).
    fn icon_frames() -> Vec<(u32, &'static [u8])> {
        const ICO: &[u8] = include_bytes!("../../assets/athena/athena.ico");
        let u32_at = |i: usize| u32::from_le_bytes(ICO[i..i + 4].try_into().unwrap()) as usize;
        (0..u16::from_le_bytes([ICO[4], ICO[5]]) as usize)
            .map(|n| {
                let entry = 6 + 16 * n;
                let side = match ICO[entry] {
                    0 => 256,
                    w => u32::from(w),
                };
                let (size, at) = (u32_at(entry + 8), u32_at(entry + 12));
                (side, &ICO[at..at + size])
            })
            .collect()
    }

    /// CP11.2: the app icon's gradient is there to see at every size: its two ends differ, and on
    /// the small frames (the taskbar's) the change happens over the middle half. The ends are 20
    /// levels of grey apart since v0.5.16 (the user's pick; 34 before).
    #[test]
    fn every_frame_of_the_app_icon_has_the_gradient() {
        const LEAST: i32 = 18;
        let frames = icon_frames();
        assert_eq!(
            frames.iter().map(|f| f.0).collect::<Vec<_>>(),
            [16, 24, 32, 48, 64, 128, 256]
        );
        for (side, png) in frames {
            let image = image::load_from_memory(png).expect("a PNG frame").to_rgba8();
            // The ground's grey left of the glyph at `y`, and in the middle of the top and bottom
            // edges.
            let grey = |x: u32, y: u32| i32::from(image.get_pixel(x, y)[0]);
            let ends = grey(side / 2, 1) - grey(side / 2, side - 2);
            assert!(ends >= LEAST, "{side} px: the ends differ by {ends}");
            if side <= 64 {
                let x = (side / 12).max(1);
                let middle = grey(x, side / 4) - grey(x, side * 3 / 4);
                assert!(middle >= LEAST - 6, "{side} px: the quarters differ by {middle}");
            }
        }
    }
}
