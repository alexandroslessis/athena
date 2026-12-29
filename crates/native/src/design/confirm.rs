//! The one question the app asks before it does something: a title as a question, what is lost
//! under it, and Cancel and the verb at the right. Settings and the sidebar show it over a scrim
//! ([`dialog`]); the Diff and Files tabs, the branch list, a sent message's editor and "Retry
//! from here" show the same body ([`Confirm`]) in their own place, so what is asked about stays
//! in sight. Before this each had its own title size, button side and colour (flaw 64).
//!
//! The verb's button is red only when what it does cannot be undone, as red text in an outline
//! (white on the red fill is under 4.5:1 for button text).
//!
//! t3code: `components/ui/alert-dialog.tsx` (`AlertDialogContent`: a title, a description and a
//! footer with the buttons at its end). Gallery stories: `settings`, `sidebar-more`,
//! `sidebar-remove`, `panel-diff`, `panel-files`, `branch-selector`, `thread-timeline`,
//! `thread-edit`.

use std::rc::Rc;

use gpui_kit::{
    App, Div, ElementId, FocusHandle, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, RenderOnce, SharedString, Stateful,
    Styled as _, Window, component::FocusTrapElement as _, div,
    px,
};

use super::{
    Button,
    a11y::AccessibleExt as _,
    button::{Size, Variant},
    tokens::{radius, text},
};
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// What is asked, and what the two answers do.
#[derive(IntoElement)]
pub struct Confirm {
    title: SharedString,
    lines: Vec<SharedString>,
    title_id: ElementId,
    detail_id: ElementId,
    cancel_id: ElementId,
    accept_id: ElementId,
    cancel: Option<SharedString>,
    accept: SharedString,
    destructive: bool,
    disabled: bool,
    on_cancel: Option<Handler>,
    on_accept: Option<Handler>,
}

impl Confirm {
    /// A question named `id` (`confirm` gives `confirm-title`, `confirm-detail`,
    /// `confirm-cancel` and `confirm-accept`), with the verb of its accept button.
    pub fn new(id: &str, title: impl Into<SharedString>, accept: impl Into<SharedString>) -> Self {
        let named = |part: &str| ElementId::Name(format!("{id}-{part}").into());
        Self {
            title: title.into(),
            lines: Vec::new(),
            title_id: named("title"),
            detail_id: named("detail"),
            cancel_id: named("cancel"),
            accept_id: named("accept"),
            cancel: Some("Cancel".into()),
            accept: accept.into(),
            destructive: false,
            disabled: false,
            on_cancel: None,
            on_accept: None,
        }
    }

    /// What is lost, or what stays: one line of text each.
    pub fn line(mut self, text: impl Into<SharedString>) -> Self {
        self.lines.push(text.into());
        self
    }

    pub fn lines<S: Into<SharedString>>(mut self, lines: impl IntoIterator<Item = S>) -> Self {
        self.lines.extend(lines.into_iter().map(Into::into));
        self
    }

    pub fn detail_id(mut self, id: impl Into<ElementId>) -> Self {
        self.detail_id = id.into();
        self
    }

    pub fn cancel_id(mut self, id: impl Into<ElementId>) -> Self {
        self.cancel_id = id.into();
        self
    }

    pub fn accept_id(mut self, id: impl Into<ElementId>) -> Self {
        self.accept_id = id.into();
        self
    }

    /// Another word for Cancel ("Keep editing").
    pub fn cancel_label(mut self, label: impl Into<SharedString>) -> Self {
        self.cancel = Some(label.into());
        self
    }

    /// A message with nothing to decide: one button.
    pub fn only_accept(mut self) -> Self {
        self.cancel = None;
        self
    }

    /// What the verb does cannot be undone: its button is red.
    pub fn destructive(mut self, destructive: bool) -> Self {
        self.destructive = destructive;
        self
    }

    /// The verb can't be pressed yet (what it acts on is still being read).
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_cancel(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_cancel = Some(Rc::new(f));
        self
    }

    pub fn on_accept(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_accept = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Confirm {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.design_theme().palette;
        let (on_cancel, on_accept) = (self.on_cancel, self.on_accept);
        let detail = (!self.lines.is_empty()).then(|| {
            div()
                .id(self.detail_id)
                .flex()
                .flex_col()
                .min_w_0()
                .text_size(text::XS.size())
                .line_height(text::XS.line_height())
                .text_color(palette.muted_foreground.hsla())
                .children(self.lines.into_iter().map(|line| div().min_w_0().child(line)))
                .probe()
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .min_w_0()
            .child(
                div()
                    .id(self.title_id)
                    .min_w_0()
                    .text_size(text::SM.size())
                    .line_height(text::SM.line_height())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.foreground.hsla())
                    .child(self.title)
                    .probe(),
            )
            .children(detail)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(8.))
                    .pt(px(4.))
                    .children(self.cancel.map(|label| {
                        Button::new(self.cancel_id, label)
                            .variant(Variant::Outline)
                            .size(Size::Sm)
                            .on_click(move |_, window, cx| {
                                if let Some(f) = &on_cancel {
                                    f(window, cx)
                                }
                            })
                    }))
                    .child(
                        Button::new(self.accept_id, self.accept)
                            .variant(if self.destructive {
                                Variant::DestructiveOutline
                            } else {
                                Variant::Default
                            })
                            .size(Size::Sm)
                            .disabled(self.disabled)
                            .on_click(move |_, window, cx| {
                                if let Some(f) = &on_accept {
                                    f(window, cx)
                                }
                            }),
                    ),
            )
    }
}

/// The question over a scrim: a press beside the card takes it back, and the keyboard stays in
/// the card (`trap`). Its elements are `confirm-layer` and `confirm`; the caller probes the layer.
pub fn dialog(
    question: Confirm,
    scrim: Hsla,
    trap: &FocusHandle,
    on_scrim: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let palette = cx.design_theme().palette;
    let title = question.title.clone();
    let card = div()
        .id("confirm")
        .named(gpui_kit::Role::AlertDialog, title)
        .w(px(420.))
        .max_w_full()
        .p(px(16.))
        .rounded(radius::XL)
        .border_1()
        .border_color(palette.panel_edge.hsla())
        .bg(palette.panel_surface.over(palette.background).hsla())
        .text_color(palette.popover_foreground.hsla())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(question)
        .probe()
        .focus_trap("confirm", trap);
    div()
        .id("confirm-layer")
        // a11y: the backdrop; Escape and Cancel do the same.
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p(px(12.))
        .bg(scrim)
        .occlude()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| on_scrim(window, cx))
        .child(card)
}
