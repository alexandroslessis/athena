//! The snapshot harness (`cargo test -p athena --features snapshots`): each registered
//! story, in each of its states, in GPUI Kit's light and dark theme, rendered off-screen to one PNG
//! (the states side by side, each cropped to the story's element) and compared with the approved
//! image `crates/native/snapshots/<story>-<theme>.png`.
//!
//! - A difference writes `<name>.actual.png` and `<name>.diff.png` (changed pixels red over a
//!   faded baseline) into `<target>/snapshots/` (`target/claude/snapshots/` for us) and fails,
//!   printing `snapshot-diff: <path>` per image for `scripts/native/check.ps1`.
//! - `UPDATE_SNAPSHOTS=1` accepts what was rendered as the new baseline.
//! - A story with no baseline fails the same way, with only `<name>.actual.png`.
//!
//! Rendering: GPUI's test platform with a real renderer, `gpui-pre-wgpu`'s `WgpuHeadlessRenderer`
//! (`gpui-pre-platform` wires it on Linux only; it builds and runs on Windows over Vulkan or
//! DirectX 12), and the real DirectWrite text system (`crate::testing::text_system`). Test windows
//! have a scale factor of 2, so images are at twice the logical size. No window is shown.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui_kit::{HeadlessAppContext, PlatformHeadlessRenderer};
use image::{Rgba, RgbaImage};

use super::{Story, all, button, open_story};
use crate::testing::{Layout, text_system};
use crate::theme::ThemeChoice;

/// A pixel counts as changed when any channel moved by more than this (GPU rasterisation of
/// anti-aliased edges and glyphs may differ by a step or two between drivers).
const CHANNEL_TOLERANCE: u8 = 8;
/// A smaller change counts too where it is a whole [`FILL`] by [`FILL`] square of pixels, each
/// moved by more than this: a fill that moved or changed its colour. Drivers differ along edges,
/// never over an area; and the dark theme's quiet fills are 8 steps or fewer from what they stand
/// on, so without this rule a baseline whose code-block label had no padding stayed in use after the
/// label was fixed (flaw 28 of Phase 12).
const FILL_TOLERANCE: u8 = 2;
const FILL: u32 = 4;
/// Space between two states in a story's image, filled with [`GAP_COLOR`].
const GAP: u32 = 4;
const GAP_COLOR: Rgba<u8> = Rgba([255, 0, 255, 255]);

/// A headless app that can render: real text, GPUI Kit's assets, the wgpu offscreen renderer.
pub(super) fn rendering_app() -> HeadlessAppContext {
    let mut cx = HeadlessAppContext::with_platform(
        text_system(),
        Arc::new(crate::design::AppAssets),
        || {
            gpui_wgpu::WgpuHeadlessRenderer::new()
                .map(|renderer| Some(Box::new(renderer) as Box<dyn PlatformHeadlessRenderer>))
        },
    );
    cx.update(gpui_kit::init);
    cx.update(crate::menu::init);
    // Spinners, the shine and the dots are drawn at one phase: pictures must not depend on time.
    cx.update(|cx| crate::design::motion::freeze(Some(0.4), cx));
    cx
}

/// `story` in every state under `theme`: each state cropped to the `story` element, left to
/// right, [`GAP`] pixels apart.
fn render_story(
    cx: &mut HeadlessAppContext,
    story: &'static Story,
    theme: ThemeChoice,
) -> RgbaImage {
    render_story_at(cx, story, theme, None)
}

/// [`render_story`] as a display at `scale` would draw it (`None`: the test window's own, 2).
fn render_story_at(
    cx: &mut HeadlessAppContext,
    story: &'static Story,
    theme: ThemeChoice,
    scale: Option<f32>,
) -> RgbaImage {
    let crops: Vec<RgbaImage> = (0..story.states.len())
        .map(|state| {
            let window = open_story(cx, story, state, theme);
            if let Some(scale) = scale {
                cx.update_window(window, |_, window, _| window.set_scale_factor(scale))
                    .expect("scale the story window");
                cx.run_until_parked();
                crate::testing::draw(cx, window);
                crate::testing::draw(cx, window);
            }
            let (image, bounds, scale) = cx
                .update_window(window, |_, window, _| {
                    let image = window.render_to_image();
                    (
                        image,
                        Layout::of(window).bounds("story"),
                        window.scale_factor(),
                    )
                })
                .expect("read the story window");
            // Closed once rendered: hundreds of open windows exhaust the GPU's textures.
            cx.update_window(window, |_, window, _| window.remove_window())
                .expect("close the story window");
            cx.run_until_parked();
            let image = image.expect("render the story off-screen");
            crop(&image, bounds, scale)
        })
        .collect();
    let width = crops.iter().map(RgbaImage::width).sum::<u32>()
        + GAP * (crops.len() as u32).saturating_sub(1);
    let height = crops.iter().map(RgbaImage::height).max().unwrap_or(0);
    let mut sheet = RgbaImage::from_pixel(width, height, GAP_COLOR);
    let mut x = 0;
    for crop in &crops {
        image::imageops::replace(&mut sheet, crop, i64::from(x), 0);
        x += crop.width() + GAP;
    }
    sheet
}

/// The part of `image` (device pixels) under `bounds` (logical pixels).
pub(super) fn crop(image: &RgbaImage, bounds: gpui_kit::Bounds<gpui_kit::Pixels>, scale: f32) -> RgbaImage {
    let to_px = |v: gpui_kit::Pixels| (v.as_f32() * scale).round().max(0.) as u32;
    let x = to_px(bounds.origin.x).min(image.width());
    let y = to_px(bounds.origin.y).min(image.height());
    let w = to_px(bounds.size.width).min(image.width() - x);
    let h = to_px(bounds.size.height).min(image.height() - y);
    image::imageops::crop_imm(image, x, y, w, h).to_image()
}

/// How `actual` differs from `baseline`: the number of changed pixels (all of them when the sizes
/// differ) and an image showing where.
fn compare(baseline: &RgbaImage, actual: &RgbaImage) -> (u64, RgbaImage) {
    let (w, h) = (
        baseline.width().max(actual.width()),
        baseline.height().max(actual.height()),
    );
    let at = |x: u32, y: u32| (y * w + x) as usize;
    // How far each pixel moved, on its most different channel; one that only one image has: all.
    // Worked out once: the largest sheets have seven million pixels, and this is a debug build.
    let mut moved = vec![0u8; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            moved[at(x, y)] = match (
                baseline.get_pixel_checked(x, y),
                actual.get_pixel_checked(x, y),
            ) {
                (Some(a), Some(b)) if a == b => 0,
                (Some(a), Some(b)) => {
                    let steps = a.0.iter().zip(b.0).map(|(p, q)| p.abs_diff(q));
                    steps.max().unwrap_or(0)
                }
                _ => u8::MAX,
            };
        }
    }
    let mut filled = vec![false; (w * h) as usize];
    for y in 0..h.saturating_sub(FILL - 1) {
        for x in 0..w.saturating_sub(FILL - 1) {
            if moved[at(x, y)] <= FILL_TOLERANCE {
                continue;
            }
            let square = || (0..FILL).flat_map(|dy| (0..FILL).map(move |dx| at(x + dx, y + dy)));
            if square().all(|at| moved[at] > FILL_TOLERANCE) {
                square().for_each(|at| filled[at] = true);
            }
        }
    }
    let mut diff = RgbaImage::new(w, h);
    let mut changed = 0;
    for (x, y, out) in diff.enumerate_pixels_mut() {
        let before = baseline.get_pixel_checked(x, y);
        let same = moved[at(x, y)] <= CHANNEL_TOLERANCE && !filled[at(x, y)];
        *out = if same {
            // The baseline, faded towards white, so the red stands out.
            let p = before.copied().unwrap_or(Rgba([255; 4])).0;
            let fade = |c: u8| (u16::from(c) * 3 / 10 + 255 * 7 / 10) as u8;
            Rgba([fade(p[0]), fade(p[1]), fade(p[2]), 255])
        } else {
            changed += 1;
            Rgba([255, 0, 0, 255])
        };
    }
    if baseline.dimensions() != actual.dimensions() {
        changed = u64::from(w) * u64::from(h);
    }
    (changed, diff)
}

/// `crates/native/snapshots/`.
fn baseline_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("snapshots")
}

/// `<target>/snapshots/`: the test binary is `<target>/<profile>/deps/<name>.exe`.
fn output_dir() -> PathBuf {
    let exe = std::env::current_exe().expect("the test binary's path");
    let target = exe
        .ancestors()
        .nth(3)
        .expect("the test binary lives under <target>/<profile>/deps");
    target.join("snapshots")
}

/// One line per image, straight to stderr (the test harness captures `eprintln!`, not this): the
/// run takes minutes, and without it a slow run looks like a hung one and a hung one does not say
/// where.
fn progress(name: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "snapshot: {name}");
}

#[core::prelude::v1::test]
fn every_story_matches_its_snapshot() {
    let update = std::env::var("UPDATE_SNAPSHOTS").is_ok_and(|v| v == "1");
    let out = output_dir();
    std::fs::create_dir_all(&out).expect("create the snapshot output folder");
    let mut cx = rendering_app();
    let mut failures = Vec::new();
    // `SNAPSHOT_ONLY=<substring>` renders only the stories whose name holds it (a change in work).
    let only = std::env::var("SNAPSHOT_ONLY").unwrap_or_default();
    for story in all().iter().filter(|s| s.name.contains(&only)) {
        for &theme in story.themes.choices() {
            let name = format!("{}-{}", story.name, theme.slug());
            progress(&name);
            let actual = render_story(&mut cx, story, theme);
            let baseline_path = baseline_dir().join(format!("{name}.png"));
            let actual_path = out.join(format!("{name}.actual.png"));
            let diff_path = out.join(format!("{name}.diff.png"));
            let _ = std::fs::remove_file(&actual_path);
            let _ = std::fs::remove_file(&diff_path);
            if update {
                std::fs::create_dir_all(baseline_dir()).expect("create crates/native/snapshots");
                actual.save(&baseline_path).expect("write the baseline");
                println!("snapshot-accepted: {}", baseline_path.display());
                continue;
            }
            let baseline = match image::open(&baseline_path) {
                Ok(baseline) => baseline.to_rgba8(),
                Err(_) => {
                    actual.save(&actual_path).expect("write the actual image");
                    println!("snapshot-new: {}", actual_path.display());
                    failures.push(format!(
                        "{name}: no baseline at {} (accept with UPDATE_SNAPSHOTS=1); rendered: {}",
                        baseline_path.display(),
                        actual_path.display()
                    ));
                    continue;
                }
            };
            let (changed, diff) = compare(&baseline, &actual);
            if changed > 0 {
                actual.save(&actual_path).expect("write the actual image");
                diff.save(&diff_path).expect("write the diff image");
                println!("snapshot-diff: {}", diff_path.display());
                failures.push(format!(
                    "{name}: {changed} pixels differ ({}x{} -> {}x{}); diff: {}; actual: {}",
                    baseline.width(),
                    baseline.height(),
                    actual.width(),
                    actual.height(),
                    diff_path.display(),
                    actual_path.display()
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} snapshot(s) differ:\n  {}",
        failures.len(),
        failures.join("\n  ")
    );
}

/// Every story at 100% and 150%, for a person to look at (`<target>/snapshots/scale-<percent>/`):
/// not baselines (`scale_tests.rs` has the checks). Run with `--ignored other_scales`.
#[core::prelude::v1::test]
#[ignore = "writes pictures to look at, a few minutes; run with --ignored other_scales"]
fn other_scales_are_rendered_for_review() {
    let mut cx = rendering_app();
    for scale in [1., 1.5] {
        let out = output_dir().join(format!("scale-{}", (scale * 100.) as u32));
        std::fs::create_dir_all(&out).expect("create the output folder");
        for story in all() {
            for &theme in story.themes.choices() {
                let name = format!("{}-{}", story.name, theme.slug());
                progress(&format!("{name} at {scale}"));
                render_story_at(&mut cx, story, theme, Some(scale))
                    .save(out.join(format!("{name}.png")))
                    .expect("write the picture");
            }
        }
    }
}

/// The same story rendered twice gives the same pixels, so a difference means a change.
#[core::prelude::v1::test]
fn rendering_a_story_twice_gives_the_same_pixels() {
    let mut cx = rendering_app();
    let first = render_story(&mut cx, &button::STATES_STORY, ThemeChoice::DefaultLight);
    let second = render_story(&mut cx, &button::STATES_STORY, ThemeChoice::DefaultLight);
    let (changed, _) = compare(&first, &second);
    assert_eq!(changed, 0);
    // And the image is not blank: the five states differ from one another.
    let distinct: std::collections::HashSet<_> = first.pixels().map(|p| p.0).collect();
    assert!(
        distinct.len() > 20,
        "only {} colours rendered",
        distinct.len()
    );
}

/// Flaw 28 of Phase 12: a quiet box that grew by 16 pixels is a change; a faint line along an
/// edge, as another driver draws it, is not.
#[core::prelude::v1::test]
fn a_quiet_fill_that_moved_is_a_change_and_a_faint_edge_is_not() {
    let ground = Rgba([9, 9, 9, 255]);
    let boxed = |from: u32| {
        RgbaImage::from_fn(120, 60, |x, y| match (from..110).contains(&x) && y < 48 {
            true => Rgba([17, 17, 17, 255]),
            false => ground,
        })
    };
    assert_eq!(compare(&boxed(32), &boxed(16)).0, 16 * 48);
    assert_eq!(compare(&boxed(32), &boxed(31)).0, 0, "one column of an edge");
}

/// The deliberately broken variant (the button squeezed too narrow for its label) does not match
/// the real story's image.
#[core::prelude::v1::test]
fn a_squeezed_button_is_caught_by_the_snapshot_comparison() {
    let mut cx = rendering_app();
    let good = render_story(&mut cx, &button::STATES_STORY, ThemeChoice::DefaultLight);
    let broken = render_story(&mut cx, &button::SQUEEZED_STORY, ThemeChoice::DefaultLight);
    let (changed, _) = compare(&good, &broken);
    assert!(changed > 100, "only {changed} pixels changed");
}

/// CP10.9: the open row under the pointer (its fill, and its action buttons' backdrop to the
/// right edge) is round at all four corners. The right two were square: the backdrop was drawn
/// over them and GPUI's overflow mask does not follow rounded corners. A pixel at the row's very
/// corner shows the sidebar's colour on the right as on the left, and not the row's fill.
#[core::prelude::v1::test]
fn the_open_row_under_the_pointer_has_four_round_corners() {
    let mut cx = rendering_app();
    for theme in [ThemeChoice::T3Light, ThemeChoice::T3Dark] {
        let window = open_story(&mut cx, &super::sidebar::SIDEBAR_CORNERS, 0, theme);
        let (image, row, scale) = cx
            .update_window(window, |_, window, _| {
                (
                    window.render_to_image(),
                    Layout::of(window).bounds("thread-t4"),
                    window.scale_factor(),
                )
            })
            .expect("read the window");
        let image = image.expect("render off-screen");
        let at = |x: f32, y: f32| *image.get_pixel((x * scale) as u32, (y * scale) as u32);
        let (left, right) = (row.left().as_f32(), row.right().as_f32());
        let (top, bottom) = (row.top().as_f32(), row.bottom().as_f32());
        let fill = at(left + 2., (top + bottom) / 2.);
        let corners = [
            ("top left", at(left, top)),
            ("top right", at(right - 0.5, top)),
            ("bottom left", at(left, bottom - 0.5)),
            ("bottom right", at(right - 0.5, bottom - 0.5)),
        ];
        for (name, pixel) in corners {
            assert_ne!(
                pixel, fill,
                "{theme:?}: the {name} corner shows the row's fill, so it is square"
            );
            assert_eq!(pixel, corners[0].1, "{theme:?}: the {name} corner differs from the top left");
        }
    }
}
