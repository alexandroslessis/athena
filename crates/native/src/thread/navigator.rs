//! The message navigator (CP8.4, finding 23): a thin column at the left of the thread, one short
//! horizontal mark per message the user wrote, spread over a strip centred in the thread's height.
//! The marks of the turns on screen are brighter, the current one longer; under the pointer the
//! marks swell around the one pointed at (t3code's fisheye) and a card shows that message's first
//! words and the start of the turn's last reply; a click brings the message to the top.
//!
//! It shows only with two user messages or more and only where it fits left of the text column
//! (a 48 px gutter, t3code's `TIMELINE_MINIMAP_PERSISTENT_GUTTER`): the strip never covers the
//! text. The card, like t3code's (`left-8 w-80`), always shows beside the marks while a mark is
//! pointed at or chosen with the keys, even where it lies over part of the text column (the
//! user's decision, 2026-12-02: the CP8.4 review had hidden it below about 1160 px). It stays
//! inside the thread area ([`card_width`], [`card_centre`]), takes no clicks and no wheel (the
//! text under it still scrolls), and goes when the pointer leaves the strip. Keyboard: the strip
//! is one Tab stop named "Jump to message: <first words>"; the arrow keys, Home and End move the
//! highlight, Enter or Space jumps (t3code's strip is a `<button>` with the same keys). t3code's
//! previous / next chevrons above and below the strip are not built (the arrow keys do it).
//!
//! Every message of the thread has its mark from the start, loaded or not (CP10.4): the marks
//! come from `ThreadModel::marks` (the backend's index of the user's messages for those older
//! than the loaded rows). A mark not loaded has no row: it is above everything on screen, never
//! "in view", and its card shows the message's first words only. Choosing it loads the older
//! pages it needs, then scrolls there.
//!
//! The rules (sizes, which mark is current, which is under the pointer) are plain functions with
//! unit tests; the thread view draws them (`view.rs`, `ThreadView::navigator`). Views never call
//! the core: a jump is `ThreadModel::jump_to`.
//!
//! t3code: `apps/web/src/components/chat/TimelineMinimap.tsx` (the strip, the marks and their
//! `scale-x` by distance, the card `left-8 w-80 rounded-xl p-3`), `chat/MessagesTimeline.logic.ts`
//! (`resolveTimelineMinimapHeightStyle`, `resolveTimelineMinimapTopPercent`,
//! `resolveTimelineMinimapIndexFromPointer`, `resolveTimelineMinimapCurrentIndex`,
//! `isTimelineMinimapTurnVisible`, the gutter rules), `chat/timelineMinimapItems.ts` (the card's
//! text). References: `app-message_navigator-hover-dark.jpg`,
//! `app-thread-details_open-maximized-dark.jpg`.

use std::ops::Range;

/// Below this many user messages the navigator is not shown (`TIMELINE_MINIMAP_MIN_ITEMS`).
pub const MIN_ITEMS: usize = 2;
/// The space between two marks when the strip has room (`TIMELINE_MINIMAP_ITEM_SPACING`).
pub const SPACING: f32 = 8.;
/// What the strip leaves free of the thread's height (`calc(100% - 14.75rem)`), at least 64 px.
pub const HEIGHT_MARGIN: f32 = 236.;
pub const MIN_HEIGHT: f32 = 64.;
/// From the thread's left edge to the strip (`left-3`).
pub const LEFT: f32 = 12.;
/// A mark at full length (`w-6`) and its thickness (`h-0.5`).
pub const MARK_WIDTH: f32 = 24.;
pub const MARK_HEIGHT: f32 = 2.;
/// The gutter left of the text column the navigator needs (`TIMELINE_MINIMAP_PERSISTENT_GUTTER`).
pub const GUTTER: f32 = 48.;
/// The hit strip's width at most (`TIMELINE_MINIMAP_HIT_STRIP_MAX_WIDTH`).
pub const HIT_WIDTH: f32 = 40.;
/// The card: its left edge from the strip's (`left-8`) and its width (`w-80`).
pub const CARD_LEFT: f32 = 32.;
pub const CARD_WIDTH: f32 = 320.;

/// The free space left of the text column in a thread area `width` wide (the column is
/// `view::LANE` at most, with `view::ROW_PAD` on each side when narrower).
pub fn gutter(width: f32) -> f32 {
    let column = (width - 2. * super::view::ROW_PAD)
        .min(super::view::LANE)
        .max(0.);
    ((width - column) / 2.).max(0.)
}

/// The narrowest card worth showing: the first words and two or three lines of the reply.
pub const CARD_MIN_WIDTH: f32 = 160.;
/// What the card leaves free before the text column.
pub const CARD_GAP: f32 = 8.;

/// The card's width in a thread area `width` wide: [`CARD_WIDTH`], or what is left right of the
/// marks when the area is narrower (it never leaves the area). It may lie over the text column, as
/// t3code's does (user's decision, 2026-12-02).
pub fn card_width(width: f32) -> f32 {
    (width - LEFT - CARD_LEFT - CARD_GAP).clamp(0., CARD_WIDTH)
}

/// The card's tallest: its padding, the title line and three lines of reply.
pub const CARD_MAX_HEIGHT: f32 = 112.;

/// Where the card's middle goes for a mark at `at` (from the area's top) in an area `height`
/// high: on the mark, moved in so the whole card stays inside the area.
pub fn card_centre(at: f32, height: f32) -> f32 {
    let half = CARD_MAX_HEIGHT / 2.;
    if height <= CARD_MAX_HEIGHT {
        return height / 2.;
    }
    at.clamp(half, height - half)
}

/// Whether the navigator shows: enough messages, and room left of the text column.
pub fn shows(items: usize, width: f32) -> bool {
    shows_shifted(items, width, 0.)
}

/// The free space left of the text column when the column is moved `shift` px left of the centre
/// (the details card's room with the sidebar hidden, CP8.10: `details::lane_shift`).
pub fn gutter_shifted(width: f32, shift: f32) -> f32 {
    (gutter(width) - shift).max(0.)
}

/// [`shows`] with the column moved `shift` px left of the centre.
pub fn shows_shifted(items: usize, width: f32, shift: f32) -> bool {
    items >= MIN_ITEMS && gutter_shifted(width, shift) >= GUTTER
}

/// The strip's height for `items` marks in a thread area `height` high.
pub fn strip_height(items: usize, height: f32) -> f32 {
    let natural = (items.saturating_sub(1) as f32 * SPACING).max(1.);
    natural.min((height - HEIGHT_MARGIN).max(MIN_HEIGHT))
}

/// Where mark `index` of `items` sits on a strip `height` high (its centre line).
pub fn mark_top(index: usize, items: usize, height: f32) -> f32 {
    if items <= 1 {
        return 0.;
    }
    index.min(items - 1) as f32 / (items - 1) as f32 * height
}

/// The mark nearest to `y` (from the strip's top) on a strip `height` high.
pub fn index_at(items: usize, height: f32, y: f32) -> Option<usize> {
    if items == 0 || height <= 0. {
        return None;
    }
    if items == 1 {
        return Some(0);
    }
    let progress = (y / height).clamp(0., 1.);
    Some(((progress * (items - 1) as f32).round() as usize).min(items - 1))
}

/// The message being read: the first user message on screen, else the one whose turn is on
/// screen (the last before the top). `rows` are the user messages' row indexes, in order; `None`
/// for a message not loaded (it comes before every loaded row).
pub fn current_index(visible: &Range<usize>, rows: &[Option<usize>]) -> Option<usize> {
    let mut before = None;
    for (index, row) in rows.iter().enumerate() {
        let Some(row) = row else {
            before = Some(index);
            continue;
        };
        if *row >= visible.start {
            return if *row < visible.end {
                Some(index)
            } else {
                before
            };
        }
        before = Some(index);
    }
    before
}

/// Whether the turn of user message `index` (its row up to the next message's) is on screen. A
/// message not loaded has rows on screen only when it is the last one not loaded: the loaded rows
/// before the first loaded message are the end of its turn.
pub fn turn_visible(index: usize, rows: &[Option<usize>], visible: &Range<usize>) -> bool {
    let next = rows.get(index + 1).copied();
    let start = match rows[index] {
        Some(row) => row,
        None if next.is_none_or(|n| n.is_some()) => 0,
        None => return false,
    };
    let next = next.flatten();
    start < visible.end && next.is_none_or(|next| next > visible.start)
}

/// A mark's length as a fraction of [`MARK_WIDTH`]: by its distance from the mark under the
/// pointer (t3code's `scale-x-100 / 0.667 / 0.417 / 0.333`); with nothing pointed at, the
/// current message's mark is the longer one.
pub fn mark_scale(distance: Option<usize>, current: bool) -> f32 {
    match distance {
        Some(0) => 1.,
        Some(1) => 0.667,
        Some(2) => 0.417,
        Some(_) => 0.333,
        None if current => 0.667,
        None => 0.333,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_shows_with_two_messages_and_a_gutter_only() {
        // 1100 px: (1100 - 736) / 2 = 182 px of gutter.
        assert!(shows(2, 1100.));
        assert!(!shows(1, 1100.), "fewer than two messages");
        // 800 px: (800 - 736) / 2 = 32: no room, the marks would touch the text.
        assert!(!shows(5, 800.));
        assert_eq!(gutter(832.), 48.);
        assert!(shows(5, 832.));
        // Narrow: the column fills the area but its row padding.
        assert_eq!(gutter(400.), 16.);
    }

    #[test]
    fn the_card_always_shows_and_stays_inside_the_area() {
        // Narrow gutters too (user's decision, 2026-12-02): t3code's 320 px.
        for width in [832., 900., 1100., 1200., 1600., 2400.] {
            assert_eq!(card_width(width), CARD_WIDTH, "{width}");
            assert!(LEFT + CARD_LEFT + card_width(width) <= width);
        }
        assert_eq!(card_width(300.), 300. - LEFT - CARD_LEFT - CARD_GAP);
        // On its mark, moved in at the top and the bottom of the area.
        assert_eq!(card_centre(300., 700.), 300.);
        assert_eq!(card_centre(10., 700.), CARD_MAX_HEIGHT / 2.);
        assert_eq!(card_centre(695., 700.), 700. - CARD_MAX_HEIGHT / 2.);
        assert_eq!(card_centre(40., 80.), 40.);
    }

    #[test]
    fn the_strip_is_eight_pixels_a_mark_until_the_area_is_too_short() {
        assert_eq!(strip_height(2, 800.), 8.);
        assert_eq!(strip_height(11, 800.), 80.);
        // 200 messages in a 600 px area: 600 - 236 = 364 px.
        assert_eq!(strip_height(200, 600.), 364.);
        // Never under 64 px.
        assert_eq!(strip_height(200, 200.), 64.);
    }

    #[test]
    fn marks_spread_over_the_strip_and_the_pointer_finds_the_nearest() {
        assert_eq!(mark_top(0, 5, 80.), 0.);
        assert_eq!(mark_top(4, 5, 80.), 80.);
        assert_eq!(mark_top(2, 5, 80.), 40.);
        assert_eq!(index_at(5, 80., 0.), Some(0));
        assert_eq!(index_at(5, 80., 41.), Some(2));
        assert_eq!(index_at(5, 80., 200.), Some(4), "below the strip: the last");
        assert_eq!(index_at(5, 80., -10.), Some(0));
        assert_eq!(index_at(0, 80., 10.), None);
    }

    #[test]
    fn the_current_message_is_the_first_on_screen_else_the_turn_being_read() {
        let rows = [Some(0), Some(4), Some(9), Some(15)];
        assert_eq!(current_index(&(3..8), &rows), Some(1), "row 4 is on screen");
        assert_eq!(
            current_index(&(10..14), &rows),
            Some(2),
            "inside the turn of row 9"
        );
        assert_eq!(current_index(&(20..25), &rows), Some(3));
        assert_eq!(current_index(&(0..2), &rows), Some(0));
        assert!(turn_visible(2, &rows, &(10..14)));
        assert!(!turn_visible(1, &rows, &(10..14)));
        assert!(
            turn_visible(3, &rows, &(20..25)),
            "the last turn runs to the end"
        );
    }

    /// Marks over an index longer than the loaded rows (CP10.4): 50 messages, the last 3 loaded
    /// at rows 2, 6 and 11 (rows 0 and 1 end the turn of message 46).
    #[test]
    fn marks_not_loaded_come_before_the_loaded_rows() {
        let mut rows: Vec<Option<usize>> = vec![None; 47];
        rows.extend([Some(2), Some(6), Some(11)]);
        assert_eq!(rows.len(), 50);
        // The top of the loaded rows: the end of the last unloaded message's turn.
        assert_eq!(current_index(&(0..2), &rows), Some(46));
        assert!(turn_visible(46, &rows, &(0..2)));
        assert!(
            !turn_visible(45, &rows, &(0..2)),
            "not loaded, not on screen"
        );
        assert!(!turn_visible(0, &rows, &(0..20)));
        // A loaded message on screen is the current one.
        assert_eq!(current_index(&(5..9), &rows), Some(48));
        assert_eq!(current_index(&(12..15), &rows), Some(49));
        assert!(turn_visible(49, &rows, &(12..15)));
        // Every mark is on the strip, spread over it; the pointer finds the unloaded ones too.
        let height = strip_height(rows.len(), 600.);
        assert_eq!(height, (49. * SPACING).min(600. - HEIGHT_MARGIN));
        assert_eq!(index_at(rows.len(), height, 0.), Some(0));
        assert_eq!(mark_top(49, rows.len(), height), height);
        // Nothing loaded but the turn's end: the whole screen is the last unloaded message's.
        let none: Vec<Option<usize>> = vec![None; 4];
        assert_eq!(current_index(&(0..3), &none), Some(3));
        assert!(turn_visible(3, &none, &(0..3)));
        assert!(!turn_visible(2, &none, &(0..3)));
    }

    #[test]
    fn marks_swell_around_the_one_pointed_at() {
        assert_eq!(mark_scale(Some(0), false), 1.);
        assert_eq!(mark_scale(Some(1), true), 0.667);
        assert_eq!(mark_scale(Some(5), true), 0.333);
        assert_eq!(mark_scale(None, true), 0.667);
        assert_eq!(mark_scale(None, false), 0.333);
    }
}
