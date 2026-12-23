//! Files dragged onto the thread (CP8.7): anywhere over the open thread or the new-thread screen
//! (the timeline, its cards and navigator, the details card, an open approval, the composer) is a
//! place to drop them, and while they are over it a layer says so. What is dropped goes where the
//! paperclip's files go ([`ComposerView::attach_paths`]): several at once, each checked by itself
//! (a folder is refused with a sentence, the files beside it are attached); during a turn they
//! wait for the next message. While a sent message is open in its editor they go to that one,
//! wherever they are dropped (the layer says so): it has no paperclip, and sent without them it
//! would have cut the thread for nothing.
//!
//! [`layer`] is drawn over the main area only while something is dragged
//! (`App::has_active_drag`), as its last child, so it lies over whatever would otherwise take the
//! pointer. It shows itself only for files from outside: another drag (a pane's border) finds it
//! there and sees nothing.
//!
//! t3code: `apps/web/src/components/ChatView.tsx` (the drop zone over the whole chat column).

use gpui_kit::{
    AnyElement, App, Entity, ExternalPaths, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, Styled as _,
    assets::IconName,
    component::{Sizable as _, Size as KitSize},
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::view::ComposerView;
use crate::design::{
    icons::icon,
    tokens::{Palette, radius, text},
};
use crate::dev::ProbeExt as _;

/// What the layer says first.
pub const TITLE: &str = "Drop to attach";

/// Which message the files go with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoesWith {
    /// The one in the message box.
    Message,
    /// The same, while a turn runs: it is the next one.
    Next,
    /// The sent message open in its editor.
    Edited,
}

/// Which message the files dropped on `view` go with.
pub fn goes_with(view: &Entity<ComposerView>, cx: &App) -> GoesWith {
    let view = view.read(cx);
    if view.model().read(cx).sent_message().is_some() {
        GoesWith::Edited
    } else if view.turn_running(cx) {
        GoesWith::Next
    } else {
        GoesWith::Message
    }
}

/// What it says under that.
pub fn detail(goes: GoesWith) -> &'static str {
    match goes {
        GoesWith::Message => {
            "Images are sent to the model; other files are copied into the thread's folder."
        }
        GoesWith::Next => "They go with your next message; the running turn goes on.",
        GoesWith::Edited => "They go with the message you are editing.",
    }
}

/// The drop layer over its parent (which is `relative`). `shown`: drawn as while files are over
/// it, for the gallery; else it shows only then.
pub fn layer(
    view: Entity<ComposerView>,
    goes: GoesWith,
    shown: bool,
    palette: &Palette,
) -> AnyElement {
    const GROUP: &str = "drop-layer";
    let veil = palette.background.hsla().opacity(0.85);
    let says: SharedString = detail(goes).into();
    let card = div()
        .id("drop-card")
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .max_w(px(420.))
        .mx(px(16.))
        .px(px(24.))
        .py(px(20.))
        .rounded(radius::XL2)
        .border_1()
        .border_color(palette.ring.hsla())
        .bg(palette.popover.hsla())
        .text_color(palette.popover_foreground.hsla())
        .text_center()
        .child(icon(IconName::Paperclip).with_size(KitSize::Size(px(20.))))
        .child(
            div()
                .id("drop-title")
                .text_size(text::SM.size())
                .line_height(text::SM.line_height())
                .child(TITLE)
                .probe_text(TITLE),
        )
        .child(
            div()
                .id("drop-detail")
                .text_size(text::XS.size())
                .line_height(text::XS.line_height())
                .text_color(palette.muted_foreground.hsla())
                .child(says)
                .probe(),
        )
        .when(!shown, |d| {
            d.invisible()
                .group_drag_over::<ExternalPaths>(GROUP, |s| s.visible())
        })
        .probe();
    div()
        .id("drop-layer")
        .group(GROUP)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .when(shown, |d| d.bg(veil))
        .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(veil))
        .on_drop(move |paths: &ExternalPaths, _, cx| {
            let paths = paths.paths().to_vec();
            view.update(cx, |view, cx| view.attach_paths(paths, cx));
        })
        .child(card)
        .probe()
        .into_any_element()
}
