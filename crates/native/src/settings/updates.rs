//! Settings ▸ About ▸ Updates (CP10.6): the "Check for updates" row in each state of
//! [`UpdateState`], as data for the page (the layout is the page's: a row with a title, a line
//! under it, buttons on the right, the release notes and a progress bar as blocks).
//!
//! t3code has no update row in its settings (it updates through Electron's updater); the look is
//! the page's own rows, in t3code's settings layout. The words are the user's ask (CP10.6):
//! "Athena is up to date", "<version> is available", "Download", "Install and restart".

use crate::model::update::UpdateState;

use super::spec::{Block, ButtonSpec, GroupSpec, Look, RowSpec, Tone};

/// Release notes longer than this are cut (the release page has the rest).
pub const NOTES_LIMIT: usize = 3000;

/// The Updates group for the page.
pub fn group(state: &UpdateState, version: &str) -> GroupSpec {
    GroupSpec::new("updates", "Updates", vec![row(state, version)])
}

fn row(state: &UpdateState, version: &str) -> RowSpec {
    let idle = "Looks at Athena's latest release on GitHub when you press the button. Nothing is checked on its own.";
    let check = |label: &str, disabled: bool| {
        vec![ButtonSpec::new("check", label, Look::Outline).disabled(disabled)]
    };
    let row = RowSpec::new("about.update", "Check for updates").keywords("upgrade new version release download install");
    match state {
        UpdateState::Idle => row.describe(idle).buttons(check("Check for updates", false)),
        UpdateState::Checking => row.describe("Asking GitHub…").buttons(check("Checking…", true)),
        UpdateState::UpToDate { latest, ahead } => {
            let text = if *ahead {
                format!("This build ({version}) is newer than the latest release ({latest}).")
            } else {
                format!("You have the latest release ({latest}).")
            };
            RowSpec::new("about.update", "Athena is up to date")
                .keywords("upgrade new version release download install")
                .describe(text)
                .badge("Up to date", Tone::Good)
                .buttons(check("Check again", false))
        }
        UpdateState::Available(release) => RowSpec::new("about.update", format!("{} is available", release.version))
            .keywords("upgrade new version release download install")
            .describe(format!(
                "You have {version}. Download fetches the installer ({}) from this release on GitHub and checks it against the release's SHA-256 file.",
                size(release.installer.size)
            ))
            .badge("New", Tone::Good)
            .buttons(vec![
                ButtonSpec::new("download", "Download", Look::Primary),
                ButtonSpec::new("check", "Check again", Look::Ghost),
            ])
            .blocks(notes(&release.notes)),
        UpdateState::Downloading { release, progress } => {
            let (done, total) = progress.get();
            let line = match total {
                Some(total) => format!(
                    "Downloading {}: {} of {} ({}%)",
                    release.version,
                    size(Some(done)),
                    size(Some(total)),
                    (done.saturating_mul(100) / total.max(1)).min(100)
                ),
                None => format!("Downloading {}: {}", release.version, size(Some(done))),
            };
            RowSpec::new("about.update", format!("{} is available", release.version))
                .keywords("upgrade new version release download install")
                .describe(line)
                .buttons(vec![ButtonSpec::new("download", "Downloading…", Look::Primary).disabled(true)])
                .block(Block::Meter {
                    used: usize::try_from(done / 1024).unwrap_or(usize::MAX),
                    limit: usize::try_from(total.unwrap_or(0) / 1024).unwrap_or(usize::MAX),
                })
                .blocks(notes(&release.notes))
        }
        UpdateState::Ready { release, .. } => RowSpec::new("about.update", format!("{} is ready to install", release.version))
            .keywords("upgrade new version release download install")
            .describe("Downloaded and checked against the release's SHA-256 file. Installing closes Athena, runs the installer and keeps your threads and settings.")
            .badge("Downloaded", Tone::Good)
            .buttons(vec![ButtonSpec::new("install", "Install and restart", Look::Primary)])
            .blocks(notes(&release.notes)),
        UpdateState::Installing { version } => RowSpec::new("about.update", format!("Installing {version}"))
            .keywords("upgrade new version release download install")
            .describe("Starting the installer. Athena closes now.")
            .buttons(vec![ButtonSpec::new("install", "Installing…", Look::Primary).disabled(true)]),
        UpdateState::Failed { error, release } => {
            let again = if release.is_some() {
                ButtonSpec::new("download", "Try again", Look::Outline)
            } else {
                ButtonSpec::new("check", "Try again", Look::Outline)
            };
            RowSpec::new("about.update", "Could not update")
                .keywords("upgrade new version release download install")
                .describe(error.clone())
                .badge("Failed", Tone::Warn)
                .buttons(vec![again])
        }
    }
}

impl RowSpec {
    fn blocks(mut self, blocks: Vec<Block>) -> Self {
        self.blocks.extend(blocks);
        self
    }
}

/// The notes as a Markdown block, cut at [`NOTES_LIMIT`] characters; none when there are none.
/// Headings are shown as bold lines ([`flat_headings`]).
fn notes(text: &str) -> Vec<Block> {
    let text = text.trim();
    if text.is_empty() {
        return vec![Block::Note("This release has no notes.".into())];
    }
    if text.chars().count() <= NOTES_LIMIT {
        return vec![Block::Markdown(flat_headings(text))];
    }
    let cut: String = text.chars().take(NOTES_LIMIT).collect();
    vec![
        Block::Markdown(format!("{}…", flat_headings(cut.trim_end()))),
        Block::Note("The notes go on at the release page on GitHub.".into()),
    ]
}

/// `## Fixed` as `**Fixed**`: a release's headings at the size of the text, so they do not stand
/// out larger than the row's own title (the settings text style sizes headings for documents).
/// Lines inside a code fence are left as they are.
fn flat_headings(text: &str) -> String {
    let mut fenced = false;
    let lines: Vec<String> = text
        .lines()
        .map(|line| {
            let trimmed = line.trim_start();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                fenced = !fenced;
                return line.to_string();
            }
            let hashes = trimmed.bytes().take_while(|b| *b == b'#').count();
            let rest = &trimmed[hashes..];
            if fenced || !(1..=6).contains(&hashes) || !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
                return line.to_string();
            }
            let title = rest.trim().trim_end_matches('#').trim_end();
            if title.is_empty() { String::new() } else { format!("**{title}**") }
        })
        .collect();
    lines.join("\n")
}

/// `34.0 MB`, `812 KB`; `unknown size` for none.
pub fn size(bytes: Option<u64>) -> String {
    match bytes {
        None => "unknown size".into(),
        Some(b) if b >= 1_000_000 => format!("{:.1} MB", b as f64 / 1_000_000.0),
        Some(b) => format!("{} KB", b.div_ceil(1000)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_in_megabytes_or_kilobytes() {
        assert_eq!(size(Some(34_000_000)), "34.0 MB");
        assert_eq!(size(Some(812_300)), "813 KB");
        assert_eq!(size(None), "unknown size");
    }

    #[test]
    fn long_notes_are_cut_at_a_character_and_point_to_the_release_page() {
        assert!(matches!(notes("")[0], Block::Note(_)));
        assert_eq!(notes("short").len(), 1);
        let long = "é".repeat(NOTES_LIMIT + 50);
        let blocks = notes(&long);
        assert_eq!(blocks.len(), 2);
        assert!(matches!(&blocks[0], Block::Markdown(t) if t.chars().count() == NOTES_LIMIT + 1));
    }

    #[test]
    fn headings_in_the_notes_read_as_bold_lines_not_large_titles() {
        let text = "## What's new\n\n- One.\n### Fixed ##\n#hashtag stays\n```\n# a comment\n```\n####### seven";
        assert_eq!(
            flat_headings(text),
            "**What's new**\n\n- One.\n**Fixed**\n#hashtag stays\n```\n# a comment\n```\n####### seven"
        );
        assert!(matches!(&notes("# Title\nbody")[0], Block::Markdown(t) if t == "**Title**\nbody"));
    }
}
