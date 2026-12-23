//! The red count on Athena's taskbar icon (CP11.16): how many threads finished, failed or wait
//! for an answer and have not been looked at.
//!
//! - **What it counts** is not decided here: `AppModel::need_you` counts the sidebar's own marks
//!   (`sidebar::data::need_you`, over the same `status_of` the rows are drawn from), so the badge
//!   and the sidebar cannot disagree. The frame sends the number when it changes
//!   (`Workspace::sync_badge`).
//! - **What it looks like** is [`icon`]: plain pixels, the same on every machine, so a story shows
//!   exactly what Windows gets.
//! - **How it gets there** is behind [`Taskbar`]; the real one is `os::OsTaskbar`. Tests record.
//!
//! The marks last as long as the app runs (`model/mod.rs`), so a restart begins with no count.
//! Notifications and the taskbar's flash are another thing (`crate::notify`) with a switch of
//! their own.
//!
//! t3code: none (its desktop app sets no taskbar badge); the look is Windows' own badge.

pub mod icon;
#[cfg(windows)]
pub mod os;

#[cfg(windows)]
pub use os::OsTaskbar;

/// Where the count is shown.
pub trait Taskbar {
    /// Shows `count` on the app's taskbar button; 0 takes the badge away.
    fn show(&self, count: usize);
}

/// What the badge says: the number, "9+" above nine, nothing for none.
pub fn label(count: usize) -> Option<&'static str> {
    const DIGITS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];
    match count {
        0 => None,
        1..=9 => Some(DIGITS[count - 1]),
        _ => Some("9+"),
    }
}

/// What a screen reader says of the badge.
pub fn description(count: usize) -> String {
    match count {
        0 => String::new(),
        1 => "1 thread needs you".to_string(),
        _ => format!("{count} threads need you"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_badge_says_the_number_up_to_nine_and_the_description_all_of_it() {
        assert_eq!(label(0), None);
        assert_eq!(label(1), Some("1"));
        assert_eq!(label(9), Some("9"));
        assert_eq!(label(10), Some("9+"));
        assert_eq!(label(250), Some("9+"));
        assert_eq!(description(1), "1 thread needs you");
        assert_eq!(description(3), "3 threads need you");
        assert_eq!(description(12), "12 threads need you");
    }
}
