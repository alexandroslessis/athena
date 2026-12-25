//! `Tooltip`: the small popover that names a control, with its shortcut in parentheses after the
//! text ("Toggle right panel (Ctrl+Alt+B)"). [`Tooltip`] is the bubble as an element (what the
//! gallery and the tests show); [`view`] is what a control hands to [`TipExt::tip`], which gives it
//! to GPUI: it stands at the pointer and shows after GPUI's delay. GPUI Kit's own tooltip (a `Root`
//! overlay) is not used: this one is a popover-coloured box with t3code's measurements.
//!
//! t3code: `apps/web/src/components/ui/tooltip.tsx` (`TooltipPopup`: `rounded-md border
//! bg-popover text-xs`, `px-2 py-1`, `max-w-80`) and the call sites that append
//! `shortcutLabelForCommand` in parentheses (`AppSidebarLayout.tsx`). Reference:
//! `button-sidebar_toggle-hover.png` (a rounded popover under the hovered button, "Toggle terminal
//! drawer (Ctrl+J)", t3code's own label). Gallery story: `tooltip`.
//!
//! **A tooltip does not stand over what its button opened.** GPUI shows a tooltip again as soon as
//! the pointer moves on a control, also right after a click, so it lay over the menu, the popover
//! or the modal the click had opened. Here a press, or a key, while the pointer rests on a control
//! ends its tooltip until the pointer has left the control (base-ui, t3code's tooltip, closes on a
//! press in the same way). Every overlay is opened by one of the two, so no button and no overlay
//! has to say anything. How it knows: [`watch`], an element in the window's root, keeps the area
//! the pointer moved over since the last press or key ([`Rest`]); a control that holds all of that
//! area has not been left. [`TipExt::tip`] is therefore the only way a control gets a tooltip (a
//! test looks for GPUI's own `.tooltip(..)`).
//!
//! Not copied: the glass blur and the scale/fade transition.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AnyView, App, AppContext as _, Bounds, Context, DispatchPhase, Global, InteractiveElement as _,
    IntoElement, MouseDownEvent, MouseExitEvent, MouseMoveEvent, ParentElement, Pixels, Point,
    Render, RenderOnce, SharedString, StatefulInteractiveElement, Styled as _, Subscription,
    Window, WindowId, canvas, div, px,
};

use super::tokens::{radius, text};
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;

/// The widest a tooltip gets before it wraps (`max-w-80`).
pub const MAX_WIDTH: f32 = 320.;

/// A tooltip bubble.
#[derive(IntoElement, Clone)]
pub struct Tooltip {
    text: SharedString,
}

impl Tooltip {
    /// A tooltip saying `text`.
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into() }
    }

    /// Adds the shortcut: `Toggle right panel (Ctrl+Alt+B)`.
    pub fn shortcut(mut self, shortcut: impl AsRef<str>) -> Self {
        self.text = format!("{} ({})", self.text, shortcut.as_ref()).into();
        self
    }
}

impl RenderOnce for Tooltip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.design_theme().palette;
        div()
            .id("tooltip")
            .max_w(px(MAX_WIDTH))
            .px(px(8.))
            .py(px(4.))
            .rounded(radius::MD)
            .border_1()
            .border_color(palette.border.hsla())
            .bg(palette.popover.over(palette.background).hsla())
            .text_color(palette.popover_foreground.hsla())
            .text_size(text::XS.size())
            .line_height(text::XS.line_height())
            .child(
                div()
                    .id("text")
                    .child(self.text.clone())
                    .probe_text(self.text),
            )
            .probe()
    }
}

/// The entity GPUI keeps while a tooltip is showing.
struct TooltipView(Tooltip);

impl Render for TooltipView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

/// Where the pointer has been since the last press or key: the smallest box around its positions.
#[derive(Clone, Copy, Debug)]
struct Rest {
    window: WindowId,
    area: Bounds<Pixels>,
}

/// The app's [`Rest`], and the subscription that hears its keys.
#[derive(Default)]
struct Resting {
    rest: Option<Rest>,
    keys: Option<Subscription>,
}

impl Global for Resting {}

/// Starts a new [`Rest`] where the pointer is.
fn pressed(at: Point<Pixels>, window: &Window, cx: &mut App) {
    cx.default_global::<Resting>().rest = Some(Rest {
        window: window.window_handle().window_id(),
        area: Bounds::from_corners(at, at),
    });
}

/// Whether the pointer has stayed on the control at `bounds` since the last press or key.
fn quiet(bounds: Bounds<Pixels>, window: &Window, cx: &App) -> bool {
    let rest = cx.try_global::<Resting>().and_then(|resting| resting.rest);
    rest.is_some_and(|rest| {
        rest.window == window.window_handle().window_id()
            && bounds.contains(&rest.area.origin)
            && bounds.contains(&rest.area.bottom_right())
    })
}

/// What a window's root holds so that tooltips know of its presses and keys (see the module's
/// header). It draws nothing and takes no room.
pub fn watch() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |_, _, window, cx| {
            if cx.default_global::<Resting>().keys.is_none() {
                // Before the key's action runs: listeners on an element do not hear a key that
                // an action took.
                let keys = cx.intercept_keystrokes(|_, window, cx| {
                    pressed(window.mouse_position(), window, cx)
                });
                cx.default_global::<Resting>().keys = Some(keys);
            }
            window.on_mouse_event(|event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    pressed(event.position, window, cx);
                }
            });
            window.on_mouse_event(|event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    if let Some(rest) = &mut cx.default_global::<Resting>().rest {
                        rest.area = rest
                            .area
                            .union(&Bounds::from_corners(event.position, event.position));
                    }
                }
            });
            window.on_mouse_event(|_: &MouseExitEvent, _, _, cx| {
                cx.default_global::<Resting>().rest = None;
            });
        },
    )
    .absolute()
    .size_0()
}

/// Gives a control its tooltip.
pub trait TipExt: StatefulInteractiveElement + ParentElement {
    /// Shows `build`'s view ([`view`]) while the pointer rests on the control, and nothing after a
    /// press or a key until the pointer has left it (see the module's header).
    fn tip(self, build: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let measured = bounds.clone();
        self.tooltip(move |window, cx| {
            if quiet(bounds.get(), window, cx) {
                // GPUI keeps the view it gets until the pointer leaves the control.
                return cx.new(|_| gpui_kit::Empty).into();
            }
            build(window, cx)
        })
        .child(
            // The control's own box: an absolute child leaves its border out.
            canvas(move |b, _, _| measured.set(b.dilate(px(1.))), |_, _, _, _| ())
                .absolute()
                .inset_0(),
        )
    }
}

impl<T: StatefulInteractiveElement + ParentElement> TipExt for T {}

/// What [`TipExt::tip`] takes: the view of a [`Tooltip`] with `text` and an optional shortcut.
pub fn view(
    text: SharedString,
    shortcut: Option<SharedString>,
    _: &mut Window,
    cx: &mut App,
) -> AnyView {
    let mut tooltip = Tooltip::new(text);
    if let Some(shortcut) = shortcut {
        tooltip = tooltip.shortcut(shortcut);
    }
    cx.new(|_| TooltipView(tooltip)).into()
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        AnyWindowHandle, HeadlessAppContext, Modifiers, MouseButton, MouseUpEvent, PlatformInput,
        point, size, test::TestWindowExt as _,
    };

    use super::*;
    use crate::testing::{draw, headless_app, layout, open_window};

    /// Two controls side by side, 40 px each, and the window's watcher.
    struct Controls;

    impl Render for Controls {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let control = |name: &'static str| {
                div()
                    .id(name)
                    .size(px(40.))
                    .tip(move |window, cx| view(name.into(), None, window, cx))
            };
            div()
                .size_full()
                .flex()
                .child(watch())
                .child(control("one"))
                .child(control("two"))
        }
    }

    fn send(cx: &mut HeadlessAppContext, window: AnyWindowHandle, event: PlatformInput) {
        cx.update_window(window, |_, window, cx| window.dispatch_event(event, cx))
            .expect("send the event");
        cx.run_until_parked();
        draw(cx, window);
    }

    /// Moves the pointer to `x` (in the controls' row) and waits longer than a tooltip does.
    fn rest_at(cx: &mut HeadlessAppContext, window: AnyWindowHandle, x: f32) {
        send(
            cx,
            window,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: point(px(x), px(20.)),
                pressed_button: None,
                modifiers: Modifiers::default(),
            }),
        );
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        draw(cx, window);
    }

    fn click_at(cx: &mut HeadlessAppContext, window: AnyWindowHandle, x: f32) {
        let position = point(px(x), px(20.));
        send(
            cx,
            window,
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position,
                click_count: 1,
                ..Default::default()
            }),
        );
        send(
            cx,
            window,
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position,
                click_count: 1,
                ..Default::default()
            }),
        );
    }

    fn shown(cx: &mut HeadlessAppContext, window: AnyWindowHandle) -> bool {
        layout(cx, window).get("tooltip").is_ok()
    }

    /// Flaw 4 of Phase 12: the tooltip came back over the menu that the click had opened.
    #[test]
    fn a_press_or_a_key_ends_the_tooltip_until_the_pointer_leaves_the_control() {
        let mut cx = headless_app();
        let window = open_window(&mut cx, size(px(300.), px(100.)), |_, cx| {
            cx.new(|_| Controls)
        })
        .into();
        rest_at(&mut cx, window, 10.);
        assert!(shown(&mut cx, window), "a rested pointer shows the tooltip");

        click_at(&mut cx, window, 10.);
        assert!(!shown(&mut cx, window), "the press hides it");
        for x in [12., 30., 5.] {
            rest_at(&mut cx, window, x);
            assert!(!shown(&mut cx, window), "it came back at {x}, on the same control");
        }
        // The next control is another one, and coming back to the first is a new visit.
        rest_at(&mut cx, window, 60.);
        assert!(shown(&mut cx, window), "the next control's");
        rest_at(&mut cx, window, 10.);
        assert!(shown(&mut cx, window), "the first one's again");

        // A menu opened from the keyboard, with the pointer resting on the control.
        cx.update_window(window, |_, window, cx| window.press("ctrl-k", cx))
            .expect("press");
        cx.run_until_parked();
        draw(&mut cx, window);
        assert!(!shown(&mut cx, window), "a key hides it");
        rest_at(&mut cx, window, 14.);
        assert!(!shown(&mut cx, window), "a key keeps it away");
        rest_at(&mut cx, window, 200.);
        rest_at(&mut cx, window, 14.);
        assert!(shown(&mut cx, window));

        // A press before the tooltip was up: its delay ends with nothing.
        rest_at(&mut cx, window, 200.);
        send(
            &mut cx,
            window,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: point(px(20.), px(20.)),
                pressed_button: None,
                modifiers: Modifiers::default(),
            }),
        );
        click_at(&mut cx, window, 20.);
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        draw(&mut cx, window);
        assert!(!shown(&mut cx, window), "the delay started before the press");
    }

    /// A control that calls GPUI's own `.tooltip(..)` would not follow the rule above. (Our button's
    /// `.tooltip("text")` takes a text and goes through [`TipExt::tip`].)
    #[test]
    fn every_control_gets_its_tooltip_through_tip() {
        let mut found = Vec::new();
        let mut folders = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).expect("read the sources").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|e| e == "rs")
                    && !path.ends_with("design/tooltip.rs")
                {
                    let source = std::fs::read_to_string(&path).expect("read a source file");
                    for at in source.match_indices(".tooltip(").map(|(at, _)| at + 9) {
                        let rest = source[at..].trim_start();
                        if ["move |", "|", "{", "tip("].iter().any(|s| rest.starts_with(s)) {
                            found.push(path.display().to_string());
                        }
                    }
                }
            }
        }
        assert!(found.is_empty(), "use `.tip(..)` in {found:?}");
    }
}
