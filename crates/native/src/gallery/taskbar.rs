//! The count on the taskbar icon (CP11.16), `taskbar-count`: the pictures Windows is given
//! (`taskbar::icon`) for 1, 9 and more than nine, one state per scale of the taskbar (100, 150 and
//! 200 %). Each twice: pixel for pixel as in a snapshot (whose window has a scale of 2), and four
//! times as large with every pixel a square. The taskbar's own background is Windows', not ours:
//! the light and the dark theme stand in for it.

use std::sync::{Arc, LazyLock};

use gpui_kit::{
    AnyElement, App, ImageSource, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderImage, Styled as _, Window, div, img, px,
};

use super::{Interaction, State, Story, Themes};
use crate::{dev::ProbeExt as _, taskbar};

const fn at_rest(name: &'static str) -> State {
    State {
        name,
        interaction: Interaction::None,
    }
}

const STATES: [State; 3] = [at_rest("100"), at_rest("150"), at_rest("200")];

/// The counts shown: the narrowest figure, a wide one, and "9+".
const COUNTS: [usize; 3] = [1, 9, 12];
/// How much larger the second picture is.
const ZOOM: u32 = 4;
/// A snapshot window's scale factor.
const SCALE: f32 = 2.;

/// A badge as the renderer wants it, `zoom` times as large.
struct Picture {
    image: Arc<RenderImage>,
    /// Its side in the window's logical pixels.
    side: f32,
}

fn picture(count: usize, size: u32, zoom: u32) -> Option<Picture> {
    let badge = taskbar::icon::draw(taskbar::label(count)?, size)?;
    let mut pixels = image::RgbaImage::from_raw(size, size, badge.rgba)?;
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    let side = size * zoom;
    let pixels = image::imageops::resize(&pixels, side, side, image::imageops::Nearest);
    Some(Picture {
        image: Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])),
        side: side as f32 / SCALE,
    })
}

/// Made once: a story is drawn anew on every frame, and each new image takes room in the
/// renderer's atlas.
static PICTURES: LazyLock<Vec<Vec<[Picture; 2]>>> = LazyLock::new(|| {
    [96, 144, 192]
        .iter()
        .map(|dpi| {
            let size = taskbar::icon::size_for(*dpi);
            COUNTS
                .iter()
                .filter_map(|count| Some([picture(*count, size, 1)?, picture(*count, size, ZOOM)?]))
                .collect()
        })
        .collect()
});

fn cell(state: &State, _: &mut Window, _: &mut App) -> AnyElement {
    let scale = STATES.iter().position(|s| s.name == state.name).unwrap_or(0);
    div()
        .id("taskbar-count")
        .flex()
        .items_end()
        .gap(px(16.))
        .children(PICTURES[scale].iter().zip(COUNTS).map(|(pictures, count)| {
            div()
                .flex()
                .items_end()
                .gap(px(8.))
                .children(pictures.iter().zip(["count", "count-large"]).map(|(picture, name)| {
                    div()
                        .id(gpui_kit::ElementId::Name(format!("{name}-{count}").into()))
                        .flex_shrink_0()
                        .size(px(picture.side))
                        .child(
                            img(ImageSource::Render(picture.image.clone())).size(px(picture.side)),
                        )
                        .probe()
                }))
        }))
        .probe()
        .into_any_element()
}

/// The badge at the three scales.
pub static TASKBAR_COUNT: Story = Story {
    name: "taskbar-count",
    title: "Count on the taskbar icon",
    size: (330., 88.),
    themes: Themes::T3,
    states: &STATES,
    render: cell,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gallery::open_story;
    use crate::testing::{headless_app, layout};
    use crate::theme::ThemeChoice;

    #[test]
    fn the_story_shows_every_count_pixel_for_pixel_and_enlarged() {
        let mut cx = headless_app();
        for (ix, side) in [8., 12., 16.].into_iter().enumerate() {
            let window = open_story(&mut cx, &TASKBAR_COUNT, ix, ThemeChoice::T3Dark);
            let l = layout(&mut cx, window);
            for count in COUNTS {
                let small = l.bounds(&format!("count-{count}"));
                let large = l.bounds(&format!("count-large-{count}"));
                assert_eq!(small.size.width.as_f32(), side);
                assert_eq!(large.size.width.as_f32(), side * ZOOM as f32);
                assert!(large.right().as_f32() <= TASKBAR_COUNT.size.0);
            }
        }
    }
}
