//! The app's moving things (native CP8.5): the ring of a running tool call ([`spinner`]), the
//! shine over "Thinking" ([`shimmer`]) and the dots under a reply that is still being produced
//! ([`dots`]). Each is an [`Animated`] element, and animates only while it is drawn (so only while
//! its work is in progress), only while the window is shown, and only while Windows' "Show
//! animations" (Settings, Accessibility, Visual effects) is on. Otherwise it is drawn still and
//! asks for no frame: nothing moves and nothing runs at idle. All of them share one clock
//! ([`Clock`]): one timer, at the fastest pace drawn ([`SPIN`], [`SHINE`], [`PULSE`]), however
//! many rings are on screen; the fast paces also follow the display's frames ([`Clock::frame`]:
//! Windows' timers fire on a 15.6 ms grid).
//!
//! **Smooth and cheap (CP8.10).** CP8.5 redrew the whole window on each tick (about 6.5 ms of CPU
//! a frame in a release build), so the ring turned at 12 frames a second and the dots at 6, which
//! the user found choppy (and since v0.5.1 both run at 90 frames a second, where the display
//! allows it: CP8.10 had the rings at 60 and the dots at 30). Now the rings and the dots of the
//! thread's timeline are not drawn by the rows but by a **layer** over them ([`layer`],
//! [`painter`]): a row draws an empty box of the same size and records where it is ([`Slot`]: bounds, clip, colour) as it is laid out; the
//! thread view paints the rings and dots there, at the current phase, over the timeline and under
//! everything drawn after it (the navigator's card, the scroll button, the composer and its
//! menus, the details card, the dialogs). A tick then redraws only the thread view's own few
//! elements and the frame around it: the timeline, the sidebar and the right panel are views
//! **reused from the last frame** while something moves ([`embed`], GPUI's cached views), and are
//! drawn afresh when they change (they observe their models), on any hover or focus change (GPUI
//! refreshes the window then), and at least every [`STALE`] while things move. With nothing
//! moving, with a screen reader on (GPUI's accessibility tree is rebuilt from each frame's
//! elements) or for a snapshot, every view is drawn every frame as before. The shine changes the
//! colour of text, so it stays in its row (at 12 frames a second, which the user found fine).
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

use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{
    AnyElement, AnyView, App, Bounds, ContentMask, Context, ElementId, EntityId, Global,
    HighlightStyle, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    RenderOnce, SharedString, StyleRefinement, Styled as _, StyledText, Transformation,
    TransformationMatrix, Window,
    assets::IconName,
    canvas,
    component::{Sizable as _, Size as KitSize},
    div, fill, percentage, point,
    prelude::FluentBuilder as _,
    px, radians, size,
};

use super::icons::icon;
use super::tokens::{Color, Palette};

/// One turn of the ring (Tailwind's `animate-spin`), and its frames a second: 4° a step, smooth.
/// A tick redraws only the thread view's own elements and the frame (the layer, CP8.10), so this
/// costs a few percent of one core, measured in the native Phase 8 note, CP8.10 at 60 a second (12
/// a second, 30° a step, redrawing the whole window, was CP8.5's compromise). 90 since v0.5.1, the
/// user's request; a display slower than that shows one step per frame.
pub const SPIN: (Duration, f32) = (Duration::from_secs(1), 90.);
/// One sweep of the shine, and its frames a second (in its row: each tick redraws the timeline).
pub const SHINE: (Duration, f32) = (Duration::from_millis(2200), 12.);
/// One pulse of the dots, and its frames a second: the ring's pace (v0.5.1; 30 before), painted
/// by the same layer, so the two share each redraw.
pub const PULSE: (Duration, f32) = (Duration::from_millis(1400), 90.);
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
    /// What a [`layer`] paints in its place while it moves (rings and dots); `None`: it always
    /// draws itself (the shine).
    layered: Option<Kind>,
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
            layered: None,
        }
    }

    fn layered(mut self, kind: Kind) -> Self {
        self.layered = Some(kind);
        self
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
                // Inside a view with a layer: an empty box that says where the layer paints.
                let pane = window.current_view();
                if let Some(kind) = self.layered
                    && cx
                        .try_global::<Layers>()
                        .is_some_and(|l| l.0.contains_key(&pane))
                {
                    let color = match kind {
                        Kind::Ring { .. } => window.text_style().color,
                        Kind::Dots { color } => color,
                    };
                    return div()
                        .id(self.id)
                        .child(placeholder(kind, pane, color))
                        .into_any_element();
                }
                let (period, fps) = self.pace;
                Some(Clock::tick(window, cx, period, fps))
            }
        };
        div().id(self.id).child(draw(phase)).into_any_element()
    }
}

// --- the layer (CP8.10) -----------------------------------------------------------------------

/// What the layer paints.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// A ring of this many pixels.
    Ring { size: f32 },
    /// The three dots, in this colour.
    Dots { color: Hsla },
}

/// One thing the layer paints: where its row put its box, the clip it was in, its colour.
#[derive(Clone, Debug)]
struct Slot {
    kind: Kind,
    bounds: Bounds<Pixels>,
    mask: ContentMask<Pixels>,
    color: Hsla,
}

/// The slots of each view that has a layer, as that view was last drawn.
#[derive(Default)]
struct Layers(HashMap<EntityId, Vec<Slot>>);

impl Global for Layers {}

/// Called at the start of the render of a view whose rings and dots a [`painter`] paints (the
/// thread's timeline): forgets what its last drawing recorded; its rows record their slots as
/// they are laid out. A view reused from the last frame is not rendered, so its slots stay.
pub fn layer(window: &Window, cx: &mut App) {
    cx.default_global::<Layers>()
        .0
        .insert(window.current_view(), Vec::new());
}

/// Forgets the layer of `view` (it is gone).
pub fn drop_layer(view: EntityId, cx: &mut App) {
    if cx.has_global::<Layers>() {
        cx.global_mut::<Layers>().0.remove(&view);
    }
}

/// How many slots the layer of `view` holds (tests).
pub fn slots(view: EntityId, cx: &App) -> usize {
    cx.try_global::<Layers>()
        .and_then(|l| l.0.get(&view))
        .map_or(0, Vec::len)
}

/// The empty box a layered ring or the dots leave in their row, which records its slot.
fn placeholder(kind: Kind, pane: EntityId, color: Hsla) -> AnyElement {
    let record = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        let mask = window.content_mask();
        if let Some(slots) = cx.default_global::<Layers>().0.get_mut(&pane) {
            slots.push(Slot {
                kind,
                bounds,
                mask,
                color,
            });
        }
    };
    let recorder = canvas(record, |_, _, _, _| {});
    match kind {
        Kind::Ring { size } => div()
            .flex_shrink_0()
            .size(px(size))
            .child(recorder.size_full())
            .into_any_element(),
        Kind::Dots { .. } => dots_box(
            None,
            None,
            Some(recorder.absolute().inset_0().into_any_element()),
        ),
    }
}

/// The layer's painter: an element over the whole of the view that holds it (absolute, filling
/// its parent; place it after the view with the layer and before what must cover the rings),
/// painting the slots of `pane` at the clock's phase.
pub fn painter(pane: EntityId) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, cx| {
            let Some(slots) = cx
                .try_global::<Layers>()
                .and_then(|l| l.0.get(&pane))
                .filter(|slots| !slots.is_empty())
                .cloned()
            else {
                return;
            };
            let rings = slots.iter().any(|s| matches!(s.kind, Kind::Ring { .. }));
            let dots = slots.iter().any(|s| matches!(s.kind, Kind::Dots { .. }));
            let (spin, pulse) = match motion(window, cx) {
                Motion::Off => (None, None),
                Motion::Held(phase) => (Some(phase), Some(phase)),
                // The clock redraws the view painting this (the thread view), not the reused
                // timeline under it.
                Motion::Running => (
                    rings.then(|| Clock::tick(window, cx, SPIN.0, SPIN.1)),
                    dots.then(|| Clock::tick(window, cx, PULSE.0, PULSE.1)),
                ),
            };
            for slot in slots {
                window.with_content_mask(Some(slot.mask), |window| match slot.kind {
                    Kind::Ring { size: side } => paint_ring(
                        slot.bounds,
                        side,
                        spin.unwrap_or(0.),
                        slot.color,
                        window,
                        cx,
                    ),
                    Kind::Dots { .. } => paint_dots(slot.bounds, pulse, slot.color, window),
                });
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The ring, `side` px, centred in `bounds`, turned by `phase` (0 to 1) of a turn.
fn paint_ring(
    bounds: Bounds<Pixels>,
    side: f32,
    phase: f32,
    color: Hsla,
    window: &mut Window,
    cx: &mut App,
) {
    let bounds = Bounds::centered_at(bounds.center(), size(px(side), px(side)));
    let scale = window.scale_factor();
    let centre = bounds.center();
    let turn = TransformationMatrix::unit()
        .translate(centre.scale(scale))
        .rotate(radians(phase * std::f32::consts::TAU))
        .translate(centre.scale(-scale));
    let _ = window.paint_svg(bounds, IconName::LoaderCircle.path(), None, turn, color, cx);
}

/// The three dots in the box `bounds` (laid out as [`dots_box`] lays them out).
fn paint_dots(bounds: Bounds<Pixels>, phase: Option<f32>, color: Hsla, window: &mut Window) {
    let top = bounds.origin.y + (bounds.size.height - px(DOT)) / 2.;
    for n in 0..3 {
        let left = bounds.origin.x + px(DOTS_PAD + n as f32 * (DOT + DOTS_GAP));
        window.paint_quad(
            fill(
                Bounds::new(point(left, top), size(px(DOT), px(DOT))),
                color.opacity(dot_strength(n, phase)),
            )
            .corner_radii(px(DOT / 2.)),
        );
    }
}

// --- views reused while things move (CP8.10) --------------------------------------------------

/// How long a view [`embed`]ded while things move is reused at most before it is drawn afresh
/// anyway (so a change it does not observe shows within this time).
pub const STALE: Duration = Duration::from_millis(500);

/// How long after the last tick the clock counts as running (a frame or two of slack).
const MOVING_SLACK: Duration = Duration::from_millis(250);

/// When each embedded view was last made to draw afresh.
#[derive(Default)]
struct Embedded(HashMap<EntityId, Instant>);

impl Global for Embedded {}

/// Whether views may be reused: on unless a test says otherwise.
struct Reuse(bool);

impl Global for Reuse {}

/// Lets [`embed`] reuse views (on by default, off in this crate's tests unless a test turns it on:
/// a reused view's elements are not in the frame's element dump).
pub fn allow_reuse(on: bool, cx: &mut App) {
    cx.set_global(Reuse(on));
}

/// `view` as a child of a slot whose size does not depend on the view's content (`style` gives
/// that size, e.g. `size_full`): drawn every frame as a plain child, except while something moves,
/// when it is reused from the last frame until it changes (it notifies), the window is refreshed,
/// or [`STALE`] has passed. Not with a screen reader on or in a held (snapshot) frame.
pub fn embed(
    view: impl Into<AnyView>,
    style: StyleRefinement,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let view: AnyView = view.into();
    let id = view.entity_id();
    let now = cx.background_executor().now();
    let moving = cx
        .try_global::<Clock>()
        .and_then(|clock| clock.moving_until)
        .is_some_and(|until| now < until);
    let allowed = cx.try_global::<Reuse>().map_or(!cfg!(test), |r| r.0);
    let held = cx.try_global::<Frozen>().is_some_and(|f| f.0.is_some());
    if !moving || !allowed || held || window.is_a11y_active() {
        if cx.has_global::<Embedded>() {
            cx.global_mut::<Embedded>().0.remove(&id);
        }
        return view.into_any_element();
    }
    let since = cx.default_global::<Embedded>().0.entry(id).or_insert(now);
    if now.saturating_duration_since(*since) >= STALE {
        *since = now;
        // Applies at the next tick's frame (this one is being drawn).
        cx.notify(id);
    }
    view.cached(style).into_any_element()
}

/// The one clock of every moving thing (CP8.5 review). GPUI's `with_max_fps` gives each animation
/// its own timer, and each timer redraws the whole window: three rings and the dots made four
/// unsynchronised timers, together up to the display's rate. Here the animations drawn in a frame
/// ask for the next one, and one timer redraws their views; when nothing moves any more nothing
/// asks, and the timer is not set again. Each view is redrawn at the pace of what moves in it
/// (CP8.10): the thread view, which paints the rings, at [`SPIN`]'s; the timeline, where only the
/// shine moves, at [`SHINE`]'s (one timer still: it fires at the earliest view's time).
#[derive(Default)]
struct Clock {
    /// Phases count from here, so a row drawn again goes on where it was.
    epoch: Option<std::time::Instant>,
    /// The views to redraw, each by when.
    views: Vec<(gpui_kit::EntityId, Instant)>,
    /// When the pending tick fires.
    due: Option<std::time::Instant>,
    /// Counts the timers set: a timer that is no longer the last one set does nothing.
    timer: u64,
    /// A frame callback is waiting for the window's next frame since then ([`Clock::frame`]);
    /// one that has not come within [`FRAME_PACED`] (a window gone) is asked for again.
    frame_pending: Option<Instant>,
    /// Something was drawn moving until about then ([`embed`]).
    moving_until: Option<Instant>,
    /// When each view the clock redrew was due: its next redraw is due one interval after that,
    /// not one interval after it was drawn, so a redraw that came a little late (the next display
    /// frame, the timer's grid) does not slow the pace, and one that came a little early does not
    /// speed it up (v0.5.1: at 90 a second, counting from the draw gave 60 on a 144 Hz display
    /// and 50 under the tests' 10 ms clock).
    redrawn: Vec<(gpui_kit::EntityId, Instant)>,
}

impl Global for Clock {}

/// A view due this close after a tick is redrawn with it (frames of one pace stay together).
const TICK_SLACK: Duration = Duration::from_millis(4);

/// Paces faster than this follow the display's frames ([`Clock::frame`]), not only the timer.
const FRAME_PACED: Duration = Duration::from_millis(40);

/// How long [`Clock::redrawn`] keeps a view's last due time: longer than the slowest interval
/// (the shine's, 1/12 s), after which [`Clock::tick`] no longer reads it.
const REDRAWN_KEPT: Duration = Duration::from_secs(1);

/// A view due within this of a display frame is redrawn at that frame (half a 60 Hz frame).
const FRAME_SLACK: Duration = Duration::from_millis(8);

impl Clock {
    /// The phase (0 to 1) of an animation of `period` now; asks for a redraw of the view being
    /// drawn within `1 / fps` seconds.
    fn tick(window: &Window, cx: &mut App, period: Duration, fps: f32) -> f32 {
        let now = cx.background_executor().now();
        let view = window.current_view();
        let interval = Duration::from_secs_f32(1. / fps.max(1.));
        let clock = cx.default_global::<Clock>();
        // From when this view was last due, if that was within an interval; else from now.
        let base = clock
            .redrawn
            .iter()
            .find(|(v, _)| *v == view)
            .map(|(_, at)| *at)
            .filter(|at| now.saturating_duration_since(*at) < interval)
            .unwrap_or(now);
        let want = base + interval;
        let epoch = *clock.epoch.get_or_insert(now);
        clock.moving_until = Some(want + MOVING_SLACK);
        match clock.views.iter_mut().find(|(v, _)| *v == view) {
            Some((_, due)) => *due = (*due).min(want),
            None => clock.views.push((view, want)),
        }
        let frame = interval < FRAME_PACED
            && clock
                .frame_pending
                .is_none_or(|since| now.saturating_duration_since(since) > FRAME_PACED);
        if frame {
            clock.frame_pending = Some(now);
        }
        if clock.due.is_none_or(|due| due > want) {
            Self::arm(want, cx);
        }
        if frame {
            window.on_next_frame(Self::frame);
        }
        let elapsed = now.saturating_duration_since(epoch).as_secs_f32();
        (elapsed / period.as_secs_f32()).fract()
    }

    /// At each of the display's frames while something fast moves: redraws the views due by then.
    /// Windows' timers fire on a 15.6 ms grid, so a 16.7 ms timer fires every 31 ms (30 frames a
    /// second, measured); the display's frames come every 16.7 ms. The timer stays, for a window
    /// whose frames stop (minimized) and for the tests, which have no display; whichever comes
    /// first redraws a view, the other finds it no longer due.
    fn frame(window: &mut Window, cx: &mut App) {
        let now = cx.background_executor().now();
        let clock = cx.default_global::<Clock>();
        clock.frame_pending = None;
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut clock.views)
            .into_iter()
            .partition(|(_, at)| *at <= now + FRAME_SLACK);
        // Something fast still moves: wait for the next frame too.
        let again = later.iter().any(|(_, at)| *at < now + FRAME_PACED);
        clock.views = later;
        if again {
            clock.frame_pending = Some(now);
            window.on_next_frame(Self::frame);
        }
        clock.note_redrawn(&due);
        for (view, _) in due {
            cx.notify(view);
        }
    }

    /// Remembers when each of `due` was due (the base of its next redraw, [`Clock::redrawn`]).
    fn note_redrawn(&mut self, due: &[(gpui_kit::EntityId, Instant)]) {
        // An entry older than any interval is never read again ([`Clock::tick`] uses it only
        // within one interval): drop it, so views that stopped moving or were closed do not pile
        // up over a long session.
        if let Some(latest) = due.iter().map(|(_, at)| *at).max() {
            self.redrawn
                .retain(|(_, at)| latest.saturating_duration_since(*at) < REDRAWN_KEPT);
        }
        for &(view, at) in due {
            match self.redrawn.iter_mut().find(|(v, _)| *v == view) {
                Some((_, when)) => *when = at,
                None => self.redrawn.push((view, at)),
            }
        }
    }

    /// Sets the one timer for `at` (a timer set before it no longer does anything).
    fn arm(at: Instant, cx: &mut App) {
        let wait = at.saturating_duration_since(cx.background_executor().now());
        let clock = cx.default_global::<Clock>();
        clock.due = Some(at);
        clock.timer += 1;
        let timer = clock.timer;
        cx.spawn(async move |cx| {
            cx.background_executor().timer(wait).await;
            cx.update(|cx| {
                let clock = cx.default_global::<Clock>();
                if clock.timer != timer {
                    return;
                }
                #[cfg(test)]
                probe::ticked();
                let now = cx.background_executor().now();
                let clock = cx.default_global::<Clock>();
                clock.due = None;
                let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut clock.views)
                    .into_iter()
                    .partition(|(_, at)| *at <= now + TICK_SLACK);
                let next = later.iter().map(|(_, at)| *at).min();
                clock.views = later;
                clock.note_redrawn(&due);
                if let Some(next) = next {
                    Self::arm(next, cx);
                }
                for (view, _) in due {
                    cx.notify(view);
                }
            });
        })
        .detach();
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
    .layered(Kind::Ring { size })
}

/// How strongly the shine lights character `at` of `len` at `phase` (0 to 1): a soft band that
/// enters at the left and leaves at the right.
pub fn shine_at(at: usize, len: usize, phase: f32) -> f32 {
    let centre = -BAND + phase * (len as f32 + 2. * BAND);
    (1. - (at as f32 + 0.5 - centre).abs() / BAND).max(0.)
}

/// How far towards the accent ([`Palette::primary`]) the shine's highlight is tinted: a touch of
/// colour (the user asked for the shine "more vibrant, just a touch", 2026-12-11). More makes the
/// band read as blue text rather than light, and in a dark theme any tint also dims it a little.
pub const SHINE_TINT: f32 = 0.15;
/// The least WCAG contrast between the shine's highlight and the text it sweeps. t3code's dark
/// had 2.4 before the tint (muted `#a1a1a1` under `#f5f5f5`), Zed's One Dark 1.7 and Delta 1.0
/// (invisible); 2.0 keeps the band plain in every bundled theme without the resting label
/// looking disabled.
pub const SHINE_CONTRAST: f32 = 2.0;

/// The shine's two colours for `palette`: the text it sweeps (`base`) and the band's highlight,
/// as painted over the canvas, `(base, highlight)`.
///
/// t3code sweeps muted text with the foreground; a theme can make the two the same (Zed's Delta
/// writes `#cfd1d3` for both `text` and `text.muted`), and then the band cannot be seen. So the
/// colours are derived with a guaranteed contrast instead of trusting two tokens to differ: the
/// highlight is the foreground tinted [`SHINE_TINT`] towards the accent, and the base is the
/// muted text, moved towards the canvas in steps of 5% until it is [`SHINE_CONTRAST`] away from
/// the highlight (it stays as the theme wrote it where it already is, as in t3code's light).
pub fn shine_colors(palette: &Palette) -> (Color, Color) {
    use super::button::contrast;
    let canvas = palette.background;
    let highlight = palette
        .foreground
        .over(canvas)
        .mix(palette.primary.over(canvas), SHINE_TINT);
    let muted = palette.muted_foreground.over(canvas);
    let base = (0..=20)
        .map(|step| muted.mix(canvas, step as f32 * 0.05))
        .find(|base| contrast(*base, highlight) >= SHINE_CONTRAST)
        // A theme whose text is its canvas has no contrast to find: the canvas is the farthest.
        .unwrap_or(canvas);
    (base, highlight)
}

/// `text` in `base` with a band of `shine` sweeping over it; plain `base` when still. Take the
/// colours from [`shine_colors`].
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

/// The strength of dot `n` of three at `phase`; all the same when still. Each dot swells and
/// fades on a cosine (eased, CP8.10: CP8.5's straight ramp looked stepped), one after another.
pub fn dot_strength(n: usize, phase: Option<f32>) -> f32 {
    let Some(phase) = phase else {
        return 0.6;
    };
    let t = (phase - n as f32 * 0.18).rem_euclid(1.);
    // Lit over the first 60% of its own cycle, rising and falling smoothly; dim the rest.
    let lit = if t < 0.6 {
        0.5 - 0.5 * (t / 0.6 * std::f32::consts::TAU).cos()
    } else {
        0.
    };
    0.3 + 0.7 * lit
}

/// A dot's side, the space between two and the box's padding.
const DOT: f32 = 5.;
const DOTS_GAP: f32 = 4.;
/// How far inside their box the first dot of [`dots`] is.
pub(crate) const DOTS_PAD: f32 = 4.;

/// The dots' 20 px box: the dots at `phase` in `color`, or none (`color` `None`: the layer paints
/// them), and `extra` over it.
fn dots_box(color: Option<Hsla>, phase: Option<f32>, extra: Option<AnyElement>) -> AnyElement {
    div()
        .relative()
        .flex()
        .items_center()
        .gap(px(DOTS_GAP))
        .h(px(20.))
        .px(px(DOTS_PAD))
        .children((0..3).map(|n| {
            div()
                .size(px(DOT))
                .rounded_full()
                .when_some(color, |d, color| {
                    d.bg(color.opacity(dot_strength(n, phase)))
                })
        }))
        .children(extra)
        .into_any_element()
}

/// Three small dots pulsing one after another, in `color`.
pub fn dots(id: impl Into<ElementId>, color: Hsla) -> Animated {
    Animated::new(id, PULSE, move |phase| dots_box(Some(color), phase, None))
        .layered(Kind::Dots { color })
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
    use gpui_kit::{AppContext as _, Context, Render, TestAppContext, WindowVisibility, hsla};

    /// The clock remembers when each view was due only as long as it can use it: a view that
    /// stopped moving (or was closed) leaves the list instead of staying in it for the session.
    #[test]
    fn the_clock_forgets_views_that_stopped_moving() {
        let start = Instant::now();
        let (a, b) = (EntityId::from(1u64), EntityId::from(2u64));
        let mut clock = Clock::default();
        clock.note_redrawn(&[(a, start), (b, start)]);
        assert_eq!(clock.redrawn.len(), 2);
        // `a` goes on; `b` stopped.
        let soon = start + Duration::from_millis(11);
        clock.note_redrawn(&[(a, soon)]);
        assert_eq!(clock.redrawn, vec![(a, soon), (b, start)]);
        let later = start + REDRAWN_KEPT + Duration::from_millis(1);
        clock.note_redrawn(&[(a, later)]);
        assert_eq!(clock.redrawn, vec![(a, later)]);
    }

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
        // The test clock steps 10 ms at a time: a 16.7 ms tick lands on the next step.
        assert!(
            (pace / 2..=pace + 1).contains(&n),
            "{n} redraws in a second"
        );
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.run_until_parked();
        let n = over_a_second(cx);
        assert!(n <= 1, "at most the tick pending when it stopped, then none: {n}");
    }

    /// A pane whose rings and dots a layer paints (as the thread's timeline), counting its draws.
    struct Pane(std::rc::Rc<std::cell::Cell<usize>>);

    impl Render for Pane {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            layer(window, cx);
            self.0.set(self.0.get() + 1);
            div()
                .size_full()
                .children((0..3usize).map(|n| spinner(("ring", n), 16.)))
                .child(dots("dots", hsla(0., 0., 0.5, 1.)))
        }
    }

    /// What holds the pane and paints its layer (as the thread view), counting its draws.
    struct Holder {
        pane: gpui_kit::Entity<Pane>,
        draws: std::rc::Rc<std::cell::Cell<usize>>,
    }

    impl Render for Holder {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.draws.set(self.draws.get() + 1);
            let id = self.pane.entity_id();
            div()
                .relative()
                .size_full()
                .child(embed(
                    self.pane.clone(),
                    StyleRefinement::default().size_full(),
                    window,
                    cx,
                ))
                .child(painter(id))
        }
    }

    /// CP8.10: the rings turn at 60 frames a second, but only what paints them is drawn that
    /// often: the pane under them is reused, and drawn afresh only every [`STALE`].
    #[gpui_kit::test]
    fn the_layer_moves_the_rings_without_drawing_their_rows_again(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| allow_reuse(true, cx));
        let panes = std::rc::Rc::new(std::cell::Cell::new(0));
        let holders = std::rc::Rc::new(std::cell::Cell::new(0));
        let (p, h) = (panes.clone(), holders.clone());
        let (holder, cx) = cx.add_window_view(move |_, cx| Holder {
            pane: cx.new(|_| Pane(p)),
            draws: h,
        });
        cx.run_until_parked();
        let pane = cx.update(|_, cx| holder.read(cx).pane.entity_id());
        assert_eq!(
            cx.update(|_, cx| slots(pane, cx)),
            4,
            "three rings and the dots"
        );
        panes.set(0);
        holders.set(0);
        for _ in 0..1000 {
            cx.executor().advance_clock(Duration::from_millis(1));
            cx.run_until_parked();
        }
        let (p, h) = (panes.get(), holders.get());
        assert!(h >= 50, "the layer is painted about 60 times a second: {h}");
        assert!(p <= 4, "the pane is drawn afresh only every STALE: {p}");
        assert_eq!(cx.update(|_, cx| slots(pane, cx)), 4, "its slots are kept");
        // With nothing moving (Show animations off) the rows draw themselves: no slots, no ticks.
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        assert_eq!(cx.update(|_, cx| slots(pane, cx)), 0);
        cx.update(|_, cx| allow_reuse(false, cx));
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
    fn the_shine_can_be_seen_in_every_theme_athena_ships() {
        use super::super::button::contrast;
        use crate::theme::Themes;
        for theme in Themes::new(Vec::new()).all() {
            let (base, highlight) = shine_colors(&theme.palette);
            let seen = contrast(base, highlight);
            eprintln!(
                "{:<14} base {} highlight {} contrast {seen:.2}",
                theme.name,
                base.hex(),
                highlight.hex()
            );
            assert!(seen >= SHINE_CONTRAST, "{}: {seen:.2}", theme.name);
            // The base still reads as text: it is not the canvas.
            assert!(
                contrast(base, theme.palette.background) > 2.,
                "{}: base {} on {}",
                theme.name,
                base.hex(),
                theme.palette.background.hex()
            );
        }
    }

    #[test]
    fn muted_text_as_bright_as_text_gets_a_dimmer_base_and_t3codes_keep_theirs() {
        use crate::theme::Themes;
        let themes = Themes::new(Vec::new());
        // Delta as its file writes it, muted text equal to text (the loader now maps Delta's
        // muted roles to its muted icon colour, `theme::zed`, but a user's theme may not have one).
        let mut flat = themes.find("Delta").expect("bundled").palette.clone();
        flat.muted_foreground = flat.foreground;
        let (base, highlight) = shine_colors(&flat);
        assert_ne!(base, flat.muted_foreground);
        assert!(contrast_of(base, highlight) >= SHINE_CONTRAST);
        // Delta's text #cfd1d3 with 15% of its accent #70a1ea.
        assert_eq!(highlight.hex(), "#c1cad6");
        // Delta as loaded: the base is its muted grey, dimmed until the band shows.
        let delta = &themes.find("Delta").expect("bundled").palette;
        let (base, _) = shine_colors(delta);
        eprintln!("delta base {}", base.hex());
        assert!(
            (0..=20).any(|s| base == delta.muted_foreground.mix(delta.background, s as f32 * 0.05)),
            "{}",
            base.hex()
        );
        // t3code's light keeps its muted text; its dark moves it a step at most.
        let light = Palette::light();
        assert_eq!(shine_colors(&light).0, light.muted_foreground);
        let dark = Palette::dark();
        let (base, _) = shine_colors(&dark);
        assert!(
            [0., 0.05, 0.1]
                .iter()
                .any(|t| base == dark.muted_foreground.mix(dark.background, *t)),
            "{}",
            base.hex()
        );
    }

    fn contrast_of(a: Color, b: Color) -> f32 {
        super::super::button::contrast(a, b)
    }

    #[test]
    fn a_theme_with_no_contrast_at_all_still_gets_a_base() {
        let mut palette = Palette::dark();
        palette.foreground = palette.background;
        palette.muted_foreground = palette.background;
        palette.primary = palette.background;
        let (base, _) = shine_colors(&palette);
        assert_eq!(base, palette.background);
    }

    #[test]
    fn the_dots_pulse_one_after_another_and_are_even_when_still() {
        // Smooth: no jump between two frames at 30 a second.
        for n in 0..3 {
            for f in 0..42 {
                let (a, b) = (f as f32 / 42., (f + 1) as f32 / 42.);
                let step = (dot_strength(n, Some(a)) - dot_strength(n, Some(b))).abs();
                assert!(step < 0.2, "dot {n} jumps {step} at frame {f}");
            }
        }
        assert_eq!(dot_strength(0, None), dot_strength(2, None));
        assert!(dot_strength(0, Some(0.3)) > dot_strength(2, Some(0.3)));
        assert!(dot_strength(1, Some(0.48)) > dot_strength(0, Some(0.48)));
    }
}
