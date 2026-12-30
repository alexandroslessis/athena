//! "New project" and "Edit project" (CP8.3): a project is a container with a name, an icon and
//! folders, none at first if the user wants. The dialog edits a draft; Save hands one [`Op`]
//! (`NewProject` or `EditProject`) to the sidebar, which applies it through the app model; nothing
//! here calls the core or touches the disk except the pickers' quick checks of a picture (local,
//! a picture type, not too large: the core checks again when it copies it). "Remove project"
//! hands back to the sidebar's question, which says what happens to the threads.
//!
//! Removing a folder from the list never deletes anything on disk; existing threads keep the
//! folder they work in, new ones start in the first (primary) folder.
//!
//! t3code: `apps/web/src/components/settings/ProjectSettingsPanel.tsx` (the rows: name, "Project
//! icon" with "Choose icon" / "Choose file", the danger row "Remove project … files on disk are not
//! touched"), `settings/ProjectIconPickerDialog.tsx` and `projectIconOptions.ts` (the popular glyph
//! grid, the kinds). Emoji icons and favicons are not offered (see the CP8.3 note).

use crate::design::tokens::TextWeight as _;
use crate::menu::FieldMenu as _;
use std::path::{Path, PathBuf};

use gpui_kit::component::FocusTrapElement as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Div, Entity, EventEmitter, FocusHandle, Focusable as _,
    FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions, Render, Stateful,
    Styled as _, Subscription, Window, assets::IconName, component::Icon, component::Sizable as _,
    component::Size as KitSize,
    component::input::Input, component::input::InputEvent, component::input::InputState, div,
    prelude::FluentBuilder as _, px,
};

use super::color::ProjectColor;
use super::data::{GLYPHS, IconChoice, Op, ProjectIcon, ProjectItem};
use crate::design::a11y::AccessibleExt as _;
use crate::design::Appearance;
use crate::design::{
    Button,
    button::{self, Variant, icon_button},
    field::field_box,
    tokens::{Palette, radius, text},
};
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;

/// What the dialog makes or edits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogTarget {
    New,
    Edit(String),
}

/// The field or section a mistake is about: it is said under it (flaw 65).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    Name,
    Icon,
    Folders,
}

/// What the dialog asks of the sidebar.
#[derive(Clone, Debug, PartialEq)]
pub enum DialogEvent {
    /// Closed: with the edit to apply (Save), or `None` (Cancel, Escape, a click outside).
    Done(Option<Op>),
    /// "Remove project": the sidebar removes it, with an "Undo" (CP12.13).
    Remove(String),
}

/// The icon being chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IconDraft {
    /// Unchanged (an edit keeps the project's icon).
    Keep,
    Automatic,
    Glyph(String),
    /// A picture file, copied in by the core on Save.
    Picture(PathBuf),
}

/// The dialog.
pub struct ProjectDialog {
    target: DialogTarget,
    name: Entity<InputState>,
    /// The folders, the primary one first.
    folders: Vec<String>,
    /// The project's icon when the dialog opened.
    current: Option<ProjectIcon>,
    draft: IconDraft,
    color: ProjectColor,
    /// The picked picture as the core made it small (`project_data::picture_preview`): the
    /// preview shows these bytes, never the picked file (an image view would decode the whole
    /// original, every frame, with no size limit).
    preview: Option<std::sync::Arc<gpui_kit::Image>>,
    /// A picture being checked in the background (its file name), for the "Checking…" state.
    checking: Option<PathBuf>,
    error: Option<(At, String)>,
    pub(super) trap: FocusHandle,
    _name: Subscription,
}

/// The preview's tile while the project has neither a name nor a chosen icon: a folder on the
/// project's colour, as large as the tile it stands for.
fn unnamed_tile(id: &'static str, color: ProjectColor, appearance: Appearance) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .size(px(32.))
        .rounded(px(8.))
        .bg(color.tile(appearance).hsla())
        .child(
            Icon::new(IconName::Folder)
                .with_size(KitSize::Size(px(18.)))
                .text_color(color.ink(appearance).hsla()),
        )
}

impl EventEmitter<DialogEvent> for ProjectDialog {}

/// A path's identity (case, slashes and a trailing separator do not make another folder).
fn folder_key(path: &str) -> String {
    athena_core::projects::path_key(path)
}

/// Why a picture is refused before Save, if it is (the core checks it again, and decodes it).
pub fn picture_problem(path: &Path) -> Option<String> {
    use athena_core::project_data::{
        MAX_PICTURE_BYTES, PICTURE_TYPES, is_local_path, link_on_the_way,
    };
    if !is_local_path(path) {
        return Some("Pick a picture on this computer: network folders are not read.".into());
    }
    // Before anything follows the path: a link's target may be a share.
    if link_on_the_way(path).is_some() {
        return Some(
            "That picture is reached through a link or shortcut folder; pick the file itself."
                .into(),
        );
    }
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !PICTURE_TYPES.contains(&extension.as_str()) {
        return Some("Pick a PNG, JPEG, GIF, WebP or BMP picture.".into());
    }
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() > MAX_PICTURE_BYTES => {
            Some("The picture is larger than 2 MB; pick a smaller one.".into())
        }
        Ok(_) => None,
        Err(e) => Some(format!("The picture can't be opened ({e}).")),
    }
}

impl ProjectDialog {
    /// A dialog for a new project (`project` `None`) or for editing `project`.
    pub fn new(
        target: DialogTarget,
        project: Option<&ProjectItem>,
        color: ProjectColor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx)
                .context_menu(false)
                .placeholder("Project name"));
        if let Some(project) = project {
            let current = project.name.clone();
            name.update(cx, |input, cx| input.set_value(current, window, cx));
        }
        let subscription = cx.subscribe_in(
            &name,
            window,
            |this, _, event: &InputEvent, _, cx| match event {
                InputEvent::PressEnter { .. } => this.save(cx),
                InputEvent::Change => {
                    if this.error.take().is_some() {
                        cx.notify();
                    }
                }
                _ => {}
            },
        );
        Self {
            target,
            name,
            folders: project.map(|p| p.folders.clone()).unwrap_or_default(),
            current: project.and_then(|p| p.icon.clone()),
            draft: IconDraft::Keep,
            color,
            preview: None,
            checking: None,
            error: None,
            trap: cx.focus_handle(),
            _name: subscription,
        }
    }

    /// Puts the keyboard in the name field, its text selected.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    pub fn target(&self) -> &DialogTarget {
        &self.target
    }

    pub fn folders(&self) -> &[String] {
        &self.folders
    }

    pub fn draft(&self) -> &IconDraft {
        &self.draft
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_ref().map(|(_, why)| why.as_str())
    }

    /// What is wrong at `at`, under it.
    fn error_line(&self, at: At, palette: &Palette) -> Option<AnyElement> {
        let (_, why) = self.error.as_ref().filter(|(place, _)| *place == at)?;
        Some(
            div()
                .id("dialog-error")
                .named(gpui_kit::Role::Alert, why.clone())
                .text_size(text::XS.size())
                .line_height(text::XS.line_height())
                .text_color(palette.error_foreground.hsla())
                .child(why.clone())
                .probe()
                .into_any_element(),
        )
    }

    /// Sets the name (tests and stories).
    pub fn set_name(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.name
            .update(cx, |input, cx| input.set_value(name.to_string(), window, cx));
    }

    /// The icon the preview shows.
    pub fn shown_icon(&self) -> Option<ProjectIcon> {
        match &self.draft {
            IconDraft::Keep => self.current.clone(),
            IconDraft::Automatic => None,
            IconDraft::Glyph(name) => Some(ProjectIcon::Glyph(name.clone())),
            IconDraft::Picture(path) => Some(ProjectIcon::Picture(path.clone())),
        }
    }

    // --- the folders -------------------------------------------------------------------------

    /// Adds a folder at the end (the first one becomes primary); a folder already listed is not
    /// added twice. A network folder is refused with a sentence (the core refuses it too): the
    /// sidebar would look into it on every refresh, sending the user's credentials to its server.
    pub fn add_folder(&mut self, folder: &str, cx: &mut Context<Self>) {
        if !folder.trim().is_empty()
            && !athena_core::project_data::is_local_path(Path::new(folder.trim()))
        {
            self.error = Some((
                At::Folders,
                "Pick a folder on this computer: network folders can't be added.".into(),
            ));
            cx.notify();
            return;
        }
        let key = folder_key(folder);
        if !folder.trim().is_empty() && !self.folders.iter().any(|f| folder_key(f) == key) {
            self.folders.push(folder.trim().to_string());
        }
        cx.notify();
    }

    /// The folder picker; the chosen folder is added.
    pub fn add_folder_dialog(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add folder".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(folder) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.add_folder(&folder.display().to_string(), cx)
                });
            }
        })
        .detach();
    }

    /// The folder at `ix` becomes the primary one (first).
    pub fn make_primary(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix < self.folders.len() {
            let folder = self.folders.remove(ix);
            self.folders.insert(0, folder);
            cx.notify();
        }
    }

    /// Moves the folder at `ix` one place up (`up`) or down.
    pub fn move_folder(&mut self, ix: usize, up: bool, cx: &mut Context<Self>) {
        let other = if up { ix.checked_sub(1) } else { Some(ix + 1) };
        if let Some(other) = other.filter(|o| *o < self.folders.len())
            && ix < self.folders.len()
        {
            self.folders.swap(ix, other);
            cx.notify();
        }
    }

    /// Takes the folder at `ix` off the list (nothing on disk changes).
    pub fn remove_folder(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix < self.folders.len() {
            self.folders.remove(ix);
            cx.notify();
        }
    }

    // --- the icon ----------------------------------------------------------------------------

    pub fn pick_glyph(&mut self, name: &str, cx: &mut Context<Self>) {
        if GLYPHS.contains(&name) {
            self.draft = IconDraft::Glyph(name.to_string());
            self.preview = None;
            self.checking = None;
            self.error = None;
            cx.notify();
        }
    }

    /// Back to the monogram.
    pub fn automatic(&mut self, cx: &mut Context<Self>) {
        self.draft = IconDraft::Automatic;
        self.preview = None;
        self.checking = None;
        self.error = None;
        cx.notify();
    }

    /// A picture file: the quick checks now, then the core decodes it (with its limits) in the
    /// background and the preview shows the small copy; a refused one is said and not kept.
    pub fn set_picture(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Some(why) = picture_problem(&path) {
            self.error = Some((At::Icon, why));
            cx.notify();
            return;
        }
        self.error = None;
        self.checking = Some(path.clone());
        cx.notify();
        let source = path.clone();
        let checked = cx.background_spawn(async move {
            athena_core::project_data::picture_preview(&source).map_err(|e| format!("{e:#}"))
        });
        cx.spawn(async move |this, cx| {
            let result = checked.await;
            let _ = this.update(cx, |this, cx| {
                // Another choice was made meanwhile: this answer is old.
                if this.checking.as_ref() != Some(&path) {
                    return;
                }
                this.checking = None;
                match result {
                    Ok(png) => {
                        this.preview = Some(std::sync::Arc::new(gpui_kit::Image::from_bytes(
                            gpui_kit::ImageFormat::Png,
                            png,
                        )));
                        this.draft = IconDraft::Picture(path);
                    }
                    Err(why) => this.error = Some((At::Icon, why)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether a picked picture is still being checked (Save waits for it).
    pub fn checking_picture(&self) -> bool {
        self.checking.is_some()
    }

    /// The file picker for a picture.
    pub fn choose_picture_dialog(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose picture".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(file) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.set_picture(file, cx));
            }
        })
        .detach();
    }

    // --- closing -----------------------------------------------------------------------------

    /// The edit Save hands over, or why it can't be saved.
    pub fn op(&self, cx: &gpui_kit::App) -> Result<Op, String> {
        let name = self.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return Err("Give the project a name.".into());
        }
        if self.checking.is_some() {
            return Err("The picture is still being checked; Save again in a moment.".into());
        }
        let choice = match &self.draft {
            IconDraft::Keep => None,
            IconDraft::Automatic => Some(IconChoice::Automatic),
            IconDraft::Glyph(name) => Some(IconChoice::Glyph(name.clone())),
            IconDraft::Picture(path) => Some(IconChoice::Picture(path.clone())),
        };
        Ok(match &self.target {
            DialogTarget::New => Op::NewProject {
                name,
                folders: self.folders.clone(),
                icon: choice.unwrap_or(IconChoice::Automatic),
            },
            DialogTarget::Edit(id) => Op::EditProject {
                id: id.clone(),
                name,
                folders: self.folders.clone(),
                icon: choice,
            },
        })
    }

    pub fn save(&mut self, cx: &mut Context<Self>) {
        match self.op(cx) {
            Ok(op) => cx.emit(DialogEvent::Done(Some(op))),
            Err(why) => {
                // Without a name it is the name; else the picture still being checked.
                let named = !self.name.read(cx).value().trim().is_empty();
                self.error = Some((if named { At::Icon } else { At::Name }, why));
                cx.notify();
            }
        }
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(DialogEvent::Done(None));
    }

    pub fn remove(&mut self, cx: &mut Context<Self>) {
        if let DialogTarget::Edit(id) = &self.target {
            cx.emit(DialogEvent::Remove(id.clone()));
        }
    }

    // --- drawing -----------------------------------------------------------------------------

    fn label(id: &'static str, text_: &'static str) -> impl IntoElement {
        div()
            .id(id)
            .text_size(text::XS.size())
            .line_height(text::XS.line_height())
            .weight_medium()
            .child(text_)
            .probe()
    }

    fn icon_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.design_theme();
        let (palette, appearance) = (theme.palette, theme.appearance);
        let name = self.name.read(cx).value().to_string();
        let shown = self.shown_icon();
        let chosen = match &shown {
            Some(ProjectIcon::Glyph(name)) => Some(name.clone()),
            _ => None,
        };
        let picture_name = match (&self.checking, &self.draft) {
            (Some(path), _) => path
                .file_name()
                .map(|n| format!("Checking {}…", n.to_string_lossy())),
            (None, IconDraft::Picture(path)) => {
                path.file_name().map(|n| n.to_string_lossy().to_string())
            }
            _ => None,
        };
        let grid = div()
            .id("glyphs")
            .named(gpui_kit::Role::Group, "Icons")
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .children(GLYPHS.iter().map(|glyph| {
                let icon = crate::design::icons::project_glyph(glyph).unwrap_or(IconName::Folder);
                let glyph_name = glyph.to_string();
                icon_button(format!("glyph-{glyph}"), icon, format!("Icon: {glyph}"))
                    .variant(Variant::GhostMuted)
                    .size(button::Size::Sm)
                    .selected(chosen.as_deref() == Some(*glyph))
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_glyph(&glyph_name, cx)))
            }))
            .probe();
        div()
            .id("icon-section")
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(Self::label("icon-label", "Icon"))
            .child(
                div()
                    .id("icon-row")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(match (&self.draft, &self.preview) {
                        // A picked picture: the core's small copy, not the file.
                        (IconDraft::Picture(_), Some(preview)) => {
                            use gpui_kit::StyledImage as _;
                            div()
                                .id("icon-preview")
                                .flex_shrink_0()
                                .size(px(32.))
                                .rounded(px(8.))
                                .overflow_hidden()
                                .child(
                                    gpui_kit::img(preview.clone())
                                        .size(px(32.))
                                        .object_fit(gpui_kit::ObjectFit::Cover),
                                )
                                .probe()
                        }
                        // No name yet and no icon picked: a folder in the project's colour,
                        // not the letters of a made-up name (CP12.7).
                        _ if name.trim().is_empty() && shown.is_none() => {
                            unnamed_tile("icon-preview", self.color, appearance).probe()
                        }
                        _ => super::project_tile_sized(
                            "icon-preview",
                            &name,
                            shown.as_ref().filter(|_| {
                                !matches!(self.draft, IconDraft::Picture(_))
                            }),
                            self.color,
                            appearance,
                            32.,
                        )
                        .probe(),
                    })
                    .child(
                        Button::new("icon-automatic", "Monogram")
                            .variant(Variant::Outline)
                            .size(button::Size::Sm)
                            .selected(shown.is_none())
                            .on_click(cx.listener(|this, _, _, cx| this.automatic(cx))),
                    )
                    .child(
                        Button::new("icon-picture", "Choose picture…")
                            .icon(IconName::ImagePlus)
                            .variant(Variant::Outline)
                            .size(button::Size::Sm)
                            .on_click(cx.listener(|this, _, _, cx| this.choose_picture_dialog(cx))),
                    )
                    .when_some(picture_name, |d, file| {
                        d.child(
                            div()
                                .id("icon-picture-name")
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(text::XS.size())
                                .text_color(palette.muted_foreground.hsla())
                                .child(file)
                                .probe(),
                        )
                    }),
            )
            .child(grid)
            .children(self.error_line(At::Icon, &palette))
            .probe()
            .into_any_element()
    }

    fn folders_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.design_theme().palette;
        let count = self.folders.len();
        let rows = self.folders.iter().enumerate().map(|(ix, folder)| {
            let primary = ix == 0;
            div()
                .id(format!("folder-{ix}"))
                .named(
                    gpui_kit::Role::ListItem,
                    if primary {
                        format!("{folder} (primary)")
                    } else {
                        folder.clone()
                    },
                )
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(32.))
                .px(px(8.))
                .rounded(radius::MD)
                .border_1()
                .border_color(palette.border.hsla())
                .child(
                    gpui_kit::component::Icon::new(IconName::Folder)
                        .with_size(gpui_kit::component::Size::Size(px(14.)))
                        .text_color(palette.muted_foreground.hsla()),
                )
                .child(
                    div()
                        .id("path")
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(text::XS.size())
                        .child(folder.clone())
                        .probe_text(folder.clone()),
                )
                .when(primary, |d| {
                    d.child(
                        div()
                            .id("primary")
                            .flex_shrink_0()
                            .px(px(6.))
                            .rounded(radius::SM)
                            .bg(palette.accent.hsla())
                            .text_size(text::XXS2.size())
                            // Ink, not muted: muted on the light accent is 4.4:1 (review).
                            .text_color(palette.foreground.hsla())
                            .child("Primary")
                            .probe(),
                    )
                })
                .when(!primary, |d| {
                    d.child(
                        Button::new(format!("make-primary-{ix}"), "Make primary")
                            .variant(Variant::GhostMuted)
                            .size(button::Size::Xs)
                            .on_click(cx.listener(move |this, _, _, cx| this.make_primary(ix, cx))),
                    )
                })
                .child(
                    icon_button(format!("up-{ix}"), IconName::ArrowUp, "Move up")
                        .variant(Variant::GhostMuted)
                        .size(button::Size::Xs)
                        .disabled(ix == 0)
                        .on_click(cx.listener(move |this, _, _, cx| this.move_folder(ix, true, cx))),
                )
                .child(
                    icon_button(format!("down-{ix}"), IconName::ArrowDown, "Move down")
                        .variant(Variant::GhostMuted)
                        .size(button::Size::Xs)
                        .disabled(ix + 1 == count)
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.move_folder(ix, false, cx)),
                        ),
                )
                .child(
                    icon_button(
                        format!("remove-{ix}"),
                        IconName::Close,
                        "Remove folder",
                    )
                    .variant(Variant::GhostMuted)
                    .size(button::Size::Xs)
                    .on_click(cx.listener(move |this, _, _, cx| this.remove_folder(ix, cx))),
                )
                .probe()
        });
        let note = if self.folders.is_empty() {
            "No folder: the project still holds threads; each works in its own folder in the \
             app's data folder. Add a folder when there is one."
        } else {
            "New threads start in the primary folder; existing threads keep theirs. Removing a \
             folder here never deletes it."
        };
        div()
            .id("folders-section")
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(Self::label("folders-label", "Folders"))
            .children(rows)
            .child(
                div()
                    .id("folders-note")
                    .text_size(text::XS.size())
                    .line_height(text::XS.line_height())
                    .text_color(palette.muted_foreground.hsla())
                    .child(note)
                    .probe(),
            )
            .child(
                div().flex().child(
                    Button::new("add-folder", "Add folder…")
                        .icon(IconName::FolderPlus)
                        .variant(Variant::Outline)
                        .size(button::Size::Sm)
                        .on_click(cx.listener(|this, _, _, cx| this.add_folder_dialog(cx))),
                ),
            )
            .children(self.error_line(At::Folders, &palette))
            .probe()
            .into_any_element()
    }
}

impl Render for ProjectDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.design_theme().palette;
        // The name field's edge: red with a mistake to say, the ring while typed in.
        let border = if matches!(self.error, Some((At::Name, _))) {
            palette.error.hsla()
        } else if self.name.read(cx).focus_handle(cx).is_focused(window) {
            palette.ring.hsla()
        } else {
            palette.input.hsla()
        };
        let editing = matches!(self.target, DialogTarget::Edit(_));
        let title = if editing { "Edit project" } else { "New project" };
        let icon = self.icon_section(cx);
        let folders = self.folders_section(cx);
        div()
            .id("project-dialog")
            .named(gpui_kit::Role::Dialog, title)
            .on_key_down(cx.listener(|this, event: &gpui_kit::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.cancel(cx);
                }
            }))
            .flex()
            .flex_col()
            .gap(px(16.))
            .w(px(520.))
            .max_w_full()
            .p(px(20.))
            .rounded(radius::XL)
            .border_1()
            .border_color(palette.panel_edge.hsla())
            .bg(palette.panel_surface.over(palette.background).hsla())
            .text_color(palette.popover_foreground.hsla())
            .text_size(text::SM.size())
            .line_height(text::SM.line_height())
            .child(
                div()
                    .id("dialog-title")
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(text::BASE.size())
                    .child(title)
                    .probe(),
            )
            .child(
                div()
                    .id("name-section")
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(Self::label("name-label", "Name"))
                    .child(
                        field_box("name-field", border, &palette)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .field_menu(&self.name)
                                    .child(Input::new(&self.name).aria_label("Project name").appearance(false)),
                            )
                            .probe(),
                    )
                    .children(self.error_line(At::Name, &palette))
                    .probe(),
            )
            .child(icon)
            .child(folders)
            .child(
                div()
                    .id("dialog-buttons")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .when(editing, |d| {
                        d.child(
                            // Its words on the line of the fields above (CP12.14, look 1).
                            div().ml(px(-button::Size::Sm.inset(false))).child(
                                Button::new("remove-project", "Remove project")
                                    // The question it asks says what is lost.
                                    .variant(Variant::GhostMuted)
                                    .size(button::Size::Sm)
                                    .on_click(cx.listener(|this, _, _, cx| this.remove(cx))),
                            ),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        Button::new("dialog-cancel", "Cancel")
                            .variant(Variant::Outline)
                            .size(button::Size::Sm)
                            .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                    )
                    .child(
                        Button::new("dialog-save", if editing { "Save" } else { "Create" })
                            .size(button::Size::Sm)
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    )
                    .probe(),
            )
            .probe()
            .focus_trap("project-dialog", &self.trap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The dialog's small text (helper note, "Make primary", the "Primary" badge) reads at 4.5:1
    /// or more on its ground in both themes (the visual check doubted the light one).
    #[test]
    fn the_dialogs_small_text_reads_at_four_and_a_half_to_one() {
        use crate::design::tokens::{Color, Palette};
        fn contrast(a: Color, b: Color) -> f32 {
            let lum = |c: Color| {
                let lin = |v: u8| {
                    let v = f32::from(v) / 255.;
                    if v <= 0.04045 {
                        v / 12.92
                    } else {
                        ((v + 0.055) / 1.055).powf(2.4)
                    }
                };
                0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
            };
            let (a, b) = (lum(a), lum(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        }
        for palette in [Palette::light(), Palette::dark()] {
            let ground = palette.panel_surface.over(palette.background);
            let note = contrast(palette.muted_foreground, ground);
            assert!(note >= 4.5, "helper and Make primary: {note}");
            let badge = contrast(palette.foreground, palette.accent.over(ground));
            assert!(badge >= 4.5, "Primary badge: {badge}");
        }
    }

    #[test]
    fn pictures_are_checked_before_they_are_kept() {
        assert!(picture_problem(Path::new(r"\\server\share\logo.png")).is_some());
        let dir = athena_testdir::tempdir().unwrap();
        let svg = dir.path().join("logo.svg");
        std::fs::write(&svg, "<svg/>").unwrap();
        assert!(picture_problem(&svg).is_some());
        let png = dir.path().join("logo.png");
        std::fs::write(&png, [0u8; 16]).unwrap();
        assert!(picture_problem(&png).is_none(), "decoded by the core on Save");
        assert!(picture_problem(&dir.path().join("missing.png")).is_some());
    }
}
