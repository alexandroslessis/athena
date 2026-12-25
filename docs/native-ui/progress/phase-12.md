# Phase 12 progress (Athena)

Worktree: `C:\Users\alexandros\repos\athena-n12`   Branch: native/p12-subagents   Base: 280d26d (`main`)

The plan is Phase 12 in [../PHASES.md](../PHASES.md). One section per checkpoint, newest last.
CP12.6 goes first on purpose (the order of window 1 is CP12.6, CP12.1, CP12.2).

## CP12.6 — The flaws found
Model: Opus 5.6, effort high (subagent)

### What changed

1. **One count (flaw 1).** `git status` runs with `--untracked-files=all` (`crates/core/src/git.rs`), and the header, the
   details card and the panel take their lines from one function, `ChangeStats::lines()` (`crates/core/src/git_review.rs`). A file too
   large to read is left out of all three; the Changes tooltip says so under its table
   (`thread/details_tip.rs`, `changes-uncounted`). The numbers of the cost are under Tests.
2. **The palette's rows and the keys (2, 3).** Rows and headings keep their height, and the list
   follows the selection through the new `design::scroll::reveal`: the first and the last row bring the
   list's own padding along, which GPUI's `scroll_to_item` leaves cut off.
   **Every other list that scrolls** was checked for both. Fixed too: the search results of Settings (both faults)
   and the choices of a question above the message box (both faults). Moved to `reveal`: the `@` and `/` list and
   the model picker. Right already: agent menu, subagent models, branch and Python menus, file tree,
   sidebar, Settings' sections and option lists, Skills, Import.
3. **Tooltips (4).** `design/tooltip.rs`: a press or a key while the pointer rests on a control ends its tooltip until
   the pointer has left the control. Controls use `.tip(..)` in place of GPUI's `.tooltip(..)` (16
   files), and the window's root has one listener (`tooltip::watch`).
4. **Titles (5).** `crates/store/src/titles.rs`: a prompt in t3code's envelope (its instructions, then
   `<user_request>`) gives the user's own text to the first title, the title made without a model and the title model. A
   thread that already has the tag as its title gets its first real line whenever its record is read; the store is not written.
   Imported threads too.
5. **Why a subagent failed (6).** The reason was lost in three places in `crates/runtime/src/delegate.rs`: an endpoint without
   credits (HTTP 402) ends with a notice that was not read as an error; an empty last reply gave
   "failed" with no words; one that had written something before it failed was shown with those words instead of the
   error. Now the reason is never empty. The closed card has it in red under its line, the opened one has it as its last
   row, and the accessible name ends in "Failed: <reason>". A delegation refused as a whole says why when opened.
6. **Maximize (7).** Struck: the user clicked it with a real mouse on 2026-12-24 and it maximized. Marked in PHASES.md.
7. **The renamed title (8).** The field's text stands on the line of the text beside it (`thread/header.rs`).
8. **Switches (24).** A token of its own, `switch_track` (light `#86868f`, dark `#6a6a6a`), at least 3:1 against the
   canvas, card, popover, sidebar and the muted and accent fills. For an imported theme it is worked out from that theme's border
   colour, moved towards its text until it has 3:1.
9. **Sandbox (25, 30).** `defaults()` has `terminal.sandbox: "off"`. All choices of Settings are checked by one test. An unknown word
   in the file shows as Off, which is how it acts. The sentence reads "Commands run in the sandbox may write here".
10. **File finder (26).** The row, its highlight and its click area fill the list.
11. **Black strip (27).** Kit's scrollbar had a track in the canvas's colour; it is transparent now, everywhere in the app.
12. **Code block's language (28).** The app has had the 8 px in every block since CP8.5. The story's *picture* was older:
    the snapshot comparison ignores a change of up to 8 colour steps, and in the dark theme the label's fill is 8 steps from
    the block, so the old picture went on passing. The comparison now also counts a fill that moved (a 4 by 4 square with every
    pixel more than 2 steps off, `gallery/snapshots.rs`). The empty strip above the code is the label's 36 px row, as in
    t3code: another cause, so it stays.
13. **The palette's search (29).** Each word matches at the start of a word, inside one, or as letters close
    together (`near` in `palette.rs`). The file finder keeps its rule.
14. **Find bar (31).** The conversation starts below the bar while it is open. The code that scrolled a match clear of the
    bar is gone, since nothing is under it now.

Docs: FEATURES, GAPS (3.32), ARCHITECTURE, PITFALLS, TESTING, PHASES, the user guide (shortcuts, projects and threads).

### Tests

- `cargo build --workspace --locked`: ok. `athena` 1,312 passed (6 ignored); `athena_core` 465 (2 ignored); `athena_runtime` 296 and turns 353 (7 ignored); `athena_store` 39; `athena-acp` 94 and 68. The other crates did not change.
- **Shown to fail without the fix**, in one run with the fixes undone (11 of 11 failed): the palette's rows and keys (2, 3), Settings' search results, the
  tooltip (4), the subagent's reason on the card and as last row (6), the renamed title (8), the switch in
  every theme (24), the finder's row (26), the scrollbar's track (27), the Sandbox sentence (30), the find bar (31).
  `a_failed_subagent_says_why` (`crates/runtime/tests/turns.rs`) failed on the old code earlier.
- Not run against the old code by the implementer: the new tests of 1, 5, 25, 28, 29 and of the question panel (the review did: all fail).
- New besides these: `a_new_repository_lists_every_file_of_a_new_folder` (1), `a_thread_is_not_named_by_the_block_an_editor_puts_before_the_prompt` and
  3 in `titles.rs` (5), `every_choice_shows_what_is_in_use` (25), `a_quiet_fill_that_moved_is_a_change_and_a_faint_edge_is_not` (28),
  `every_control_gets_its_tooltip_through_tip` (4, reads the source).
- **The cost of listing every new file** (`header_git_timings` in `panel/perf_tests.rs`, ignored by default; debug build, medians of 5):

  | New files | `git status`, by folder (before) | `git status`, every file | The header's whole read |
  |---|---|---|---|
  | 0 | 55 ms | 54 ms | 306 ms |
  | 1,000 | 55 ms | 56 ms | 613 ms |
  | 5,000 | 54 ms | 66 ms | 653 ms |
  | 20,000 | 54 ms | 105 ms | 843 ms |

  It runs in the background, so nothing waits for it.
- After the full run of `check.ps1` I made `compare()` in `gallery/snapshots.rs` faster (the first version was slow on the largest
  sheets), and ran its unit test and the stories named `thread-` again: the same differences, 178 s for them.

### Snapshot differences (not accepted)

`scripts/native/check.ps1`: build, tests, `check-names` and `check-docs` ok; the snapshot step fails on 30 changed and 0 new images.
I did not look at the pictures (only at the old `thread-navigator-t3-dark`, to find flaw 28's cause); what changed was read from where and to which colour the pixels moved.

- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\athena-agents-t3-dark.diff.png`, `athena-agents-t3-dark.actual.png`: switches that are off
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\athena-agents-t3-light.diff.png`, `athena-agents-t3-light.actual.png`: switches that are off
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\athena-skills-t3-dark.diff.png`, `athena-skills-t3-dark.actual.png`: a switch that is off
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\athena-skills-t3-light.diff.png`, `athena-skills-t3-light.actual.png`: a switch that is off
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\composer-t3-dark.diff.png`, `composer-t3-dark.actual.png`: no black strip behind the scrollbar
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\file-finder-t3-dark.diff.png`, `file-finder-t3-dark.actual.png`: the highlight fills the row
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\file-finder-t3-light.diff.png`, `file-finder-t3-light.actual.png`: the highlight fills the row
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\palette-t3-dark.diff.png`, `palette-t3-dark.actual.png`: rows of full height
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\palette-t3-light.diff.png`, `palette-t3-light.actual.png`: rows of full height
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-diff-divider-t3-dark.diff.png`, `panel-diff-divider-t3-dark.actual.png`: only the scrollbar, as in `panel-diff`
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-diff-divider-t3-light.diff.png`, `panel-diff-divider-t3-light.actual.png`: only the scrollbar, as in `panel-diff`
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-diff-t3-dark.diff.png`, `panel-diff-t3-dark.actual.png`: only the scrollbar: its track no longer covers the right edge of the lines
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-diff-t3-light.diff.png`, `panel-diff-t3-light.actual.png`: only the scrollbar: its track no longer covers the right edge of the lines
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-files-t3-dark.diff.png`, `panel-files-t3-dark.actual.png`: only the scrollbar: the letters under its track show
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-files-t3-light.diff.png`, `panel-files-t3-light.actual.png`: only the scrollbar: the letters under its track show
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\settings-import-t3-dark.diff.png`, `settings-import-t3-dark.actual.png`: switches that are off, here disabled ones (Kit draws a disabled switch at half strength)
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\settings-import-t3-light.diff.png`, `settings-import-t3-light.actual.png`: switches that are off, here disabled ones (Kit draws a disabled switch at half strength)
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\settings-t3-dark.diff.png`, `settings-t3-dark.actual.png`: switches that are off; **Off** chosen on the Sandbox page
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\settings-t3-light.diff.png`, `settings-t3-light.actual.png`: switches that are off; **Off** chosen on the Sandbox page
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-background-told-t3-dark.diff.png`, `thread-background-told-t3-dark.actual.png`: the failed card has its reason on a line of its own, and what is under it moves down 20 px
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-background-told-t3-light.diff.png`, `thread-background-told-t3-light.actual.png`: the failed card has its reason on a line of its own, and what is under it moves down 20 px
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-details-t3-dark.diff.png`, `thread-details-t3-dark.actual.png`: a new state in the sheet (the Changes tooltip with files too large to read), so the sheet is wider
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-details-t3-light.diff.png`, `thread-details-t3-light.actual.png`: a new state in the sheet (the Changes tooltip with files too large to read), so the sheet is wider
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-find-t3-dark.diff.png`, `thread-find-t3-dark.actual.png`: the conversation starts below the bar
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-find-t3-light.diff.png`, `thread-find-t3-light.actual.png`: the conversation starts below the bar
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-header-t3-dark.diff.png`, `thread-header-t3-dark.actual.png`: the renamed title's text is on the line beside it
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-header-t3-light.diff.png`, `thread-header-t3-light.actual.png`: the renamed title's text is on the line beside it
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-navigator-t3-dark.diff.png`, `thread-navigator-t3-dark.actual.png`: **a stale picture** (flaw 28): the 8 px left of the code's language, in the app since CP8.5
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\tokens-swatches-dark.diff.png`, `tokens-swatches-dark.actual.png`: the new token `switch_track`; the swatches after it move on
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\tokens-swatches-light.diff.png`, `tokens-swatches-light.actual.png`: the new token `switch_track`; the swatches after it move on

### For the reviewer

- **5 never cuts a user's own words:** only the whole envelope counts (the instructions' tag first, closed, then
  `<user_request>`). Please try odd prompts against `unwrapped` in `crates/store/src/titles.rs`. Reading a list of threads looks
  into the messages only of those whose title is the tag.
- **The count in odd repositories** (no commit, a subfolder, ignored files): `git.rs`, `git_review.rs`. `review_list` in
  `git_review.rs` is now called by tests only; I left it.
- **Deviation, 4:** any press or key ends the tooltip, not only one that opens something. At the button it can't be known
  what a click will open, and t3code's tooltips close on a press too.
- **Deviation, 24:** an imported theme that is too faint gets a stronger fill, not a border: Kit's switch takes a colour
  for its track but no border.
- **29, my reading of "close together":** see `near` in `palette.rs` for the exact limit. "tgl" still finds "Toggle
  sidebar"; "tog" no longer finds "Quick question about regex".
- **6, the pane:** the right panel's subagent pane does not exist before CP12.1. It should take the reason from
  `Subtask::why()` (`thread/tools.rs`), as the card does.
- **The stricter snapshot comparison** can show pictures that were stale for a while. They are listed above as such.
- `design/tooltip.rs` listens to every pointer move and key of the window; it does nothing unless a control is under rest.

**Found on the way, for later checkpoints**
- CP12.8: Kit paints a faint pill behind a code block's language; t3code has none.
- GAPS 3.32: the thread's own turn that ends on HTTP 402 may lack its reason after a restart, as the subagent's did. Not looked into.
- CP12.2 (window 1's last): the changelog has no entry for this checkpoint yet.

### Checklist for the user

1. In a folder with a new, uncommitted folder of files: the number in the title bar, on the details card and in the right
   panel's Changes is the same.
2. `Ctrl+K`, then hold `Down`: the rows are of full height and the list follows the selection. Type `tog`: only actions and threads
   with "tog" in a word, or its letters close together, are listed.
3. Rest the pointer on the model's name below the message box until its tooltip shows, then click: the tooltip goes and stays
   away while the menu is open. The same with the permissions, the sidebar's filter and Settings.
4. Threads started from t3code show your own first line as their title, not `<t3_code_instructions>`.
5. Open the thread with the failed subagent. If its record has a reason, the card shows it in red; one that failed before this version
   without a stored reason says "It ended without an answer."
6. Double-click a thread's title in the title bar: the text stays on the line of the text beside it.
7. **Settings**, both themes: a switch that is off is easy to see. **Settings ▸ Sandbox** shows **Off** as chosen.
8. `Ctrl+P`: the highlight goes across the whole list, and a click to the right of a name opens the file.
9. Paste a very long text into the message box in the dark theme: no black strip beside the scrollbar.
10. `Ctrl+F` in a thread: the conversation moves down and the first message is not covered. `Esc` moves it back.

### Visual check (Sonnet 5.6)

28 expected, 2 unexpected. Positions are in pixels of the `.actual.png`.

- `athena-agents-t3-dark`: expected — only the two off switches (x≈1710 and 5400, y≈1060 and 370) changed; grey track clearly visible.
- `athena-agents-t3-light`: expected — the same two off switches, clearly visible on the card.
- `athena-skills-t3-dark`: expected — only the off switch of `~\.codex\skills` (x≈1710, y≈1195); visible.
- `athena-skills-t3-light`: expected — the same switch; visible.
- `composer-t3-dark`: expected — no black strip beside the long message's scrollbar (x≈4360).
- `file-finder-t3-dark`: expected — the highlight fills the row (both `ma` and the unfiltered list).
- `file-finder-t3-light`: expected — the same.
- `palette-t3-dark`: expected — rows of full height, matches for `tog` only; the last project row is cut by the list's lower edge, as a scrolling list does.
- `palette-t3-light`: expected — the same.
- `panel-diff-divider-t3-dark`: expected — only the scrollbar's track is gone.
- `panel-diff-divider-t3-light`: expected — the same.
- `panel-diff-t3-dark`: expected — only the scrollbar strip at the right edge.
- `panel-diff-t3-light`: expected — the same.
- `panel-files-t3-dark`: expected — only letters under the source view's scrollbar (x≈1570, y≈415 and 700) now show.
- `panel-files-t3-light`: expected — the same.
- `settings-import-t3-dark`: expected — only the off switch "Show threads as tabs" behind each dialog; visible under the scrim.
- `settings-import-t3-light`: expected — the same.
- `settings-t3-dark`: expected — off switches visible; Sandbox shows **Off** chosen.
- `settings-t3-light`: expected — the same.
- `thread-background-told-t3-dark`: expected — "The model is overloaded" in red under the failed card, aligned with its title; what follows moves down.
- `thread-background-told-t3-light`: expected — the same.
- `thread-details-t3-dark`: expected — only the new column: the tooltip's "Not counted: ..." note wraps cleanly under the table.
- `thread-details-t3-light`: expected — the same.
- `thread-find-t3-dark`: unexpected — the first message's bubble (x≈1620–2375, y≈240–330), which holds the current match "1 of 6", is still cut flat along its top, 10 logical px or so under the bar; it has no top padding or rounded corners, so it still looks covered. The text itself is whole. The story's list is scrolled down (the thumb is not at the top), so the current match is not brought wholly into view. All three states.
- `thread-find-t3-light`: unexpected — the same.
- `thread-header-t3-dark`: expected — "Folder missing" in the rename field is on the line of "docs /".
- `thread-header-t3-light`: expected — the same.
- `thread-navigator-t3-dark`: expected — `rust` has its padding left of it in both code blocks.
- `tokens-swatches-dark`: expected — `switch_track` added, the swatches after it move on.
- `tokens-swatches-light`: expected — the same.

Seen outside CP12.6's scope:
- CP12.11: Settings ▸ Archived threads says "18 message(s)" and "4 message(s)" (`settings`).
- CP12.11: the Files header reads "224 bytes - 12 lines" ("·" elsewhere), and the gutter shows a line 13 past the last line (`panel-files`).
- CP12.11: a scrolled Settings page slides under the close button, which stands on top of rows and headings (`settings`, `athena-agents`, `athena-skills`).

### Review (Opus 5.6)

Read whole: the diff, both new files and the code around them; `/code-review high` run on it (2 findings, both real).

**Found and fixed**
1. **Flaw 31, the visual check's two "unexpected".** Going to a match brought only its line into view, so a bubble cut off by the
   list's edge stayed cut (in some window heights the bubble was wholly above the edge and only its row's gap showed).
   `TimelineScroller::scroll_into_view` now brings the whole message in when it fits. Opening the bar makes the list 60 px
   shorter, and an answer that came before that frame was gone to in the taller list: `ThreadModel::find_placed` looks
   again after the first frame with the bar. Test: `the_message_of_the_current_match_shows_whole` (it fails without either).
   In the pictures the first state is whole now. In the other two the first message is still cut by the top of the list,
   rightly: the thread is read at its end, and the current match is lower down, or there is none. That is an ordinary scrolled
   list, 8 px under the bar.
2. **The navigator's marks answered 60 px from where they are drawn** while the find bar was open: the element that measures the
   timeline had moved below the bar's band. Test: `a_mark_of_the_navigator_answers_where_it_is_drawn_while_the_bar_is_open`.
3. **Settings' search**, after the arrow keys had scrolled its results: another letter typed left the first (chosen) result out of
   view, and clearing the search showed the sections scrolled somewhere. The `@` and `/` list started over in the same
   way; it goes back to its top too (no test of its own).
4. **Titles (focus b).** Words a user wrote under a pasted envelope were left out of the title and of what the title model reads. Only
   what t3code puts there may follow now: nothing, or attached files and its `<runtime_info>`.
5. The rows are no longer measured again when the find bar opens or closes: their padding does not change any more.

**The review's focus**
- *The count.* One function (`review_stats`) counts for the header, the card and the panel, from the repository's top. The test
  covers no commit yet, a subfolder as the thread's folder, ignored files, a file over 1 MB and a clean tree; added: a binary
  file and a repository inside the repository (both listed, no lines). Past 1,000 new files the rest is not counted, and the tooltip says so.
- *Titles.* Kept as typed: a prompt that starts with a tag of its own, a tag never closed, a `<user_request>` alone, an envelope quoted in
  the middle, and one with words under it. An envelope with nothing in it gives no title, and the next prompt gives one.
- *"Close together" (29).* Right for names: `tgl`, `ts`, `newthr`, `setings`-like gaps of a letter or two, a run anywhere, first letters
  of words. A word shortened by three letters in one place is not found (`kbd` for "keyboard").

**The tests against the old code:** run with the fixes of 1, 5, 25, 28, 29, the question panel and the review's own undone: all fail.
For 28 that is the comparison's rule; the label itself has been right since CP8.5.

**The two deviations are right.** 4: a click's effect is not known at the button, and base-ui closes on a press too; a key is needed for
menus opened from the keyboard. 24: a stronger track reaches the 3:1 a border was to give, and Kit's switch takes no border; a disabled
control is exempt from the 3:1 (WCAG 1.4.11).

**The stricter comparison** gave the same 30 differences in the implementer's run and in this one, and none on the accepted pictures
in a further full run. It has been run on one machine only.

**Rules:** no schema change and nothing stored anew (`titles.rs` only reads); the git reads stay off the async workers; past messages are
not touched; names check ok. Baselines: the 30 were accepted (28 on the visual check's word; the two of `thread-find`, changed again,
looked at in both themes).

**Left**
- `git_review::review_list` is called by its own tests only. Removing it is a clean-up of its own.
- A prompt taller than the window, gone to while part of it shows, is brought in by its line only, so its top edge can be cut there.
- For CP12.8: "Scroll to end" lies over the last line of text (`thread-find`, first state).
- Titles: an `<external_...>` block that t3code may put before its instructions is not unwrapped; it does not belong to flaw 5's case.

Tests: build ok; `athena_core` 465, `athena_runtime` 296 and turns 353, `athena_tools` 538, `athena_llm` 464, `athena_memory` 102, `athena_prompts` 37,
`athena_store` 39, `athena-acp` 94 and 68, `athena_agent` 13, `athena` 1,314 (6 ignored); `scripts/native/check.ps1` all ok.
