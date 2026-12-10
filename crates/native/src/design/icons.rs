//! Icons: Lucide, as t3code uses it. GPUI Kit's default bundle (`Assets`) holds 101 of them (the
//! caption buttons, panels, chevrons, search, settings…); the few more t3code's chrome and rows
//! use are compiled in here on top of it ([`AppAssets`], what every window and test registers as
//! its asset source). Adding an icon is a name in the list below.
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
    div, px,
};

icon_assets!(
    ExtraIcons,
    [
        Archive,
        ArrowUp,
        Brain,
        ChevronsDownUp,
        Columns2,
        ChartColumn,
        CloudUpload,
        CircleDashed,
        CircleDot,
        CircleDotDashed,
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
        FolderPlus,
        GitBranch,
        Lightbulb,
        ListFilter,
        ListTree,
        ListPlus,
        Lock,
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
        Scissors,
        TextCursor,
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
        Workflow,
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

/// The logos of the editors the details card's "Open in" button names (CP8.2.5): single-colour
/// glyphs (GPUI paints an SVG as a mask, in the text colour), tinted by the caller. Zed's is
/// t3code's path (`licenses/MIT-t3code.txt`); VS Code's and File Explorer's are drawn here.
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
        "icons/editor-file-explorer.svg",
        include_str!("../../assets/icons/editor-file-explorer.svg"),
    ),
];

/// Athena's mark (the glyph of the app icon, no background: `scripts/make-app-icon.py` makes it
/// from `assets/athena/`), a single-colour mask like the logos above.
pub const MARK_PATH: &str = "icons/athena-mark.svg";
const MARK_SVG: &str = include_str!("../../assets/athena/mark.svg");

/// The mark at `size` px in `color`: the in-app logo (the brand in the title bar and the sidebar,
/// the welcome page).
pub fn brand_mark(size: f32, color: Hsla) -> AnyElement {
    div()
        .flex_shrink_0()
        .text_color(color)
        .child(Icon::empty().path(MARK_PATH).with_size(KitSize::Size(px(size))))
        .into_any_element()
}

/// The mark beside the word "Athena" in a row centred on its items (the title bar, the sidebar).
/// The α is a lowercase glyph centred in its square, so centred on the line its foot stood 2 px
/// above the text's baseline (measured in the CP9.5 snapshots: its foot at 72, the letters' at 76
/// device px, scale 2). It is drawn `size / 8` lower (2 px at 16), which puts its foot on the
/// baseline without moving anything else in the row.
pub fn brand_mark_in_text(size: f32, color: Hsla) -> AnyElement {
    div()
        .flex_shrink_0()
        .relative()
        .top(px(size / 8.))
        .child(brand_mark(size, color))
        .into_any_element()
}

/// GPUI Kit's default icons plus [`ExtraIcons`], [`EDITOR_ICONS`] and [`MARK_PATH`]: the app's
/// asset source.
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, svg)) = EDITOR_ICONS.iter().find(|(name, _)| *name == path) {
            return Ok(Some(Cow::Borrowed(svg.as_bytes())));
        }
        if path == MARK_PATH {
            return Ok(Some(Cow::Borrowed(MARK_SVG.as_bytes())));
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
        if MARK_PATH.starts_with(path) {
            paths.push(SharedString::from(MARK_PATH));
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
        assert!(assets.list("icons/").unwrap().iter().any(|p| p.as_ref() == MARK_PATH));
        // An unknown path is an error from the asset source, never a blank icon.
        assert!(assets.load("icons/not-an-icon.svg").is_err());
    }
}
