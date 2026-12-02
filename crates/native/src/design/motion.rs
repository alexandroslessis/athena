//! The app's moving things (native CP8.5): the ring of a running tool call ([`spinner`]), the
//! shine over "Thinking" ([`shimmer`]) and the dots under a reply that is still being produced
//! ([`dots`]). Each is an [`Animated`] element, and animates only while it is drawn (so only while
//! its work is in progress), only while the window is shown, and only while Windows' "Show
//! animations" (Settings, Accessibility, Visual effects) is on. Otherwise it is drawn still and
//! asks for no frame: nothing moves and nothing runs at idle. All of them share one clock
//! ([`Clock`]): one timer, at the fastest pace drawn (12, 12 and 6 frames a second), however many
//! rings are on screen; each tick redraws the window.
//!
//! Neither GPUI nor GPUI Kit reads the Windows setting: [`follow_system`] reads it
//! (`SPI_GETCLIENTAREAANIMATION`) into GPUI's `reduce_motion`, which Kit's own transitions obey
//! too, at the start and whenever the window becomes active again. GPUI keeps driving the frames
//! of a hidden or minimized window, so the window's visibility is checked here.
//!
//! Snapshots freeze every animation at one phase ([`freeze`]).
//!
//! t3code: `apps/web/src/index.css` (`live-activity-focus`: a 4.5rem band of the foreground colour
//! sweeping muted text every 2.2 s in 30 steps; `visible-animate-spin`; `status-pulse`),
//! `lib/visibleAnimation.ts` (paused when hidden or with reduced motion).

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    AnyElement, App, Context, ElementId, Global, HighlightStyle, Hsla, InteractiveElement as _,
    IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, StyledText,
    Transformation, Window,
    assets::IconName,
    component::{Sizable as _, Size as KitSize},
    div, percentage, px,
};

use super::icons::icon;

/// One turn of the ring (Tailwind's `animate-spin`), and its frames a second. Each frame redraws
/// the window: 12 a second (30° a step) is the measured compromise (CP8.5 review).
pub const SPIN: (Duration, f32) = (Duration::from_secs(1), 12.);
/// One sweep of the shine, and its frames a second.
pub const SHINE: (Duration, f32) = (Duration::from_millis(2200), 12.);
/// One pulse of the dots.
pub const PULSE: (Duration, f32) = (Duration::from_millis(1400), 6.);
/// Half the width of the shine, in characters (t3code's 2.25rem at 14 px text).
const BAND: f32 = 5.;

/// The phase every animation is held at, when set.
#[derive(Default)]
struct Frozen(Option<f32>);

impl Global for Frozen {}

/// Holds every animation at `phase` (0 to 1) without asking for frames, or lets them run again.
pub fn freeze(phase: Option<f32>, cx: &mut App) {
    cx.set_global(Frozen(phase));
}

/// How an animation is drawn now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    /// Still, as it looks with animations off; no frames.
    Off,
    /// Still, at this phase; no frames.
    Held(f32),
    /// Moving.
    Running,
}

/// The rule: held by [`freeze`], else still with "Show animations" off or the window hidden or
/// minimized, else moving.
pub fn motion(window: &Window, cx: &App) -> Motion {
    if let Some(phase) = cx.try_global::<Frozen>().and_then(|f| f.0) {
        Motion::Held(phase)
    } else if cx.reduce_motion() || !window.is_visible() {
        Motion::Off
    } else {
        Motion::Running
    }
}

/// How many animations asked to move since the last [`take_running`] (tests).
#[cfg(test)]
pub mod probe {
    use std::cell::Cell;

    thread_local! {
        static RUNNING: Cell<usize> = const { Cell::new(0) };
        static TICKS: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn record() {
        RUNNING.with(|r| r.set(r.get() + 1));
    }

    pub(super) fn ticked() {
        TICKS.with(|r| r.set(r.get() + 1));
    }

    /// The clock's ticks (each a redraw of the moving views) since the last call, on this thread.
    pub fn take_ticks() -> usize {
        TICKS.with(|r| r.replace(0))
    }

    /// The animations drawn moving since the last call, on this thread.
    pub fn take_running() -> usize {
        RUNNING.with(|r| r.replace(0))
    }
}

/// An element drawn from the animation's phase: `None` when it is still.
#[derive(IntoElement)]
pub struct Animated {
    id: ElementId,
    pace: (Duration, f32),
    draw: Rc<dyn Fn(Option<f32>) -> AnyElement>,
}

impl Animated {
    /// An animation of `pace` (period, frames a second).
    pub fn new(
        id: impl Into<ElementId>,
        pace: (Duration, f32),
        draw: impl Fn(Option<f32>) -> AnyElement + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            pace,
            draw: Rc::new(draw),
        }
    }
}

impl RenderOnce for Animated {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let draw = self.draw;
        let phase = match motion(window, cx) {
            Motion::Off => None,
            Motion::Held(phase) => Some(phase),
            Motion::Running => {
                #[cfg(test)]
                probe::record();
                let (period, fps) = self.pace;
                Some(Clock::tick(window, cx, period, fps))
            }
        };
        div().id(self.id).child(draw(phase))
    }
}

/// The one clock of every moving thing (CP8.5 review). GPUI's `with_max_fps` gives each animation
/// its own timer, and each timer redraws the whole window: three rings and the dots made four
/// unsynchronised timers, together up to the display's rate. Here the animations drawn in a frame
/// ask for the next one, and one timer (at the fastest pace asked for) redraws their views; when
/// nothing moves any more nothing asks, and the timer is not set again.
#[derive(Default)]
struct Clock {
    /// Phases count from here, so a row drawn again goes on where it was.
    epoch: Option<std::time::Instant>,
    /// The views to redraw at the next tick.
    views: Vec<gpui_kit::EntityId>,
    /// When the pending tick fires.
    due: Option<std::time::Instant>,
    timer: Option<gpui_kit::Task<()>>,
}

impl Global for Clock {}

impl Clock {
    /// The phase (0 to 1) of an animation of `period` now; asks for a redraw of the view being
    /// drawn within `1 / fps` seconds.
    fn tick(window: &Window, cx: &mut App, period: Duration, fps: f32) -> f32 {
        let now = cx.background_executor().now();
        let view = window.current_view();
        let interval = Duration::from_secs_f32(1. / fps.max(1.));
        let clock = cx.default_global::<Clock>();
        let epoch = *clock.epoch.get_or_insert(now);
        if !clock.views.contains(&view) {
            clock.views.push(view);
        }
        let set = clock.due.is_none_or(|due| due > now + interval);
        if set {
            clock.due = Some(now + interval);
        }
        if set {
            // Replacing the task drops (cancels) a slower pending one.
            let timer = cx.spawn(async move |cx| {
                cx.background_executor().timer(interval).await;
                cx.update(|cx| {
                    #[cfg(test)]
                    probe::ticked();
                    let clock = cx.default_global::<Clock>();
                    clock.due = None;
                    for view in std::mem::take(&mut clock.views) {
                        cx.notify(view);
                    }
                });
            });
            cx.default_global::<Clock>().timer = Some(timer);
        }
        let elapsed = now.saturating_duration_since(epoch).as_secs_f32();
        (elapsed / period.as_secs_f32()).fract()
    }
}

/// The ring of something running: `size` px, in the surrounding text colour, turning.
pub fn spinner(id: impl Into<ElementId>, size: f32) -> Animated {
    Animated::new(id, SPIN, move |phase| {
        icon(IconName::LoaderCircle)
            .with_size(KitSize::Size(px(size)))
            .transform(Transformation::rotate(percentage(phase.unwrap_or(0.))))
            .into_any_element()
    })
}

/// How strongly the shine lights character `at` of `len` at `phase` (0 to 1): a soft band that
/// enters at the left and leaves at the right.
pub fn shine_at(at: usize, len: usize, phase: f32) -> f32 {
    let centre = -BAND + phase * (len as f32 + 2. * BAND);
    (1. - (at as f32 + 0.5 - centre).abs() / BAND).max(0.)
}

/// `text` in `base` with a band of `shine` sweeping over it; plain `base` when still.
pub fn shimmer(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    base: Hsla,
    shine: Hsla,
) -> Animated {
    let text: SharedString = text.into();
    Animated::new(id, SHINE, move |phase| {
        let mut highlights = Vec::new();
        if let Some(phase) = phase {
            let len = text.chars().count();
            for (n, (byte, c)) in text.char_indices().enumerate() {
                let weight = shine_at(n, len, phase);
                if weight > 0. {
                    highlights.push((
                        byte..byte + c.len_utf8(),
                        HighlightStyle {
                            color: Some(base.blend(shine.opacity(weight))),
                            ..Default::default()
                        },
                    ));
                }
            }
        }
        div()
            .text_color(base)
            .child(StyledText::new(text.clone()).with_highlights(highlights))
            .into_any_element()
    })
}

/// The strength of dot `n` of three at `phase`; all the same when still.
pub fn dot_strength(n: usize, phase: Option<f32>) -> f32 {
    let Some(phase) = phase else {
        return 0.6;
    };
    let t = (phase - n as f32 * 0.18).rem_euclid(1.);
    0.3 + 0.7 * (1. - ((t - 0.3).abs() / 0.3).min(1.))
}

/// Three small dots pulsing one after another, in `color`.
pub fn dots(id: impl Into<ElementId>, color: Hsla) -> Animated {
    Animated::new(id, PULSE, move |phase| {
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(20.))
            .px(px(4.))
            .children((0..3).map(|n| {
                div()
                    .size(px(5.))
                    .rounded_full()
                    .bg(color.opacity(dot_strength(n, phase)))
            }))
            .into_any_element()
    })
}

/// Windows' "Show animations" setting; `None` when it cannot be read.
#[cfg(windows)]
pub fn system_animations() -> Option<bool> {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let mut on = windows::core::BOOL(1);
    // SAFETY: `SPI_GETCLIENTAREAANIMATION` writes one BOOL to the pointer, which outlives the
    // call.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(std::ptr::from_mut(&mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .ok()
    .map(|()| on.as_bool())
}

#[cfg(not(windows))]
pub fn system_animations() -> Option<bool> {
    None
}

/// Takes the system's setting into GPUI's `reduce_motion` (left as it is when unreadable).
pub fn read_system(cx: &mut App) {
    if let Some(on) = system_animations() {
        cx.set_reduce_motion(!on);
    }
}

/// For the app's window, from its root view: the system's setting now and each time the window
/// is activated (it may have been changed in Windows' Settings meanwhile), and a redraw when the
/// window is shown or hidden.
pub fn follow_system<T: 'static>(window: &mut Window, cx: &mut Context<T>) {
    read_system(cx);
    // A change of `reduce_motion` redraws every window by itself.
    cx.observe_window_activation(window, |_, window, cx| {
        if window.is_window_active() {
            read_system(cx);
        }
    })
    .detach();
    cx.observe_window_visibility(window, |_, _, window, _| window.refresh())
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{Context, Render, TestAppContext, WindowVisibility, hsla};

    /// One of each moving thing.
    struct Moving;

    impl Render for Moving {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let color = hsla(0., 0., 0.5, 1.);
            div()
                .child(spinner("ring", 16.))
                .child(shimmer("shine", "Thinking", color, color))
                .child(dots("dots", color))
        }
    }

    #[gpui_kit::test]
    fn things_move_only_in_a_shown_window_with_animations_on(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (_, cx) = cx.add_window_view(|_, _| Moving);
        let moving = |cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            probe::take_running();
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
            probe::take_running()
        };
        assert_eq!(moving(cx), 3);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        assert_eq!(moving(cx), 0, "Show animations is off");
        cx.update(|_, cx| cx.set_reduce_motion(false));
        cx.simulate_visibility_change(WindowVisibility::Hidden);
        assert_eq!(moving(cx), 0, "hidden or minimized");
        cx.simulate_visibility_change(WindowVisibility::Visible);
        assert_eq!(moving(cx), 3);
        cx.update(|_, cx| freeze(Some(0.5), cx));
        assert_eq!(moving(cx), 0, "held for a snapshot");
    }

    /// Many rings and the dots, counting its redraws.
    struct Many(std::rc::Rc<std::cell::Cell<usize>>);

    impl Render for Many {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.0.set(self.0.get() + 1);
            div()
                .children((0..5usize).map(|n| spinner(("ring", n), 16.)))
                .child(dots("dots", hsla(0., 0., 0.5, 1.)))
        }
    }

    /// One clock for all: five rings and the dots redraw the window at the ring's pace, not five
    /// timers' worth; with nothing moving, no redraw at all.
    #[gpui_kit::test]
    fn all_moving_things_share_one_clock(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let renders = std::rc::Rc::new(std::cell::Cell::new(0));
        let counted = renders.clone();
        let (_, cx) = cx.add_window_view(move |_, _| Many(counted));
        cx.run_until_parked();
        let over_a_second = |cx: &mut gpui_kit::VisualTestContext| {
            renders.set(0);
            for _ in 0..100 {
                cx.executor().advance_clock(Duration::from_millis(10));
                cx.run_until_parked();
            }
            renders.get()
        };
        let n = over_a_second(cx);
        let pace = SPIN.1 as usize;
        assert!((pace - 1..=pace + 1).contains(&n), "{n} redraws in a second");
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.run_until_parked();
        let n = over_a_second(cx);
        assert!(n <= 1, "at most the tick pending when it stopped, then none: {n}");
    }

    #[cfg(windows)]
    #[test]
    fn windows_says_whether_animations_are_on() {
        assert!(system_animations().is_some());
    }

    #[test]
    fn the_shine_enters_at_the_left_crosses_and_leaves() {
        let len = "Thinking".len();
        assert!((0..len).all(|i| shine_at(i, len, 0.) == 0.));
        assert!((0..len).all(|i| shine_at(i, len, 1.) == 0.));
        let brightest = |phase| {
            (0..len)
                .max_by(|a, b| shine_at(*a, len, phase).total_cmp(&shine_at(*b, len, phase)))
                .unwrap()
        };
        assert!(brightest(0.35) < brightest(0.5));
        assert!(brightest(0.5) < brightest(0.65));
    }

    #[test]
    fn the_dots_pulse_one_after_another_and_are_even_when_still() {
        assert_eq!(dot_strength(0, None), dot_strength(2, None));
        assert!(dot_strength(0, Some(0.3)) > dot_strength(2, Some(0.3)));
        assert!(dot_strength(1, Some(0.48)) > dot_strength(0, Some(0.48)));
    }
}
