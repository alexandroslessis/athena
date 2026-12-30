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

## CP12.1 — The Subagents tab
Model: Opus 5.6, effort high (subagent)

### What changed

1. **State left the row.** `thread/delegations.rs` (new): `Subagents`, the thread's own list of its `delegate_task` calls and what each
   child did, found by call and task (`ChildId`). The events, the loaded rows and the new `Core::delegations` fill it (every such call of the
   thread with its result, so the list also has those of pages that are not loaded). The call's card keeps a small copy of what its lines
   say. Only the subagent on screen has rows; its steps go out as `ThreadEvent::SubagentSteps`, which draws its timeline and nothing else.
2. **The tab** (`panel/subagents.rs`, new; `panel/mod.rs`): third in the strip once the thread has had a subagent, blue dot while one runs, amber
   while one waits. The list, newest call first: icon with its dot, title, state and time, model, start of the answer or why it failed, how long ago; Stop
   under the pointer; the counts at the bottom. A click shows one, the arrow returns. Each thread remembers which it showed.
3. **One subagent:** t3code's header (back, icon, title, state and time, Stop); its task folded in a bubble, with the context; model and effort; the
   timeline at the panel's full height (`thread/subagent_view.rs`), following its end. Under it, until CP12.2: "Waiting for you" (goes to the request above the
   message box), the line of a request that is tried again, messages on their way, and **Message**.
4. **The conversation** has a 24 px line per subagent (`thread/subagent_row.rs`, new). The card's body, its Message and its Stop are gone. The arrow
   in the strip above the composer and the "Background task finished" line open the panel.
5. **Titles.** `delegate_task` takes `title` (three to five words): on the line, the list, the models panel, approvals, the strip and the told line. A
   thread has it from its start or never (`subagents/<session>/titles.txt`), as the schema is in the cached prompt. Without one: the goal's first line.
6. **"Show subagents"** in the palette and in Settings' shortcuts (`subagents.show`, no key). The panel never opens by itself.

Also: `dev_send.rs`, `native-subagents-check.ps1` and `native-wake-check.ps1` read the new state; the element dump keeps an element's text for the tests.
Docs: FEATURES, GAPS (3.29), ARCHITECTURE, PITFALLS, TESTING, native-ui/README, scripts/perf/README, the user guide (threads, panes, shortcuts, getting
started, data), the bundled `athena` skill.

### Tests

- `cargo build --workspace --locked`: ok. `athena` 1,332 passed (6 ignored); `athena_core` 466 (2 ignored); `athena_runtime` 296 and turns 355 (7 ignored); `athena_tools` 539
  (3 ignored); `athena_prompts` 37; `athena_agent` 13; `athena-acp` 94 and 68. After `athena`'s run only comments and docs changed. The other crates did not change and were not run.
- Live, against the mock model: `native-subagents-check`, `native-wake-check`, `native-background-check` and `native-thread-check` all ok. In the first, the subagent open in
  the panel had rows, the two others none; left and opened again, all three were as they had ended.
- **The hot path** (`three_streaming_with_one_open_draw_only_its_timeline`): 40 batches of the two that are not open tell nobody (conversation, panel,
  timeline: 0, 0, 0), ten of the open one tell the timeline alone (0, 0, 10). It counts notifications: the test window draws everything on each frame.
- New: list and detail in each state, at 280 px and at the usual width (layout: `gallery/design.rs`; the pictures in both themes); a thread left and opened again; a
  reload; pages not loaded; a thread from before the logs (story state `old`); titles only in threads started since (`turns.rs`).
- Not run against the old code: these are new parts, not fixes.

### Snapshot differences (not accepted)

`scripts/native/check.ps1`: build, tests, `check-names` and `check-docs` ok; the snapshot step fails on 14 changed and 6 new images. I did not look at
the pictures; for all but the two `thread-subagents` stories I measured where the pixels changed; the reasons below are read from that and the code.

Changed:

- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-background-told-t3-dark.diff.png`, `thread-background-told-t3-dark.actual.png`: the subagents are lines, without the card's model, effort and chevron
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-background-told-t3-light.diff.png`, `thread-background-told-t3-light.actual.png`: the subagents are lines, without the card's model, effort and chevron
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-retry-t3-dark.diff.png`, `thread-retry-t3-dark.actual.png`: the subagent that waits (last state): a line with its retry words
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-retry-t3-light.diff.png`, `thread-retry-t3-light.actual.png`: the subagent that waits (last state): a line with its retry words
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-subagents-t3-dark.diff.png`, `thread-subagents-t3-dark.actual.png`: rewritten: lines, in three states (live, ended, hover) and a smaller cell; the state with the message field is in `panel-subagent` now
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-subagents-t3-light.diff.png`, `thread-subagents-t3-light.actual.png`: rewritten: lines, in three states (live, ended, hover) and a smaller cell; the state with the message field is in `panel-subagent` now
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-subagents-waiting-t3-dark.diff.png`, `thread-subagents-waiting-t3-dark.actual.png`: a line that says "Waiting for you", a smaller cell
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-subagents-waiting-t3-light.diff.png`, `thread-subagents-waiting-t3-light.actual.png`: a line that says "Waiting for you", a smaller cell
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-tools-agent-t3-dark.diff.png`, `thread-tools-agent-t3-dark.actual.png`: the first state only: its subagents are lines
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-tools-agent-t3-light.diff.png`, `thread-tools-agent-t3-light.actual.png`: the first state only: its subagents are lines
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-tools-group-t3-dark.diff.png`, `thread-tools-group-t3-dark.actual.png`: one line in the second state: the subagent's
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-tools-group-t3-light.diff.png`, `thread-tools-group-t3-light.actual.png`: one line in the second state: the subagent's
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-tools-long-t3-dark.diff.png`, `thread-tools-long-t3-dark.actual.png`: the subagent's line in the first state; in the third its opened card is a line now, so what follows moves up
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\thread-tools-long-t3-light.diff.png`, `thread-tools-long-t3-light.actual.png`: the subagent's line in the first state; in the third its opened card is a line now, so what follows moves up

New:

- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-subagents-t3-dark.actual.png`: the list: one works, two wait, each way one can end, the pointer on a row
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-subagents-t3-light.actual.png`: the list: one works, two wait, each way one can end, the pointer on a row
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-subagent-t3-dark.actual.png`: one subagent: running, its task unfolded, just started, asking, the message field, done, failed, stopped, from before the logs
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-subagent-t3-light.actual.png`: one subagent: running, its task unfolded, just started, asking, the message field, done, failed, stopped, from before the logs
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-subagents-narrow-t3-dark.actual.png`: both at 280 px, the panel's narrowest
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-subagents-narrow-t3-light.actual.png`: both at 280 px, the panel's narrowest

### For the reviewer

- **The hot path:** `model/subagents.rs` (who is told what) and `TimelinePane` in `panel/subagents.rs`. Please look for a `cx.notify()` on the thread's model that a
  batch can still reach.
- **Nothing lost from the card:** goal, context, model and effort, tools and time, why it failed, the retry line, Message, Stop, copying, the way to its
  request. Moved, as the plan lists the line's parts: the model and effort are in the panel only (the list has the model, the detail both), and
  Stop is in the panel and, for background ones, the strip. The retry line stands on the conversation's line, where the answer comes later.
- **"The thread remembers which it showed"** is kept while the app runs, not over a restart. The plan does not say; GAPS 3.29 has it.
- **Show subagents** pressed again closes the panel, as "Show changes" does. It is in the palette only for a thread that has had a subagent.
- **Order:** calls newest first, the tasks of one call in their own order.
- **An older thread and `title`:** where `delegate_task` is behind the deferred tools, `tool_search` may name `title` to a thread whose schema lacks it. A
  title given there is used.
- **Keyboard:** Stop on a list row can have the focus while it is not visible (it shows with the pointer only). The Stop in the subagent's header is always visible.
- **`Stop` in the strip** did nothing for a background subagent the interface took for ended; it now asks the core in that case (`stop_child`).
- **A test that comes and goes:** `sandbox::tests::msys_programs_do_not_start_at_low` (`athena_tools`) failed twice earlier (a Git Bash program did start at Low integrity)
  and passed in the last full run. This checkpoint does not touch the sandbox; the cause was not looked into.

**Found on the way, for later checkpoints**
- CP12.2: `subagent_view::foot` and its field are stand-ins for the composer; "Waiting for you" there leads to the drawer above the message box.
- CP12.2 (window 1's last): the changelog has no entry for this checkpoint or CP12.6 yet.

### Checklist for the user

1. Ask for two or three subagents ("use three subagents to look at ..."). Each is one line in the conversation: icon, title, tools and time. The right panel
   does not open by itself.
2. Click a line: the right panel opens on **Subagents** and shows that one working live. Scroll up in it: it stays there. Click the task at the top: all of it unfolds.
3. The arrow at the top: the list, newest first, with counts at the bottom. The tab has a blue dot while one runs.
4. Rest the pointer on a running row and click the red square: that one stops, the others go on. **Message** under an open one sends it a word.
5. Let one ask for approval (Manual mode): its line says **Waiting for you**, the dot is amber; open it and click **Waiting for you** at the bottom: the
   request shows above the message box.
6. Switch to another thread and back: the panel shows the same subagent. A thread that never had one has no Subagents tab.
7. `Ctrl+K`, "show sub": **Show subagents** opens the tab; again closes it.
8. Open an old thread with subagents: their lines and the tab are there, and each can be read.
9. Drag the panel to its narrowest, in both themes: nothing is cut in the middle or overlaps.

### Visual check (Sonnet 5.6)

Changed:
- `thread-background-told-t3-dark`: expected — the two subagents are lines (no model or chevron); what follows moves up, the rest is unchanged.
- `thread-background-told-t3-light`: expected — same as dark.
- `thread-retry-t3-dark`: expected — last state only: two lines, the retry words in amber, ending in an ellipsis before "0.0s".
- `thread-retry-t3-light`: expected — same as dark.
- `thread-subagents-t3-dark`: expected — lines in live, ended and hover states; titles, times, ticks and rings on one right edge.
- `thread-subagents-t3-light`: expected — same as dark.
- `thread-subagents-waiting-t3-dark`: expected — "Waiting for you" after two titles, amber dots at the right edge.
- `thread-subagents-waiting-t3-light`: expected — same as dark.
- `thread-tools-agent-t3-dark`: expected — first state: one line with preview, "1 tool · 1.5s" and tick.
- `thread-tools-agent-t3-light`: expected — same as dark.
- `thread-tools-group-t3-dark`: expected — second state: only the subagent's row differs.
- `thread-tools-group-t3-light`: expected — same as dark.
- `thread-tools-long-t3-dark`: expected — the subagent's line in states 1 and 3, long title and preview both end in an ellipsis; state 3 moves up.
- `thread-tools-long-t3-light`: expected — same as dark.

New:
- `panel-subagents-t3-dark`: expected — header, rows, dots, hover Stop and bottom counts are aligned as in t3code (the circle's border also crosses each status dot, very faintly; see light).
- `panel-subagents-t3-light`: unexpected — left of every row (all four states): the icon circle's border is drawn over the status dot, a pale diagonal stripe across it. The same in the detail header and in the narrow images.
- `panel-subagent-t3-dark`: unexpected — second state (task unfolded): the bubble collapses to a narrow column about 170 px wide at the right edge, one to three words per line, the rest of the 560 px panel empty, the text running past the bottom; folded bubbles are wide. Also the status-dot stripe.
- `panel-subagent-t3-light`: unexpected — same narrow unfolded task bubble (second state); the status-dot stripe is clearly visible in every header.
- `panel-subagents-narrow-t3-dark`: unexpected — fifth state (280 px), bottom: the message field's placeholder is cut mid-word ("It reads this after its ne:"), no ellipsis.
- `panel-subagents-narrow-t3-light`: unexpected — same cut placeholder; status-dot stripe.

Notes (not counted):
- At 280 px the detail header leaves the title about 7 to 11 characters ("Run the p...") beside "Waiting for you · 44s".
- CP12.2: the "Message" button and field at the pane's bottom are the known stand-ins; the composer replaces them (check the cut placeholder there too).
- CP12.8: a subagent from before the logs lists raw tool names (`search_files`, `read_file`, `terminal`), ninth state of `panel-subagent`.
- CP12.7 (flaws 32, 33): the hover fill on a conversation line is barely visible in dark.

### Review (Opus 5.6)

Read whole: the diff, the four new files and the code around them; `/code-review high` run on it (5 findings, all real, one of them the visual check's).

**Found and fixed: how it looks**
1. **The stripe over the status dot.** GPUI draws an element's border over what is inside it. The dot stands beside the circle now, not in it.
2. **The unfolded task was a narrow column.** Selectable text asks for no width of its own, so the bubble was as wide as its word "Task". Unfolded it has
   the 85 % that a long message gets.
3. **The field's hint was cut at 280 px.** It reads "Read at its next step" now, and the field no longer has its room left and right twice.
4. **Stop on a row was invisible with the keyboard on it.** It shows then, in place of the state and time. Enter stops the subagent and does not open its
   row. New story state: `panel-subagents`, `keyboard`.

**Found and fixed: which subagents there are**

5. **Retry on a message** left the subagents of the dropped turns in the tab until the thread was opened again.
6. **A subagent could run for good.** When the end of its turn went by unseen and its call had no result, it kept its ring, its time and a Stop that did nothing. In an
   idle thread none runs now but those in the background; its log is read again and says how it ended.
7. **A thread opened in the middle of a turn** has no start time for that turn. The call's stored time is that of its message, seconds before the call started, so the
   subagent could be listed twice. And subagents that had been cut could stay in the list while such a turn ran.

Tests for 2 to 6 and for the first half of 7; each was seen to fail with its fix undone. 1 is held by the pictures. The second half of 7 has no test of its own.

**The review's focus**
- *The hot path.* A batch of one that is not open adds to its log and tells nobody. The open one's goes to its own rows and draws the timeline's view alone.
  One batch can still reach `cx.notify()` on the thread's model: that of a subagent that waits for the user, whose edit the drawer may be waiting for. It was so before. Logs are
  read in the background, and the once-a-second count runs only while the tab is on screen and one runs.
- *Nothing lost from the card.* Goal and context (the task), model, effort and tools (under it), state and time, `Subtask::why()` (line, list, last row), the retry line,
  Message, Stop, copying, "Waiting for you". On the line that last one opens the panel, as the plan says; the way to the request is there.
- *An older thread and `title` (rule 6).* The doubt does not hold: `tool_search` and the list of loaded tools both take the schema from `DelegatingTools`, which leaves `title`
  out for a thread without `titles.txt`.
- *`msys_programs_do_not_start_at_low`:* this checkpoint has no part in it; in `athena_tools` it touches the asker's name and the models panel's tasks only. The cause is
  in the test: the same binary fails when no other MSYS (Git Bash) program runs on the machine (5 of 5) and passes when one does (3 of 3). Started first,
  an MSYS program does start at Low. The test should keep one running while it looks; not changed here, as it belongs to no part of this phase.

**Rules:** no schema change (`Core::delegations` only reads); the views reach the core through `Backend`; new modules name their t3code source; names check ok.
Baselines: the 14 changed ones on the visual check's word, the 6 new ones after looking at the changed parts in both themes.

**Left**
- At 280 px the header's title is 7 to 11 letters beside "Waiting for you · 44s". The state matters more there; the whole title is in the tooltip.
- After the keyboard's Stop, the focus is on nothing once the subagent has ended, as with the Stop in the header.

**Tests:** build ok; `athena` 1,337 (6 ignored), `athena_core` 466, `athena_runtime` 296 and turns 355, `athena_llm` 464, 2 and 5, `athena_memory` 102, `athena_prompts` 37,
`athena_store` 39, `athena_agent` 13, `athena-acp` 94 and 68; `scripts/native/check.ps1` all ok. `athena_tools` 539, with another MSYS program running (see above). Two
earlier runs, with other work on the machine, lost other tests: `background_process_lifecycle` and `stdin_submit_and_kill` once (Git Bash
printed "could not find /tmp"), `a_powershell_timeout_kills_the_process_tree_and_removes_the_script` once. They passed alone and in the last full run.
Accepting the baselines also rewrote `composer-t3-light`, one colour step off in the scrollbar's strip since CP12.6; it was put back.

## CP12.2 — The composer in the pane, and approvals in both places
Model: Opus 5.6, effort high (subagent)

### What changed

1. **The composer** (`thread/composer/child.rs`, `thread/composer/model/child.rs`, new): the thread's own view and model for a new target,
   `Target::Subagent`. A growing field, the round Send, the red Stop while it is empty, the model and effort beside it as text. No attachments, `/`, `@` or mode.
   Enter sends, Shift+Enter breaks the line. `panel/subagents.rs` keeps a draft for each subagent.
2. **A message** goes in at the next step, as before. It shows as a bubble at the right, "Steer · read at its next step" (faint), then "Steer" where it was read.
3. **None is lost at the end** (runtime): `Subagents::go_on` decides under one lock whether a child ends or goes on, so a message is taken and read, or refused. One that comes
   during the last step makes the child go on, inside the call when the call waits. The child is told that its earlier reply was not handed in; the last one is.
4. **Requests in both places:** the pane draws the subagent's own requests, the same `Request` with the same prompt id, with the thread's panel (`composer/panel.rs`). The core takes
   the first answer; `Settled` closes the other. The pane never puts a request first in the line, so the five minutes are counted as before.
5. **Decline and redirect:** `Core::redirect_subagent` queues the message and, only when it was taken, declines the child's requests that the message names: those on screen for at least
   half a second. The field says "Send a message to decline and redirect".
6. **The bar** of one that has ended: model, effort, "Completed in 27s", "Failed after ...", "Stopped after ...". A text written and not sent when it ended stays over it, with Copy and Discard.

Gone with it: the stand-in field and **Message** button, "Waiting for you" at the pane's bottom, `ThreadEvent::ShowAsk`.
Docs: FEATURES, GAPS (3.29), ARCHITECTURE, PITFALLS, TESTING, native-ui/README, the user guide (threads, modes). No changelog entry: the window's review writes it.

### Tests

- `cargo build --workspace --locked`: ok. `athena` 1,349 passed (6 ignored); `athena_core` 469 (2 ignored); `athena_runtime` 298 and turns 359 (7 ignored); `athena_tools` 539 (3 ignored);
  `athena_agent` 13; `athena-acp` 94 and 68. The other crates did not change and were not run.
- Live, against the mock model: `native-subagents-check` (its message goes through the new composer's model) and `native-wake-check`, both ok.
- At 280 px, in a window 600 px high and in the lowest (480 px), a layout test holds the hints, the button, the footer and the edges of what waits; in the lowest what waits scrolls, and only its sides are checked.

New: `turns.rs` and `subagents.rs` (a message during the last step, joined and in the background; read or refused, never lost; a stopped one does not go on; an answer is kept when the step
after it fails), `questions.rs` and `delegation.rs` (two answers at the same moment; a decline closes one child's requests only; the redirect), `thread/tests/subagents/writing.rs`
(the pane), `composer/wiring_tests/in_pane.rs` (both composers in the app: an answer in each place, two at once, keys and focus). Not run against the old code.

### Snapshot differences (not accepted)

`scripts/native/check.ps1`: build, tests, `check-names` and `check-docs` ok; the snapshot step fails on these 4 changed images, wider as they have more states. No new files. I did not look at the pictures.

- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-subagent-t3-dark.diff.png`, `panel-subagent-t3-dark.actual.png`: the pane's bottom in every state: the composer, or the bar; the model and effort moved there from under the task. New states: `redirect` (a text written while a command waits), `question`, `edit` (its diff, four choices), `unsent`; `message` has a read "Steer" and one on its way
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-subagent-t3-light.diff.png`, `panel-subagent-t3-light.actual.png`: the pane's bottom in every state: the composer, or the bar; the model and effort moved there from under the task. New states: `redirect` (a text written while a command waits), `question`, `edit` (its diff, four choices), `unsent`; `message` has a read "Steer" and one on its way
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-subagents-narrow-t3-dark.diff.png`, `panel-subagents-narrow-t3-dark.actual.png`: the same at 280 px. New states: `question`, `edit`, `unsent`
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-subagents-narrow-t3-light.diff.png`, `panel-subagents-narrow-t3-light.actual.png`: the same at 280 px. New states: `question`, `edit`, `unsent`

### For the reviewer

- **An answer never reaches the wrong child:** `ThreadModel::child_requests` finds them by the core's id of the subagent, `Questions::decline` checks it again. Tests: `what_waits_in_the_pane_is_the_subagents_own`,
  `a_decline_closes_the_requests_of_its_own_subagent_only`.
- **Step 3's race:** `Subagents::go_on`, `end` and `TurnState::next_message`, and the loop in `run_child` (`delegate.rs`).
- **Choices the plan does not settle, please confirm:**
  - A message declines *all* of that subagent's requests on screen, not only the first. One that appeared less than half a second before is not declined.
  - A follow-up that fails keeps the earlier answer, with the status failed. A request that fails for good while a message waits goes on with the message.
  - "Waiting for you" at the pane's bottom and its jump are gone, as the request is there. `bring_ask` still reaches the core, but no click uses it now (`seed_asks` and tests do): keep it or take it out.
  - Stop is there twice while the field is empty: the header's (also there when text is written) and the composer's.
  - The bar has two lines at every width; t3code puts the status on the first from 560 px.
  - A subagent the core has not started yet shows the bar with "Starting…".
  - When the composer goes while it has the keyboard, the keyboard stays in the panel; it does not go to the thread's message box.
  - In the pane the approval's buttons have no key names (they do not fit at 280 px); the keys work, the tooltips name them.
- **Found by the new tests and fixed:** Enter still sent a message to a subagent that was being stopped.
- **Drafts** are kept while the app runs, not over a restart (GAPS 3.29).
- **The test rig** `beside_sized` draws one view in two windows, which must be of one height; otherwise it asks for frames for ever. In the app a view is in one window.

### Checklist for the user

1. Open a running subagent in the right panel: at its bottom is a message box with its model and effort, and a red Stop while it is empty.
2. Write something: Stop becomes Send. `Shift+Enter` breaks the line, `Enter` sends. It shows as "Steer · read at its next step", then as "Steer".
3. Write half a message, open another subagent, come back: it is still there.
4. Send one just as it finishes: it goes on with it.
5. In Manual, let one ask for approval: the request is above the thread's message box and above the subagent's. Answer in either: both close.
6. While it asks, send a message in the panel: the request is declined and the subagent does what you wrote.
7. Let it finish: the box becomes a bar, "Completed in 27s".
8. Drag the panel to its narrowest, in both themes: nothing is cut or overlaps.

### Visual check (Sonnet 5.6)

The 4 changed stories: 0 expected, 4 unexpected (one cause). The window's other screens, from the baselines: 44 expected. Positions are in pixels of the image, from the left edge of the state's message box.

One cause: the hint of the pane's message box does not stand where the typed text does. It is drawn at the top left of the 16 px margin (`crates/native/src/thread/composer/child.rs`), while the input has its own padding inside that margin. The hint starts 33 px in; typed text starts 53 px in and 16 px lower (10 and 8 logical), so the words and the caret jump on the first letter. The thread's message box has both at the same place.

- `panel-subagent-t3-dark`: unexpected — every state with a message box: the hint at (33, y≈839), the typed text of `redirect` at (53, y≈855). Everything else as described: composer, bar, approvals and question above the box, "Steer" bubbles, `unsent`.
- `panel-subagent-t3-light`: unexpected — the same hint offset.
- `panel-subagents-narrow-t3-dark`: unexpected — the same hint offset at 280 px (states 3, 4, 5 and 8); the hint also wraps at a wider width than typed text would. Nothing overlaps; buttons, footer and bar fit.
- `panel-subagents-narrow-t3-light`: unexpected — the same.

Window end:
- `panel-subagents-t3-dark`: expected
- `panel-subagents-t3-light`: expected
- `thread-subagents-t3-dark`: expected
- `thread-subagents-t3-light`: expected
- `thread-subagents-waiting-t3-dark`: expected
- `thread-subagents-waiting-t3-light`: expected
- `composer-subagent-asks-t3-dark`: expected — the card above the thread's box tucks under it as the pane's does.
- `composer-subagent-asks-t3-light`: expected
- `composer-t3-dark`: expected
- `composer-t3-light`: expected
- `file-finder-t3-dark`: expected
- `file-finder-t3-light`: expected
- `palette-t3-dark`: expected
- `palette-t3-light`: expected
- `thread-find-t3-dark`: expected — "Scroll to end" over the last line, as the CP12.6 review noted for CP12.8.
- `thread-find-t3-light`: expected — the same.
- `thread-header-t3-dark`: expected
- `thread-header-t3-light`: expected
- `settings-t3-dark`: expected
- `settings-t3-light`: expected
- `settings-import-t3-dark`: expected
- `settings-import-t3-light`: expected
- `athena-agents-t3-dark`: expected
- `athena-agents-t3-light`: expected
- `athena-skills-t3-dark`: expected
- `athena-skills-t3-light`: expected
- `panel-files-t3-dark`: expected
- `panel-files-t3-light`: expected
- `thread-background-told-t3-dark`: expected
- `thread-background-told-t3-light`: expected
- `thread-retry-t3-dark`: expected
- `thread-retry-t3-light`: expected
- `thread-tools-agent-t3-dark`: expected
- `thread-tools-agent-t3-light`: expected
- `thread-tools-group-t3-dark`: expected
- `thread-tools-group-t3-light`: expected
- `thread-tools-long-t3-dark`: expected
- `thread-tools-long-t3-light`: expected
- `thread-details-t3-dark`: expected — see CP12.8 below.
- `thread-details-t3-light`: expected — the same.
- `thread-navigator-t3-dark`: expected
- `thread-navigator-t3-light`: expected
- `tokens-swatches-dark`: expected
- `tokens-swatches-light`: expected

Seen outside window 1's scope, or left to a later checkpoint:
- CP12.7 (contrast check): "Steer · read at its next step" in the light theme is about 2.3:1 on the panel (`#aaaab0`): muted text at 60 % (`panel-subagent`, state `message`). Faint on purpose, but below 4.5:1.
- CP12.8: at 280 px a failed command's row cuts both its parts, "$ cargo test…" and "Stopped before…", with a gap between them (`panel-subagents-narrow`).
- CP12.8: the details card cuts "Changes Unco…" when the counts are large ("+12,345 -6,789", `thread-details`, second column).
- CP12.9: at 280 px a line of a change that waits for approval is cut ("&m…") with no way to read the rest there (`panel-subagents-narrow`, `edit`).
- CP12.9: the pane writes the model in medium weight and full colour without a sign (as t3code does); the thread's message box writes it muted with one.

### Review (Opus 5.6)

Read whole: the diff, the four new files and the code around them; `/code-review high` run on it (7 findings, all real, one of them the visual check's).

**Found and fixed**
1. **The hint of the pane's message box** (the visual check's four "unexpected") starts inside Kit's own padding now, 10 px in and 8 px down, and breaks its lines where typed
   text does. Test: `the_hint_is_where_the_text_goes`, at 280 and 560 px.
2. **A double click on Send stopped the subagent:** Stop comes where Send was. It does nothing in the first half second after a message was taken.
3. **After a click on Send the keyboard was nowhere**, and what was typed next was lost. It goes back to the input.
4. **After a click on the composer's Stop** the keyboard was on a button that is gone once the subagent ends. It goes to the panel, as from the input; also on the way back to the list.
5. **A message that was sent came back as a draft** when the user left the subagent or the thread before the core had taken it, or as "Not sent" once the subagent had ended.
6. **A background subagent's answer was lost** when it failed on a message that came after it: the agent was told the error only. It is told both.
7. **A subagent stopped on such a message** handed in its last words, often none, in place of the answer it had given. The answer comes first now, then what it had begun to say.
8. **The turn's Stop dropped a message on its way without a word**, as the call's run is dropped before its end. The timeline says "It ended before it read this message", as for a subagent stopped by itself.

Each has a test that was seen to fail with its fix undone (4: for the end of the subagent, not for the way back to the list).

**The review's focus**
- *(a) An answer never reaches the wrong child.* The pane takes its requests by the core's id of the subagent (`child_requests`), not by call and place. An answer goes by its prompt id,
  and a click only answers the request it was drawn for (`takes`). Two answers at once: `Questions::take` removes the request under its lock, so one counts; the other finds nothing, which is no
  error. A decline checks thread and subagent again under that lock (`Questions::decline`), whatever ids it is given.
- *(b) Step 3's race.* `steer` and `go_on` hold the same lock: a message is there when the child looks, and it goes on, or the child is marked as ending and the message is refused, with
  the text kept in the box. `go_on` takes it out, so none is read twice; one that came earlier is taken by `DeliverSteer` in the same way. The same code runs joined and in the background, with a turn test for each.
- *At Stop.* The child's Stop: no message is taken after it, and one that waited is noted as unread (8 for the turn's). Its requests are dropped, so a late answer finds nothing.
- *At a thread switch.* Requests are the core's and come back with the thread; a message on its way is delivered (5). Its faint bubble does not come back until the subagent has read it (GAPS 3.29).

**The new tests against the old behaviour** (its parts undone one by one, as the old code has not the calls they use): the turn tests, the core's decline and all of `in_pane.rs` fail, and in `writing.rs` those of
the requests, the decline, the drafts and the unsent text. Two did not, and were made stricter:
`a_message_is_read_or_refused_never_lost`, whose two threads hardly met, starts them together now (not run against the old code again; the two `last_step` turn tests hold the same and do fail), and
`a_request_takes_the_keyboard_only_from_its_own_composer` has the case of a keyboard that is nowhere, seen to fail. `of_two_answers_at_the_same_moment_one_counts` holds what the core did before.

**The choices**
- *A message declines all requests on screen, but those shown for less than half a second:* right. It is t3code's rule, and the half second is the one that clicks and keys have.
- *"Waiting for you" gone from the pane's bottom:* right, the request is there. `bring_ask` stays: only tests call it now, and CP12.4's line is to lead to a request. Its comment says so.
- *Stop in the header and in the empty composer:* right. The plan asks for the second, and with text in the box the first is the only one.
- *No key names on the pane's buttons:* right, they do not fit 280 px; the tooltips have them.
- *A follow-up that fails keeps the earlier answer, as failed:* right, and now true in the background too (6).
- The bar's two lines, "Starting…" and the keyboard staying in the panel: right.
- *The window 480 px high:* what waits scrolls and the message box stays whole; good enough for the lowest window the app allows.

**Rules:** no schema change; `redirect_subagent` runs off the interface's thread and takes locks only; past messages are not touched (`turns.rs` compares the requests); the views reach the core through `Backend`; the new modules
name their t3code source; names check ok.

**Baselines:** the 4 of `panel-subagent-t3` and `panel-subagents-narrow-t3` accepted, looked at after the fix: the hint stands where the text of `redirect` does, in both themes and widths. No other image differs.

**Left**
- The thread's own message box has 2 and 3 as well (a double click on Send can press Stop; the keyboard after a click on Send), from reading the code. It is older than this phase: for CP12.9.
- What the visual check listed for CP12.7 to CP12.9.
- `a_message_with_two_skills_shows_the_same_when_sent_retried_and_reopened_on_a_real_core` ran into its limit of 240 s once, in the first of two full runs; it passed in the second and in three runs of the
  `real_tests`. It writes to no subagent, and none of its own waits (60 s each) gave up, so it hung elsewhere, as that file's comment on `DEADLINE` tells of. The cause was not found.

**Run on the result:** workspace build; all tests of the core, tools, memory, store, prompts, llm, agent, runtime (298, and 362 turn tests) and ACP (94 and 68) crates; `native-subagents-check` and
`native-wake-check` ok; `scripts/native/check.ps1` all ok (1354 tests, snapshots, names, docs). After it only the keyboard test above changed: the 73 `subagents` tests and the 4 of `a11y_tests` were run again.

## Window 1 (v0.5.13): checklist for the user

CP12.6, CP12.1 and CP12.2 together, in the real app with a real model. It replaces the three lists above.

Subagents:

1. Start a **new** thread and ask for work in parts: "use three subagents to look at ...". Accept the panel of models. Each subagent is one line with a short title. The right panel does not open by itself.
2. Click a line. The right panel opens on **Subagents** and shows that one live. Scroll up in it: it stays there. Click the task at the top: all of it unfolds.
3. The arrow at the top leads to the list, newest first, with counts at the bottom. The tab has a blue dot while one runs. **Stop** on a row ends that one only.
4. In a running one, write in the message box at the bottom. The hint is where your text starts. Stop becomes Send; `Shift+Enter` breaks the line, `Enter` sends. It shows as "Steer · read at its next step", then as "Steer",
   and the subagent acts on it.
5. Send one by a click, or a double click, and go on typing: the text goes into the box, and the subagent is not stopped.
6. Write half a message, open another subagent or thread, come back: it is still there. Send one and leave at once: the box is empty when you come back.
7. Send a message just as a subagent is finishing its answer: it goes on with it, and the agent gets the answer to that too.
8. In **Manual**, let a subagent ask for approval: its line says **Waiting for you**, the dot is amber, and the request is above the thread's message box and above its own. Answer in one: both close.
   Let two ask at once: each answer reaches the right one.
9. While one asks, send it a message instead ("don't run that, list the folder"): the request is declined, and it does what you wrote.
10. Let one finish: its message box becomes a bar, "Completed in 27s". Stop one: "Stopped after ...". One that fails says why on its line and in the panel.
11. Ask for a subagent **in the background**, and write to it after the agent's turn is over. When it ends, the agent is told its last answer, once.
12. Go to another thread and back: the panel shows the same subagent. `Ctrl+K`, "show sub": **Show subagents** opens the tab, and again closes it. An old thread with subagents still shows them.
13. Drag the panel to its narrowest, in both themes, with a subagent that runs and one that asks: nothing is cut in the middle or overlaps.

The flaws found:

14. In a project with a new, uncommitted folder of files: title bar, details card and the panel's Changes show the same number.
15. `Ctrl+K`, hold `Down`: rows of full height, and the list follows. Type `tog`: only what has those letters in a word or close together.
16. Rest the pointer on the model's name under the message box until its tooltip shows, then click: the tooltip goes and stays away while the menu is open.
17. Threads started from t3code have your own first line as their title.
18. Double-click a thread's title in the title bar: the text stays on its line.
19. **Settings**, both themes: a switch that is off is easy to see. **Settings ▸ Sandbox** shows **Off**, or what you picked.
20. `Ctrl+P`: the highlight goes across the whole list, and a click to the right of a name opens the file.
21. A very long text in the message box, dark theme: no black strip beside the scrollbar.
22. `Ctrl+F` in a thread: the conversation moves down, and the first message is not covered. `Esc` moves it back.

## CP12.3 — A subagent that has ended continues
Model: Opus 5.6, effort high (subagent)

### What changed

1. **Kept** (`crates/runtime/src/kept_child.rs`, new): beside a child's log, `<call>.<task>.chat.json` has its conversation, whole: messages, system prompt as sent, provider, model, effort, agent,
   folder, taint. Written after each step; never a key. It goes with the thread and with its call, and is copied to a branch. `<call>.<task>.again.json` marks one that went on.
2. **Continue** (`crates/runtime/src/again.rs`, new; `Core::message_subagent`): a message is *steered* (it runs), *started* or *refused* with the reason. Started: rebuilt from the file and run as a
   background child, with the thread's mode of now and a new step budget. Old prompt and messages go out unchanged.
3. **The log goes on:** `Change::Again` opens it again and counts the run; `Step::Said` says whether the message started it. Lines and list show the newest run.
4. **The main agent is told** through `background.rs`. Each run is a job (`<id>`, `<id>-r2`, ...); the note says that the user wrote to it, and what.
5. **Exactly once:** the child's file lock (across processes), a place, the checks, the run's number saved, the job noted as running, the run, its result stored, lock and place given back, the end told.
6. **The pane:** the composer stays after the end, with its text and the keyboard. Send alone, off while it is empty. The message stands in the timeline like any message, without "Steer".
   A refusal is in red over the message box, in place of a toast, until the text changes; the text stays. The bar is left for one that cannot go on, and says why.
7. **A thread opened again** asks `subagents_gone_on` and reads those logs: the store has how the first run ended, and is not rewritten.

Two bugs found on the way:

- **Older than this checkpoint: a child's compaction overwrote its thread's messages and prompt in `sessions.db`.** Fixed in `session.rs`, with a test. It is a data loss in released versions, for the changelog.
- In this checkpoint's own code, found by the live check: a server that gives every answer the same id had its second run told as "It ended without an answer." (`Before` in `delegate.rs`, with a test.)

Docs: FEATURES, GAPS (3.29), ARCHITECTURE, PITFALLS, TESTING, `scripts/perf/README.md`, the user guide (threads, data), the bundled `athena` skill. No changelog entry: the window's review writes it.

### Tests

- `cargo build --workspace --locked`: ok. `athena` 1,362 passed (6 ignored); `athena_runtime` 302 and turns 376 (7 ignored); `athena_core` 471 (2 ignored); `athena-acp` 94 and 68; `athena_agent` 14; the
  memory, store, prompts and llm crates ok.
- `athena_tools`: 539 passed (3 ignored). In an earlier run `sandbox::tests::msys_programs_do_not_start_at_low` failed, which the notes of phases 10 and 11 list as red on this machine at times.
- Live, against the mock model: `native-again-check` (new), `native-subagents-check` and `native-wake-check`, all ok.
- `questions::tests::of_two_answers_at_the_same_moment_one_counts` (CP12.2) failed once in a full run: the test emptied its list of events before the request's own had come. It waits for that now; 15 runs and a
  full one passed.

New: `crates/runtime/tests/background/again.rs` (13), one in `child_models` (its own provider, the key of now, no key kept), `crates/core/src/wake/tests/again.rs` (2),
`crates/native/src/thread/tests/subagents/again.rs` (8), unit tests in `kept_child.rs`, `delegate.rs` and `session.rs`. Two counts of side files in `turns.rs` went from 1 to 2.

### Snapshot differences (not accepted)

`scripts/native/check.ps1`: build, tests, `check-names` and `check-docs` ok; the snapshot step fails on these 4 changed images, wider as they have more states. No new files. I did not look at the pictures.

- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-subagent-t3-dark.diff.png`, `panel-subagent-t3-dark.actual.png`: the pane of one that has ended has its composer in place of the bar. New states: `sent` (the message on its way), `again` (it goes on under the message), `refused` (the reason over the card), `earlier` (the bar with its second line); `unsent` is gone
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-subagent-t3-light.diff.png`, `panel-subagent-t3-light.actual.png`: the pane of one that has ended has its composer in place of the bar. New states: `sent` (the message on its way), `again` (it goes on under the message), `refused` (the reason over the card), `earlier` (the bar with its second line); `unsent` is gone
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-subagents-narrow-t3-dark.diff.png`, `panel-subagents-narrow-t3-dark.actual.png`: the same at 280 px. New states: `refused`, `earlier`
- `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\panel-subagents-narrow-t3-light.diff.png`, `panel-subagents-narrow-t3-light.actual.png`: the same at 280 px. New states: `refused`, `earlier`

### For the reviewer

- **Exactly once:** `start_again` and `kept_child::reopen`. A crash after the number is saved and before the job is noted leaves a run that nobody is told of: its log has the message, and it takes the next one.
- **One run at a time:** the lock is a file held open. A message waits up to 5 s for a run that is just ending, on a blocking thread.
- **Taint:** what a child had read counts for it again, and for its parent, before its first request (`add_earlier`).
- **`Before`** tells messages by id, second and role, with a count. Two answers with the same id in the same second are told apart by their order only.
- **The side file has the conversation in plain text**, as `sessions.db` has the thread's, tool output included, and no limit of its own (GAPS 3.29).
- **My choices**, which the plan leaves open: the composer stays after the end; the refusal over the message box; no label over a message that starts a run; the wording of both bars and of the refusals.
- **Limit:** a run that another process makes (the editor agent) shows here when the thread is opened again.
- In the live check the mock says `once=no` after the second run: it counts by the subagent's id, which both runs share. The script checks the number of notes itself.

### Checklist for the user

See "Window 2 (v0.5.14): checklist for the user" at the end.

### Visual check (Sonnet 5.6)

- `panel-subagent-t3-dark`: expected — composer stays on ended panes; `sent`, `again`, `refused`, `earlier` states drawn cleanly.
- `panel-subagent-t3-light`: expected — same as dark.
- `panel-subagents-narrow-t3-dark`: unexpected — `refused` (7th pane): the red reason breaks inside the path, after "C:" ("...there: C:" / "\Users\me\repos\parser\.worktrees\frames").
- `panel-subagents-narrow-t3-light`: unexpected — same break after "C:" in the 7th pane.

Outside CP12.3 (all at 280 px unless said):
- Approval and question cards run under the message box, bottom edge hidden (3rd to 5th panes; as in the baseline). CP12.14.
- The pane's title shrinks to "Run the p..." / "Find th..." beside "Waiting for you". CP12.14.
- The bar says "Completed in 41s" where the header says "Done · 41s" (both widths). CP12.11 (wording).

### Review (Opus 5.6)

Read whole: the diff, the new files and the code around them; `/code-review high` run on it (3 findings, all real: 3 to 5 below).

**The data loss is real, and older than this phase.** A subagent runs under its thread's id. When its own conversation was compacted
(past 75 % of a small window, 90 % under `requests`), `apply_effects` wrote its messages and prompt over the thread's in `sessions.db`.
- **Versions:** by their code, every release tag here, v0.3.0 to v0.5.12, and `main` as v0.5.13. Only `delegate_task` and `/bg`: the review and the curator never compact.
- **What is seen:** nothing until the thread is read from disk again (a restart, or a change by another process). Then the user's messages are gone, and the
  subagent's stand among the thread's later ones. A thread that compacted itself before that wrote itself back whole.
- **To get back:** not from Athena, which keeps no copy; only a branch made before, or an export, has them.
- **Tests:** the implementer's covers `apply_effects`. New, over a whole turn: `a_subagent_that_compacts_leaves_its_threads_messages_and_prompt_alone`. It fails without
  the fix, with the subagent's summary first in the stored thread. For the changelog, which the window's last review writes.

**Found and fixed** (tests marked * were run without their fix, and failed)
1. **A call that an earlier run never finished span again** in the next run once the pane was opened anew. It stays "Stopped before it finished". Test*, and the `again` pictures.
2. **The folder in a refusal broke after "C:"** at 280 px (the visual check's two "unexpected"). It has a line of its own now, and the story has slashes as the core writes them.
3. **An edited message did not say all it leaves behind.** Of a subagent the turn had waited for, only the first run was counted: commands of a later one went unasked. `Core::traces` reads its log. Test*.
4. **A subagent could go on while its message was being cut**, and write in files that were being put back. `begin_cut` looks at the running ones again once it holds the thread. Test*.
5. **A thread opened in the moment before a run was listed** showed it as stopped, with none of its steps. The run's place has its log from before the file does. Unit test.
6. **After a restart, in Auto, flagged commands of a continued subagent asked the user**, as the reviewer is set by a turn. It is set here too (`Runtime::approval_guard`); `/bg` had the same. Test*.
7. **A write on its way could bring back a cut call's file**, conversation included. It is looked for again right before the rename. Unit test.

**Read and found right:** the order of a run (lock, place, checks, number, job, run, result, given back, told) and so each run told once; one run at a time, also across processes; the provider by its own id
with its key of now, or refused; no key in the file; taint written after the messages and told to the thread before the first request; prompt and messages sent unchanged; no schema change; no blocking on async workers.

**Left, and why**
- **A crash between the run's number and its job's note** leaves a run nobody is told of. No request was made by then, so no answer is lost: the message is in the log, and the next one goes on.
- **A run of another process shows when the thread is opened again**, as everything another process does (GAPS 3.29).
- **No limit on the kept conversations:** the plan's choice. Each is bounded by its model's window and goes with its thread.
- The flaws outside this checkpoint are the three listed above (CP12.11, CP12.14).

**Results:** `cargo build --workspace --locked` ok. `athena` 1,363 passed (6 ignored); `athena_runtime` 304 and turns 378 (7 ignored); `athena_core` 473 (2 ignored); `athena_tools` 539 (3 ignored); `athena-acp` 94 and 68;
the agent, memory, store, prompts and llm crates ok. `scripts/native/check.ps1` all ok, with 4 snapshots accepted after a look at the pictures (`panel-subagent`, `panel-subagents-narrow`, both themes).
Live: `native-again-check`, `native-subagents-check` and `native-wake-check` ok.

## CP12.4 — The background line, the details card, the sidebar
Model: Sonnet 5.6, effort high (subagent)

### What changed

1. **The line** (`thread/now.rs`, `thread/now_details.rs`, new) takes the strip's place (`thread/composer/background.rs` is gone). It is drawn under the newest row, in its lane and outside the dimming of an
   edit, and scrolls with the conversation: "Waiting on 1 subagent and 1 command" and their names ("Running" while the agent works), the time when it lists one thing only, **Details**, **Stop** (all it
   lists, not the turn). Details opens in place, at most 384 px: a subagent's row opens its pane, a command shows the end of its output, each has its Stop, a command also **Show in thread** when it has a card.
2. **Requests** have their own line above it: "2 subagents need approval" / "have questions" / "need input", their names, and **Open approval** (**Open question**): it brings the request to the composer
   (`bring_ask`) and opens the subagent in the panel.
3. **Details card:** a "Subagents · N running" part after the agent's row: a row for each that runs or waits (state word and time), "Previous subagents · N" for the ended ones, a button to the Subagents
   tab. It redraws each second while one runs.
4. **Sidebar:** a robot and the number of subagents that run, before the status or time; the hover buttons take its place. `AppModel` counts them from the events, so also for threads that are not open.
5. Commands keep their card; nothing of them goes to the panel.

Docs: FEATURES, GAPS (3.30), ARCHITECTURE, PITFALLS, TESTING, `docs/native-ui/README.md`, the user guide (threads). No changelog entry: the window's review writes it.

### Tests

- `thread/tests/now.rs` (new): the words for each mix; the line under the last message; Details with one and with eight; Stop ends all; the end stays pinned while the line grows; the request's line and
  where it leads; 320 and 420 px. `thread/tests/background.rs` and `subagents/in_background.rs`: the strip's tests are now the line's.
- `sidebar/tests.rs`: the count from the events, after a list read again and after the turn. `gallery/details.rs`: the card's rows, button and "Previous subagents" by click.
- `gallery/design.rs`: layout checks of the stories `thread-now` (new, 8 states), `thread-details-subagents` (new, 2) and `sidebar/subagents` (new state), both themes; the told story follows the line.
- `cargo build --workspace --locked`: ok. `athena` 1,377 passed (6 ignored). `scripts/native/check.ps1`: build, tests, names and docs ok; snapshots fail only as below. The live checks were not run.

### Snapshot differences (not accepted)

13, all in `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\` (`<name>.diff.png` and `<name>.actual.png`; new ones have only `.actual.png`). The pictures were not looked at.

- `sidebar-t3-light`, `sidebar-t3-dark`, `sidebar-delta`: one column wider (2816 → 3380 px), the new `subagents` state at the end.
- `thread-subagents-waiting-t3-light`, `-dark`: the request's line under the conversation is expected.
- `thread-background-t3-light`, `-dark`, `thread-background-told-t3-light`, `-dark`: the line in place of the strip.
- New: `thread-now-t3-light`, `-dark`, `thread-details-subagents-t3-light`, `-dark`.

### For the reviewer

Choices the plan did not settle, or that differ from t3code:
- The line lists background work only, as the strip did; subagents of the running turn that are waited for show in their own lines. The request's line covers any subagent's request.
- The line shows a time only when it lists one thing; t3code's one-item form ("Waiting · cmd") is not copied: it stays "Waiting on 1 command".
- The "Subagents" heading inside Details is there only when there are commands too.
- A command in Details keeps the jump to its card (**Show in thread**), which t3code has not: the strip had it.
- The details card's rows have no Stop: the panel and the line have it.
- The sidebar counts every running subagent, also the turn's own; after a turn ends only the background ones stay counted.

To look at:
- **A thread with no rows has no line.** The line is part of the newest row (`thread/view.rs`, `render_row`). `/undo` of a thread's only turn while a background command or subagent runs leaves nothing to
  draw it under, and nothing else lists commands until a message is sent. Not fixed: it needs a row of its own in the list.
- The line changes the newest row's height outside the model, so it calls `ThreadModel::remeasure_last`; the pinned end is tested.
- The card takes a stored subagent's state from its log, as the panel does: until the log is read it counts as ended.

### Checklist for the user

See "Window 2 (v0.5.14): checklist for the user" at the end.

### Visual check (Sonnet 5.6)

7 expected, 6 unexpected. No code changed, nothing accepted.

- `sidebar-t3-light`, `sidebar-t3-dark`, `sidebar-delta`: expected — only the new sixth column; robot and count sit before the time or status, titles cut with an ellipsis.
- `thread-subagents-waiting-t3-light`, `-dark`: expected — the request's line under the three rows, aligned with their icons; blue shield as in t3code.
- `thread-details-subagents-t3-light`, `-dark`: expected — the Subagents part between Changes and Context; dots, state colours and right edges line up.
- `thread-background-t3-light`, `-dark`: unexpected — the line is right; in Details (third panel) the command cards have the corner and tree-line flaws (1, 2).
- `thread-background-told-t3-light`, `-dark`: unexpected — the same in the left panel's Details (flaws 1, 2).
- `thread-now-t3-light`, `-dark`: unexpected — flaws 1 to 5.

Flaws:
1. A command card's header fill is square and sticks out past the rounded border at both top corners (`thread-now`, panel 3, about x 106 and 1386, y 596).
2. The tree line left of Details has uneven width: thin between two rows, thicker at each elbow (panel 3, x 72, y 535-620).
3. Narrow, Details open: the line's names shrink to a lone "…" after "1 subagent and 1 command" (panel 7).
4. Narrow request line: "Fram…  Relea…", each name cut separately and the comma lost (panel 8).
5. Eight items: the list is cut through the last card at its height limit, with no bottom edge, fade or own scrollbar (panel 4).

Outside CP12.4: none seen.

### Review (Opus 5.6)

Read whole: the diff, the three new files and the code around them; `/code-review medium` run on it (6 findings, all real, two of them the visual check's). main merged in first.

**Found and fixed**
1. **A thread with no rows had no line** (the implementer's doubt): after `/undo` of the only turn, what runs was listed nowhere and could not be stopped, which the strip did. The lines
   stand alone at the top then. Test: `a_thread_with_no_message_still_lists_what_runs`.
2. **An archived thread lost its sidebar count** when it was restored while its subagents still ran. The count is kept until they end.
3. **"Show subagents" in the details card closed the panel** when it already showed them. It opens the tab on the list and closes nothing (`DetailsEvent::ListSubagents`).
4. **Text selected in a command's output under Details was lost** with each new row (the block's id had the row's key in it). No test: the id no longer has a row in it.
5. **The visual check's five:** the card's header is round itself; the tree line is one width (a border on an element with no width is drawn thinner); the names go away whole when there is no room for 48 px of
   them, so no lone "…"; in the request's line the comma goes with the name after it, the first names fill the line and only the last that has room is cut; the list fades at an edge it goes on past.
6. The `thread-now` story showed its running subagents with a tick (they had no log). They have one now.
7. A doc comment in `thread/model.rs` was split over two functions, `sidebar/render.rs`'s header had a sentence cut in two, and GAPS said the arrow is not there for a command whose card is gone (it is, and finds nothing).

**The implementer's choices, judged:** all kept. The line lists background work only, as the strip did. Of what the strip offered nothing is lost: each job's name, time, Stop and jump are under Details (a
subagent's row is itself the jump). The details card without Stop and the sidebar's count of the turn's own subagents follow the plan ("lists", "how many run").

**Left**
- The line scrolls away with the conversation, unlike the strip: the plan's choice.
- A command whose call was cut by a retry keeps an arrow that finds no card (GAPS 3.30, from CP11.24).

**Results:** `cargo build --workspace --locked` ok; `athena` 1,379 passed (6 ignored), `athena-acp` 94 and 68. `scripts/native/check.ps1` all ok, with the 13 snapshots accepted (every story looked at in one of
the two themes after the fixes, `thread-now` in both). Live: `native-background-check`, `native-subagents-check`, `native-wake-check`, `native-again-check` and `native-approval-check` ok.

## CP12.5 — Subagents run in the background by default
Model: Opus 5.6, effort high (subagent)

### What changed

1. **The default.** `delegate_task` returns at once unless it is given `background: false`; its description says so. The editor agent still waits, and its result says why. `/review`'s call says `false`.
2. **Threads from before.** A thread does not store its tool, so an old one would have been sent the new words. A marker (`subagents/<session>/background.txt`, as `titles.txt`) is written for new threads
   only and copied to branches; without it the thread gets the old description, word for word, and a call that does not say waits.
3. **Skills.** `athena-tools-guide`, `athena` and the five that delegate were read; they say `background: false` where the next step uses the result.
4. **One wake for a call.** An idle agent's results are *held* while another subagent of the call runs (`runtime/background.rs`, `Waiting`). Held only as a reason to wake: a step, your message and a wake for
   something else take all there is. Each end, a stopped one's too, makes the core look (`UserBridge::background_left`). A run you started yourself (CP12.3) holds nothing.
5. **Not finished yet.** New event `CoreEvent::BackgroundRest` with `Rest` (`core/wake.rs`): just before `Idle` and on each change until the next turn. From it: the row's "Waiting" (sidebar, tabs), the
   notification once (`AppModel::rested`), and a line under the background line: "2 results wait for your next message", or "The results will wait for your next message" while they run and nothing would wake the agent.
6. **Stop** ends the turn only (it did already; tested now). The refusals of retry, edit and branch switch name the subagents.

Docs: FEATURES, GAPS (3.29, 3.30), ARCHITECTURE, PITFALLS, TESTING, the user guide ("Subagents", "When background work ends"), `scripts/perf/README.md`, `prompts/tools/README.md`. No changelog entry: the
window's review writes it (it must include CP12.3's data-loss fix).

### Tests

- `runtime/tests/background/by_default.rs` (new): the default, `false`, a thread from before; three that end apart make one wake, also when one fails or is stopped; a message between two ends; an agent at
  work is told of each; another reason to wake takes them along; a run the user started holds nothing; Athena closed while they run.
- `core/src/wake/tests/one_call.rs` (new): one turn for the call also when the last is stopped; all stopped: no turn, and the thread says once that it is over; waking off and on again; the turn stopped; the
  refusals. `wake/tests.rs`: what is said at the limit.
- `native`: `notify_tests.rs` (the notification once: after the reporting turn, without one, after a failure, after a run without a turn), `sidebar/tests.rs`, `sidebar/data.rs`, `thread/tests/now.rs`; layout
  checks of the new story states `sidebar/awaits` and `thread-now/will-wait`, `results-wait`, `narrow-waits`, both themes.
- **Results:** `cargo build --workspace --locked` ok. `athena_prompts` 37, `athena_runtime` 305 and 387 (7 ignored), `athena_tools` 538 and 1 failed (3 ignored): `sandbox::tests::msys_programs_do_not_start_at_low`, red or green by turns since phase 10, also on main; nothing of the sandbox is touched here; `athena_core` 479 (2 ignored), `athena-acp` 94 and 68.
  `athena`: 1,387 passed and 1 failed in the last whole run: `a_model_and_a_mode_picked_during_a_turn_apply_from_the_next_turn_on_a_real_core`, the flaky one phase 11 notes twice; it passed in the
  whole run before and five times of five in a smaller run after it.
- Live: `native-wake-check`, `native-subagents-check`, `native-again-check`, `native-background-check` ok. `native-approval-check` and `a11y-check.ps1` were not run.

### Snapshot differences (not accepted)

7, all in `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\` (`<name>.diff.png` and `<name>.actual.png`). The pictures were not looked at. Names and docs checks ok.

- `sidebar-t3-light`, `sidebar-t3-dark`, `sidebar-delta`: one column wider (3380 → 3944 px), the new `awaits` state at the end.
- `thread-now-t3-light`, `thread-now-t3-dark`: three new states at the end (`will-wait`, `results-wait`, `narrow-waits`).
- `settings-t3-light`, `settings-t3-dark`: about 12,400 pixels, the new text under "Wake the agent when background work finishes" is expected and nothing else.

### For the reviewer

Choices the plan did not settle, or that differ from t3code:
- **"Waiting" is for subagents, not for background commands**: one of those may be a server that never ends. The background line still says "Waiting on 1 command".
- A failed turn is announced at once, not held back; the end of its subagents is then not announced again. A failure beats "Waiting" in the row, as in t3code.
- After a turn you stopped, the end of its last subagent is announced (the plan's "or you stopped them").
- The words of what waits are a line of their own under the background line, with no action, so that they are whole at narrow widths and also show when nothing runs any more.
- Results left by an earlier run of Athena show in that line too when the thread is opened.
- A closed folder shows the blue "working" dot for a waiting thread (t3code: the same).
- The size budgets of the tool texts were raised a little (`delegate_task` 1,900 characters; the limits in `turns.rs`).

To look at:
- **Exactly once:** which calls still run is read before the results (`background::waiting`); the other way round, one that ends in between gives two wakes.
- **A subagent that waits for an answer to its question has no time limit, so it holds its siblings' results** until it is answered or stopped, or you write. The row says "Input" meanwhile. In GAPS 3.29.
- `Wakes::soon` is now also called after a failed turn; `is_news` still keeps older results from waking there.
- The live checks' mock says `background: false` for "please delegate"; `native-wake-check` uses the default, with two subagents that end seconds apart. `fixtures/thread-session.json` has `"background": false`
  added to its one call, by hand, as the test's script has.
- `athena_tools`: in one run `process::tests::background_process_lifecycle` and `stdin_submit_and_kill` failed too, while another test run went on and Git Bash printed "could not find /tmp"; both passed in the
  three runs after it. That the message is the cause is a guess.
- **An accident in the main checkout, undone:** a script with relative paths wrote `crates/runtime/tests/turns.rs` and an empty `tests/background/again.rs` in `C:\Users\alexandros\repos\athena`. The diff was only
  mine; the empty file was removed and `turns.rs` restored with git. The checkout is clean at 07e64c7.

### Checklist for the user

See "Window 2 (v0.5.14): checklist for the user" at the end.

### Visual check (Sonnet 5.6)

19 expected, 4 unexpected. No code changed, nothing accepted.

CP12.5's differences:
- `sidebar-t3-light`: expected — only the new seventh column: "Waiting" (grey dotted ring) on the status edge, robot and count before it, titles cut with an ellipsis, a failure beats "Waiting".
- `sidebar-t3-dark`: expected — the same.
- `sidebar-delta`: expected — the same new column.
- `thread-now-t3-light`: expected — only the three new states; the inbox line's icon and text sit on the background line's edges; nothing cut at the narrow width but the names (with "…").
- `thread-now-t3-dark`: expected — the same.
- `settings-t3-light`: expected — only the new text under "Wake the agent…", still two lines and a note.
- `settings-t3-dark`: expected — the same.

Window 2's screens (window end):
- `panel-subagent-t3-light`, `-dark`: expected — composer, `sent`, `again`, `refused` and both bars are clean.
- `panel-subagents-narrow-t3-light`, `-dark`: expected — 280 px; the refused folder stands on its own line; only the known flaws below.
- `panel-subagents-t3-light`, `-dark`: expected — two-line rows, right edges and footer line up.
- `thread-background-t3-light`, `-dark`: expected — Details' cards have round headers and an even tree line.
- `thread-details-subagents-t3-light`, `-dark`: expected — rows, times and the head's button on one right edge.
- `thread-subagents-waiting-t3-light`, `-dark`: expected — the request's line is aligned with the rows.
- `thread-subagents-t3-light`, `-dark`: unexpected — panel 2: the "Failed" and "Stopped" rows have an empty state slot at the right, beside the ticks of the others. `subagent_row.rs` asks for `IconName::X` and
  `CircleStop`; neither is in Kit's default bundle or in `ExtraIcons` (`design/icons.rs`), so nothing is drawn. From CP12.1, so also in v0.5.13.
- `thread-background-told-t3-light`, `-dark`: unexpected — left panel: the same empty slot on the "Failed" row; in Details the subagent row's "Stop" and time do not line up with the command card's (the card has
  "Show in thread" after "Stop", about 50 px at 2x). Without the arrow they still differ by about 18 px, the card's inset (`thread-now`, panel 4). CP12.4.

Also, small: `thread-now` panel 8 ("2 subagents need input") drops the second name with no "…" (CP12.4).

Outside window 2:
- The settings close button's backing cuts the top card's right border when the page is scrolled (`settings`, panel 2): CP12.11.
- "Completed in 41s" in the pane's bar, "Done · 41s" in its head: CP12.11.
- At 280 px approval and question cards run under the pane's message box, and the title shrinks to "Find th…": CP12.14.
- At 280 px a tool row cuts both its command and "Stopped before…": CP12.8.
- In the light theme the queued "Steer · read at its next step" is very faint: CP12.7 (contrast check).

### Review (Opus 5.6)

Read whole: the diff, the two new test files and the code around them; `/code-review high` run on it (2 findings: the first fixed, the second kept, below). main had not moved since CP12.4's review: nothing to merge.

**The review focus**
- **Exactly once, with results held back: yes.** Which calls still run is read before the results (`background::waiting`), so one that ends in between is held once more, not told apart. A place is given up only
  after its result is stored. A note is added only inside a turn, under the run slot, and a wake takes every waiting result, held ones too. Tests: `by_default.rs`, `one_call.rs`.
- **No result waits for a subagent that never ends: true but for one that asks.** Every end is followed by a look: done, failed, stopped, crashed, or gone with its process. A run the user started holds nothing.
  An approval has a time limit; a question has none, so its subagent holds the others' results until it is answered or stopped, or you write. **Kept:** the plan wakes "when the last subagent of a call has
  ended", this one has not, and the row says "Input" meanwhile. Whether it should hold them is the user's to say (GAPS 3.29).

**Found and fixed**
1. **`"background": "false"` as text ran in the background** (small models write booleans so). "true" and "false" are read in any case; anything else is refused with the reason. Test: `background_is_read_as_a_model_writes_it`.
2. **A thread could read as finished, and be announced, just before the turn that reports**: that turn takes the results while it is being started, before the thread is live. What is said between turns now holds the
   start too (`say_rest_between_turns`). Test: `while_a_turn_is_being_started_the_thread_says_nothing_of_its_rest`.
3. **After `/undo` the line of results that wait was the old one.** It is asked for again. Test: `a_thread_read_again_after_a_cut_asks_what_waits_now`.
4. **Icons that drew nothing:** `X` and `CircleStop` ("Failed" and "Stopped", in v0.5.13 too), and a third the new test found, `MessageCircle`, on the line of subagents that have a question (CP12.4, not released).
   The test, `every_icon_the_app_names_is_bundled`, reads the source for each `IconName::` and looks it up in the bundle.
5. **Details:** times and Stop of subagents and commands stand under each other; "Show in thread" is now left of the time. Checked in the stories' layout tests.
6. **Names without room** leave a "…" after the last one shown (`thread-now`, panel 8). Test: `names_without_room_leave_a_mark_after_the_last_that_has`.

**The implementer's choices, judged:** all kept. "Waiting" for subagents only is step 5's wording. A failed turn announced at once: the plan delays "turn finished" only, and a turn that reports later announces its
own end. The hand edit of `thread-session.json` is what its recording test's script gives.

**Outside this window** (from the visual check): the five flaws listed there stay with CP12.7, CP12.8, CP12.11 and CP12.14.

**Results:** `cargo build --workspace --locked` ok. `athena` 1,391 passed (6 ignored); `athena_core` 480 (2), `athena_runtime` 306 and 387 (7), `athena_tools` 539 (3), `athena_prompts` 37, `athena-acp` 94 and 68;
memory, store, llm and agent all passed. The implementer's two failures did not come back: `msys_programs_do_not_start_at_low` (nothing of the sandbox is changed here) and `a_model_and_a_mode_picked_during_a_turn...` passed.
`scripts/native/check.ps1` all ok, with 13 snapshots accepted: the visual check's 7 and `thread-now`, `thread-background`, `thread-background-told`, `thread-subagents` as changed by fixes 4 to 6, looked at after them
(`settings` was not looked at again). `composer-t3-light`, rewritten by the update without a difference over the limit, was put back. The line with `MessageCircle` is in no story: no picture of it was seen.
Live: `native-approval-check`, `native-wake-check`, `native-subagents-check`, `native-again-check` and `native-background-check` ok. `a11y-check.ps1` failed once, right after them, with an empty tree (0 elements), and
passed run again by itself (111 elements); why is not known. Not tried: a real model, Zed.

## Window 2 (v0.5.14): checklist for the user

CP12.3, CP12.4 and CP12.5 together, in the real app with a real model. It replaces the three lists above.

Subagents in the background. Start a **new** thread for these: one from before the update goes on waiting for its subagents.

1. Ask: "Use three subagents to look at three parts of this project." The agent says what it started and its turn ends; the message box is free. Under the last message: "Waiting on 3 subagents" and their names.
   It scrolls with the conversation.
2. The sidebar row says **Waiting**, with a robot and 3, also when another thread is open. The number goes down as they end, and no turn starts yet. Point at the row: its buttons take the robot's place.
3. Put another window in front before the last one ends. Then one turn starts by itself and reports all three. The notification comes once, after that turn.
4. Do it again and write a message after the first has ended: the agent is told of that one with your message, and of the others in one turn later.
5. While they run, let the agent work on something and press **Stop** in the message box: its turn ends, the subagents go on. **Stop** in the line under the conversation ends them.
6. While they run, retry the message that started them, then switch the branch: both refuse and name the subagents.
7. Turn off **Settings ▸ General ▸ Wake the agent when background work finishes** and ask again: the line says "The results will wait for your next message", then "1 result waits for your next message". Your next
   message brings them. Turn it on again.
8. Ask: "Use a subagent to find X, and wait for it before you go on." It waits inside the turn.
9. Open a thread from before the update and ask for a subagent: the turn waits for it, as it did.

The line, its details, and the marks:

10. Ask: "Start a subagent that counts slowly, and run `ping -n 60 127.0.0.1` in the background." The line says "Waiting on 1 subagent and 1 command". **Details**: the subagent's row and the command with its newest
    output; the times and the two **Stop** stand under each other. Click the subagent: it opens at the right. The arrow beside the command goes to its card.
11. In **Manual**, let a background subagent run a command: "1 subagent needs approval" stands above the line. **Open approval** shows the request and the subagent. Answer it and the line goes.
12. Toggle the thread details: "Subagents · 1 running" with its time; after it ends, **Previous subagents**. A click opens it.
13. Stop one subagent, and let one fail (switch its endpoint off while it runs): their lines end with a stop sign and a red cross, where the others have a tick.

Go on with a subagent that has ended:

14. Open one that is done. Its message box is still there, with Send greyed out. Write "and what about the tests?" and press `Enter`: the message stands under its answer, and it goes on below it. Its line in the conversation
    runs again. When it ends, the agent starts by itself and speaks of the new answer, once.
15. Write to it a second time: the same again, with all it knew.
16. **Stop** one, then write to it: it goes on. Stop that run: the agent is not woken.
17. Close Athena, start it, open the thread, write to an old subagent: it goes on.
18. Rename the folder it worked in, then write to it: the reason stands in red over the message box, and your text is still there. It goes when you change the text.
19. Open a subagent from before this version: a bar in place of the message box says that it cannot go on.

How it looks:

20. Go through 2, 7, 10, 11, 13 and 18 in both themes, with the window and the panel at their narrowest: nothing is cut without an ellipsis, overlaps or is out of line.

## CP12.7 — Sidebar, title bar, text weights, the contrast check

Model: Sonnet 5.6, effort high (subagent)

### What changed

1. **Weights.** `design/tokens.rs` has `weight_medium()` (`TextWeight`): weight 500 of Inter's variable build (the same 4.001, from the `cosmic-text` crate; DirectWrite names it "Inter Variable Text"), which is the
   family of the whole interface, upright and italic, so every weight is really drawn (see the review). Titles of threads that stand out, buttons, badges, chips, menu rows, palette and finder titles, branch names, model and effort rows, select options and row labels use it; every
   `FontWeight::MEDIUM` but those of the diff page went through it. Answers and messages stay Regular. Semibold is now a true 600 (the static files drew it as Bold).
2. **No project (flaw 10).** One sign, `no_project_sign` (the speech bubble), in the folder header, pinned rows and the title bar.
3. **Title bar (flaw 11).** The model chip is gone, and with it `HeaderInfo`'s model and provider. The message box names the model.
4. **`-0` (flaw 15).** `count_ink`: a count of none is grey in the header, the tool cards, the changes tooltip and the details card.
5. **States (flaws 32, 33).** New token `chosen`: a selected ghost or outline button, the chosen part of a choice and of the mode control. Dark `accent` and open row are stronger, the light open row is grey
   (it was white, fainter than a hovered row). Hover < open < chosen holds in every shipped theme (tested); Zed themes whose own colours are too faint get washes of their text (`state_steps`). The parts of a
   choice that are not chosen are muted.
6. **Flaws 34 to 36.** A tab cut at an edge of the bar fades out there. An empty group says "All threads are pinned" when they are (it never could), else "No threads yet"; the sidebar stories are 680 px high so
   "No project" is inside them. Signs are the first two letters, or the first of two words (AT, SR); a new project without a name shows a folder in its colour, not the letters of "Project".
7. **Sidebar.** Times, statuses, chevrons and the hovered row's last button share one right edge (tested at 256 and 208 px). A title keeps 48 px; where a pin, a count and a status word leave no room, the word
   wraps out of sight and the status icon stays. The space between groups is t3code's already.
8. **Contrast (item 6).** `theme/contrast_tests.rs`, with the unit tests: text 4.5:1 and controls 3:1 on every surface, both default palettes and the shipped Zed themes; `ALLOWED` lists what stays, with the
   reason (input borders, the chosen, open and hover washes, the navigator's marks); a stale entry fails.
   - Defaults: light muted text `#63636b` (t3code `#71717b`), success `#007352`, warning `#aa4500`, red `#e7000b`; dark red `#dc2626` (white on it 4.8:1).
   - Zed themes: `legible` in `theme/zed.rs` darkens or lightens each text and control colour only as far as it needs.
   - Views no longer fade text: the sidebar's pin and notes, dimmed file names, the background line's names, the time beside "Compacted", a stopped subagent's dot, and a message not yet read (a fainter bubble
     with muted words; "Steer · read at its next step" was 2.3:1).

### Tests

- New: `theme/contrast_tests.rs` (2), `theme/fonts.rs` `medium_is_heavier_than_regular`, `sidebar/tests.rs` (the right edge in every state at 256 and 208 px; an empty group's words).
- Changed for the new look: the header tests and stories without the model, the ghost button's selected fill, the tooltip's grey `-0`, the token and theme values, the signs' names.
- **Results:** `cargo build -p athena --all-targets` ok. `cargo test -p athena` (in check.ps1, on the final code): 1,395 passed, 0 failed, 6 ignored. `scripts/native/check.ps1`: build, tests, names and docs ok; snapshots differ (below). `cargo build --workspace` was not run: only `crates/native` changed. Live checks and `a11y-check.ps1` were not run.

### Snapshot differences (not accepted)

202 of 217: the text and colour changes reach almost every story. All in `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\`, as `<name>.diff.png` and `<name>.actual.png`. I did not look at the pictures. Nothing was accepted. A bare name is both `-t3-light` and `-t3-dark`; `build`, `tests`, the names check and the docs check passed.

`app-frame` (t3-light, t3-dark, delta), `app-frame-tabs`, `athena-agents`, `athena-learned`, `athena-memory`, `athena-skills`, `athena-staging`, `badge`, `branch-selector`,
`button-default`, `button-destructive`, `button-ghost-muted`, `button-ghost`, `button-outline`, `button-sizes`, `composer-agents`, `composer-asks`, `composer-attachments`,
`composer-commands`, `composer-drop`, `composer-mentions`, `composer-menus`, `composer-models`, `composer-new`, `composer-queue`, `composer-reason`, `composer-skills`,
`composer-subagent-asks`, `composer`, `context-menus`, `empty-state`, `empty-states`, `file-finder`, `icon-button`, `kbd` (t3-light), `list-row`, `palette`, `panel-diff-divider`,
`panel-diff`, `panel-files-edit`, `panel-files`, `panel-folders`, `panel-skill`, `panel-subagent`, `panel-subagents-narrow`, `panel-subagents`, `panel`, `project-dialog`, `python-selector`,
`section-header`, `settings-import`, `settings-modal-narrow`, `settings-modal`, `settings`, `settings-updates`, `sidebar-containers`, `sidebar-corners`,
`sidebar` (t3-light, t3-dark, delta), `sidebar-more`, `sidebar-remove`, `sidebar-waiting`, `tab-bar`, `thread-activity` (t3-light), `thread-background`, `thread-background-told`,
`thread-compaction`, `thread` (t3-light, t3-dark, delta), `thread-details-agent`, `thread-details-skills`, `thread-details-subagents`, `thread-details`, `thread-edge`, `thread-edit`,
`thread-files` (t3-light), `thread-find`, `thread-header`, `thread-live-output` (t3-light), `thread-live`, `thread-loaded`, `thread-navigator`, `thread-now`, `thread-retry`,
`thread-row-status`, `thread-row`, `thread-skills`, `thread-subagents`, `thread-subagents-waiting`, `thread-timeline`, `thread-tools-agent`, `thread-tools-command`, `thread-tools-edit`,
`thread-tools-footer`, `thread-tools-group`, `thread-tools-long`, `thread-tools-lookup`, `title-bar`, `toast`, `tokens-swatches` (light, dark), `tool-selection` (t3-light), `tree-menus`,
`usage`, `welcome`

### For the reviewer

Choices the plan did not settle, or that differ from t3code:
- **The font files** (changed in the review): the two variable builds in place of four static files, 2.1 MB of fonts in the binary (1.4 MB before this checkpoint; the static Bold stays for the taskbar badge).
- **The themes' colours are changed** where they were under 4.5:1 (Ayu most). The other way would be a long list of exceptions.
- **Flaw 34 is a fade, not "…"**: the tabs scroll, so a cut tab is not shortened text.
- **The status word goes** (icon alone) on a narrow row with a pin and a count; t3code keeps the word and cuts the title.
- Flaw 35 as pictured was the row cut off at the bottom of the story: the app only lists "No project" when a thread is in it.
- The nav marks at 25% and the input borders are on the list, not fixed; say if one should be.

To look at:
- Every snapshot with text changes: Medium is wider than what drew before (Regular), so look for new cuts at the narrow widths.
- The dark theme's washes are stronger everywhere `accent` is used.
- The diff page keeps `FontWeight::MEDIUM` (out of scope), so it draws as before.

### Checklist for the user

1. Sidebar, both themes: point at a row, open a thread, pin one. The pointed row is faint, the open one stronger; times and statuses end where the folders' arrows do.
2. Make the sidebar as narrow as it goes with a pinned thread that has subagents: its status is an icon, the title still shows a few letters.
3. A project's sign is two letters (AT). "No project" has a speech bubble in the sidebar and in the title bar.
4. The title bar no longer names the model; the message box does. A file count of `-0` is grey.
5. Settings ▸ General: the chosen part of a two or three way choice stands out, in both themes.
6. Open more tabs than fit: the cut one fades at the edge, on the left too once scrolled.
7. Thread titles, buttons and menu rows are a little heavier than the answers.
8. Switch to Ayu Light: the yellow and grey texts are darker and readable.

### Visual check (Sonnet 5.6)

202 images: 182 expected, 20 unexpected. "Expected" sets flaw 1 aside, which touches nearly every story. Where only the theme differs (most thread, tool-card and panel states) some light twins and repeated states were not opened; every story was.

Unexpected, one line per image (x positions are in the image's own pixels):

- `composer-models-t3-dark`: unexpected — narrow state (x≈7600–8200): "fixture-mo..." on rows 1 and 3 (was "fixture-model") with free room before "Model default"; "fixture-model-with..." cut earlier than before.
- `composer-models-t3-light`: unexpected — the same.
- `composer-attachments-t3-dark`: unexpected — narrow state (last): model button "fixture-mod..." (was "fixture-model...").
- `composer-attachments-t3-light`: unexpected — the same.
- `composer-mentions-t3-dark`: unexpected — narrow state: "fixture-mod..." (was "fixture-model...").
- `composer-mentions-t3-light`: unexpected — the same.
- `composer-skills-t3-dark`: unexpected — narrow state: "fixture-mod..." (was "fixture-model...").
- `composer-skills-t3-light`: unexpected — the same.
- `python-selector-t3-dark`: unexpected — states 3: "Suggested: P...  7 (athena; uv)" (was "Suggested: Pyth...7"), with a hole before "7".
- `python-selector-t3-light`: unexpected — the same.
- `settings-t3-light`: unexpected — "Saved" (Budget and Maintenance states) is pale green #00bc7d on white, about 2.4:1.
- `composer-agents-t3-light`: unexpected — open menu: "Its model sonnet is not set up here." is amber #fe9a00 on white, about 2.1:1.
- `button-destructive-t3-dark`: unexpected — the third state (#cc3b3b) is lighter than the hovered one (#c62222): the steps go back.
- `button-destructive-t3-light`: unexpected — hover (#e91923) can hardly be told from rest (#e7000b).
- `thread-loaded-t3-dark`: unexpected — the skill links sit about 2 px higher than "Skills loaded:" (were level).
- `thread-loaded-t3-light`: unexpected — the same.
- `thread-skills-t3-dark`: unexpected — the skill chips in the bubbles are off the baseline of the words around them.
- `thread-skills-t3-light`: unexpected — the same.
- `thread-header-t3-dark`: unexpected — "athena /" and "structure /" sit about 2 px lower than the title.
- `thread-header-t3-light`: unexpected — the same.

Expected, by story group:

- `sidebar`, `sidebar-containers`, `sidebar-corners`, `sidebar-more`, `sidebar-remove`, `sidebar-waiting`: expected — right edges line up, two-letter signs, speech bubble, open row stronger than hovered in both themes.
- `title-bar`, `app-frame`, `app-frame-tabs`: expected — no model chip.
- `thread-row`, `thread-row-status`, `list-row`, `section-header`, `badge`, `kbd`, `tool-selection`: expected.
- `button-default`, `button-ghost`, `button-ghost-muted`, `button-outline`, `button-sizes`, `icon-button`: expected — steps grow.
- `tab-bar`, `panel`: expected — the cut tab fades (flaw 34).
- `panel-files`, `panel-files-edit`, `panel-folders`, `panel-skill`, `panel-subagent`, `panel-subagents`, `panel-subagents-narrow`, `panel-diff`, `panel-diff-divider`: expected.
- `composer`, `composer-new`, `composer-asks`, `composer-subagent-asks`, `composer-reason`, `composer-queue`, `composer-menus`, `composer-commands`, `composer-drop`, `composer-agents-t3-dark`: expected.
- `thread`, `thread-activity`, `thread-background`, `thread-background-told`, `thread-compaction`, `thread-edge`, `thread-edit`, `thread-files`, `thread-find`, `thread-live`, `thread-live-output`, `thread-navigator`, `thread-now`, `thread-retry`, `thread-subagents`, `thread-subagents-waiting`, `thread-timeline`: expected.
- `thread-tools-agent`, `-command`, `-edit`, `-footer`, `-group`, `-long`, `-lookup`; `thread-details`, `-agent`, `-skills`, `-subagents`: expected — `-0` grey.
- `settings-t3-dark`, `settings-import`, `settings-modal`, `settings-modal-narrow`, `settings-updates`, `usage`, `welcome`: expected — the chosen part stands out.
- `athena-agents`, `athena-learned`, `athena-memory`, `athena-skills`, `athena-staging`: expected.
- `branch-selector`, `project-dialog`, `file-finder`, `palette`, `toast`, `context-menus`, `tree-menus`, `empty-state`, `empty-states`, `tokens-swatches`: expected.

Flaws (CP12.7):

1. **Two typefaces in one line, in every story with text.** Medium draws in Inter Variable; everything else in the stories draws in Segoe UI. Seen as baselines that differ (header, skill links), a row title that changes face when its thread is opened or unread, and titles beside summaries, labels beside descriptions. Likely cause (from reading the code, not run): the app wraps its window in gpui-component's `Root`, which applies the theme's Inter (app.rs), and the snapshot window does not (gallery/mod.rs `open_story`), so the app may look consistent while the baselines do not. Check this in our own build before accepting any snapshot.
2. Medium widens text enough to cut more: the narrow composer's model button and model picker rows, the Python row of the details card (and one long row title, "decide..." for "decided...").
3. Settings "Saved" and other row results use `palette.success` and `palette.error` as text ink (settings/render.rs, about line 938), not the `_foreground` colours the contrast work solved.
4. The agent menu's "model is not set up" note uses `palette.warning` as text ink (thread/composer/view.rs, about line 2495). The contrast test does not see either use.
5. The destructive button's hover and third state do not grow in strength in either theme.
6. Minor, not measured by the test as far as seen: the light theme's bright marks used as the only sign (green check, amber dot, about 2.1–2.5:1, under 3:1).

Outside CP12.7:

- CP12.9: the narrow composer hint is cut ("type a message to queu", flaw 20); "openrouter…" (flaw 51); raw backticks in "Deletes the `build` folder", and "31 more lines" beside "more … is left out than is counted here" (flaw 48).
- CP12.10: menu icons nearly touch their words (context, tree, project and "Open in" menus; flaw 22).
- CP12.11: the sidebar's rename field has its text on the left border (`sidebar-more`, state 3); "Color" (flaw 67); the "secondary" badge's ground is almost invisible; the welcome page breaks "/v1" as "/" + "v1"; a middle-cut folder path in Import leaves an odd gap; the drop card wraps "thread's / folder."; "2 subagents need input" beside a button "Open approval".

### Review (Sonnet 5.6)

**The two typefaces.** The gallery draws a story without Kit's `Root`, which is what names Inter in the app's window, so
everything in a snapshot was the system's font (Segoe) except what named a family itself, as Medium did. The running app
was in Inter, but for the two drag previews (a sidebar row, a tab), which GPUI draws outside `Root`; and Medium and the
rest were two builds of Inter there. Fixed: the interface is one variable family at every weight (measured: Regular and
Italic are as wide as the static files were), the story cell names the font and sets the rem (`Root`'s 14 px; stories
had 16, so rem spacing was 14 % wider than the app's), and the drag previews name the font. A test holds the story to
the app's font and rem. Our own fixture instance was captured: Inter throughout.

**Also found and fixed**
- Bright status colours as text or as the only mark ("Saved", the agent's "not set up" note, errors, dots, check marks,
  toast icons; the new dark red was 4.1:1 as text): all take the `_foreground` colours. The palette check cannot see
  this, so a test reads the views (`BRIGHT_FILLS` in `theme/contrast_tests.rs`); the status words are also checked on
  the composer, code and muted surfaces, for the Zed themes' solver too.
- The destructive button's hover and pressed fills grow darker in both themes.
- The tab bar's right fade lay over the last tab when nothing was cut.
- The narrow models card cut "fixture-model" by 3 px (Medium): the effort's button now ends where "Start" does.
- The Python row is cut at its end, not in the middle ("Suggested: P…  7 (athena; uv)").
- Docs: fonts (notices, `vendor/SOURCES.md`, PITFALLS), FEATURES, TESTING.

**The user's answers** (to the orchestrator): keep the colour changes to the Zed themes; input borders and the 25 %
navigator marks stay below 3:1, on the list; a cut tab keeps the fade, not "…".

**Left**
- CP12.8: the Python row still leads with "Suggested:" (step 3 rewrites it); "Details: no room"; the details card cuts
  "Uncommitted" ("Uncommit...") beside four-digit line counts.
- CP12.9: in a 352 px composer the mode's name "Auto" goes although there is room (`LABEL_MIN`, 36 px, is wider than
  the name, so the least shrink wraps it away), and the model's name is cut for the room that is left ("fixture-mod…",
  a letter or two earlier in Medium). `MiddleTruncate` leaves a gap between the ellipsis and the tail. The placeholder
  "Answer above, or type a message to queue" is cut there with no ellipsis.
- CP12.10, CP12.11: the visual check's lines above stand (menu icon gaps are smaller still at the app's own rem).
- CP12.11: a settings page scrolled down passes under the modal's close button; adding a Python environment, the
  Subproject scope's sentence is cut ("...you're current...").
  Cuts like these three were in the app all along; the stories show them now that they draw in the app's font.
- The contrast check is of the palettes: the syntax colours of code (Delta's comments are faint) and the diff page's
  colours are not in it; a theme's syntax colours are its own. A file the tree dims (ignored) has its icon at 60 %.

**Tests:** `cargo test -p athena`: 1397 passed, 0 failed, 6 ignored. `cargo build --workspace --locked`: clean.
`scripts/native/check.ps1 -Update`: all ok, names and docs checks included; 215 baselines replaced (all but the two
button-states images, mostly by the font). Against the renders looked at before accepting, only the models card and
Python selector images differ (the two last fixes). `scripts/native/a11y-check.ps1` on our own instance: ok.


## CP12.8 — The conversation and the thread details card

Model: Sonnet 5.6, effort high (subagent)

### What changed

1. **Under an answer** (`thread/turn_actions.rs`, new; t3code's `TimelineAssistantRows.tsx`). Copy, Retry, Branch and the time of the turn's last reply come on hover and on keyboard focus and keep their place; the token line
   is the time's tooltip. The newest failed or stopped turn keeps a "Retry" in sight.
2. **Details at any width (flaw 12).** Beside the text where it fits, as before; else the toggle opens the card over the conversation until a press elsewhere, `Esc` or the toggle. "No room" is gone.
3. **Python row (13).** Name and version first, " · suggested" after them; the rest is the tooltip.
4. **Opening a thread (9).** The old one stays until the new one can be drawn; after 150 ms the page changes and says "Loading the thread…".
5. **Quiet lines (14).** "Skill loaded" is muted and lit on hover; a tool row has one gap above and below.
6. **Tool cards (37, 39 to 41).** The command once (the open row says "Ran a command", "Ran a Python script"); `$` only for a shell's; "Folder …" only when it is not the thread's; a read's line numbers in a
   right-aligned gutter (a search's too); no empty lines at the end; no break inside a path or a command that fits on the next line (`select::unbroken` puts word joiners in; a selection copies without them).
7. **Editing (38).** The editor stands where the bubble was, as wide, the text at the same place; "Cancel" and "Send" are words under it.
8. **Notices (43 to 46).** One compaction line that changes when it is done; a retry's error wraps; a refused checkout and a Python environment that would not activate say in a sentence what to do, with the raw
   text under "Details"; `MiddleTruncate` draws "head…tail" as one shaped line, so no gap.

Left by earlier checkpoints: the pill behind a code block's language is covered; "Scroll to end" has a fade under it; a subagent from before the logs says "Read a file", not `read_file`; a failed tool row puts its reason
under the command where both do not fit; "Uncommitted" goes whole, never "Uncommit…", when the counts are large.

Shared crates: `agent_loop::INTERRUPTED_CALL` is public and re-exported by `athena_core::transcript`.

### Tests

- New or extended: the footer's actions (hover, place, Retry kept), the card over the conversation, the old thread held and the loading line, the tool row's gap, the open command card and the read's gutter, numbers,
  folder and titles (`thread/tools.rs`), `unbroken`, the cut in the middle, the editor's place and width, one compaction line, the refused checkout; gallery layout tests for `thread-turn` and `app-details-over`.
- New stories: `thread-turn` (rest, hover, loading), `app-details-over`; `thread-compaction` has the line while it runs and when it is done.
- **Results:** `cargo test -p athena`: 1412 passed, 0 failed, 6 ignored. `cargo build --workspace --locked`: clean. `scripts/native/check.ps1`: build, names and docs ok, snapshots differ (below); its test step
  failed three tests, fixed afterwards (two menu tests looked for the command without joiners; the gutter's test) and then the whole of `cargo test -p athena` run again. `check.ps1` as a whole was not run
  again; `thread-tools-lookup` alone was rendered again and differs by the same pixel counts. Runtime tests, live checks and `a11y-check.ps1` were not run.

### Snapshot differences (not accepted)

76 changed and 4 new images, in `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\`, as `<name>-<theme>.diff.png` and `.actual.png` (new ones `.actual.png` only). I did not look at them.

- Both t3 themes (`-t3-light`, `-t3-dark`): `app-frame-tabs`, `athena-skills`, `branch-selector`, `composer-asks`, `composer-subagent-asks`, `middle-truncate`, `panel-diff-divider`, `panel-diff`, `panel-subagent`,
  `panel-subagents-narrow`, `python-selector`, `settings-import`, `thread-activity`, `thread-background-told`, `thread-background`, `thread-compaction`, `thread-details-skills`, `thread-details-subagents`,
  `thread-details`, `thread-edge`, `thread-edit`, `thread-find`, `thread-header`, `thread-live-output`, `thread-live`, `thread-loaded`, `thread-navigator`, `thread-now`, `thread-retry`, `thread-row-status`,
  `thread-tools-command`, `thread-tools-footer`, `thread-tools-group`, `thread-tools-long`, `thread-tools-lookup`.
- Delta too: `thread-activity-delta`, `thread-live-output-delta`, `thread-delta`.
- One theme: `panel-files-t3-dark`, `panel-skill-t3-dark`, `thread-t3-dark`.
- New: `app-details-over-t3-light`, `app-details-over-t3-dark`, `thread-turn-t3-light`, `thread-turn-t3-dark`.

### For the reviewer

Choices the plan did not settle:
- **Actions are on the turn's last reply only**; a reply between tool calls keeps right-click Copy.
- **Older turns** have a Retry icon on hover, disabled where the prompt cannot be retried; only the newest broken turn has the word in sight.
- **A turn read from disk** has no usage, so its time has no tooltip. One stopped while its text was arriving cannot be told from a finished one (nothing is stored), so it has no Retry in sight after a restart. A broken
  turn without a reply has no Branch.
- **The card over the conversation** closes on a press elsewhere, which still does what it was for; while a menu of the card is open it stays.
- **The held thread** holds its header, card, message box and right panel too.
- **The editor** is at least 200 px wide (a very short message's editor is wider than its bubble) and 440 px while it asks about files; its input reaches 8 px past the card's edge, unseen, so the text wraps as the bubble's.
- **A compaction stopped midway** says "The context was not compacted."

Not done:
- **Flaw 37 in messages and replies**: their text is Kit's markdown view, which breaks "/tmp" after the slash where it does not fit. The current font makes the pictured story fit. Joiners in the source would break find
  and copy; the fix is in Kit's line breaking.
- A subagent's card still shows a retry's error on one cut line (the thread's retry row wraps).

To look at:
- The word joiners (U+2060) in code text: no box or gap in any command, path or argument.
- `thread-tools-lookup-t3-dark` differs by 7 times as many pixels as the light one.
- "Scroll to end": the fade over the last line, both themes.
- The panel, settings-import, skills and tab stories: expected only from the cut in the middle and the code block's fill.

### Checklist for the user

1. In a thread, move the pointer over an answer: copy, retry, branch and the time show under it, nothing moves; rest on the time to see the tokens. Tab reaches them.
2. Stop a turn: "Retry" stays under it.
3. Make the window narrow and press the card's button in the title bar: the card opens over the conversation; click elsewhere or press `Esc`.
4. Switch between two long threads: no empty page.
5. Open a command's card: the command is written once, the folder only if it is another one. Open a read file: line numbers in a column.
6. Edit a sent message: the text stays where it was; "Cancel" and "Send" are under it.
7. `/compact`: one line, which says when it is done.
8. Try to switch to a branch that would overwrite a change: a sentence, with git's words under "Details".
9. Python row of the card: name and version first.

### Visual check (Sonnet 5.6)

80 images (76 changed, 4 new): 72 expected, 8 unexpected. Every group was looked at as baseline over actual, differing panels only. Where a group has many panels in both themes, a few panels were seen in one theme only.

Unexpected:

- `thread-tools-long-t3-dark`: unexpected — paths too long for one line now break inside a name, not after a slash: Folder "native/sr|c", "ne|sted", ".r|s"; Edited card "crates/na|tive", "tim|eline"; Read card "deep|ply"; MCP JSON "dee|ply". The Read card's "1  AAAA…" line also lost its "…" and is cut hard at the card's right border (bottom left panel).
- `thread-tools-long-t3-light`: unexpected — the same breaks and the same hard cut.
- `thread-header-t3-dark`: unexpected — the very long branch reads "…the" and its last letter is sliced, just left of "↑12 ↓345" (second group of panels, first row).
- `thread-header-t3-light`: unexpected — the same sliced "…the".
- `thread-edit-t3-dark`: unexpected — editor with attachments (third panel): thumbnails and the file icon start 4 px (2 logical) right of the message text below them; the file row's ✕ also ends well inside Send's right edge.
- `thread-edit-t3-light`: unexpected — the same offset.
- `thread-background-t3-dark`: unexpected — uneven gap above tool rows: "I start npm run dev" → "Running a command" is one gap, but "I start cargo watch -x check" → "Running a command" (the last one) is nearly twice it. Likely the hover footer's place reserved between a reply and its own tool row (flaw 14).
- `thread-background-t3-light`: unexpected — the same double gap.

Expected:

- `thread-tools-lookup` (dark, light): expected — read numbers in a right-aligned gutter, no empty lines at the end of cards. Dark differs more because the removed card strip has a fill unlike the dark page, while in light fill and page are nearly the same colour.
- `app-details-over` (dark, light; new): expected — card over the conversation, top right, button pressed.
- `thread-turn` (dark, light; new): expected — rest, hover and loading; actions aligned under the answer; "Loading the thread…" centred.
- `thread-tools-command`, `thread-tools-footer`, `thread-tools-group` (dark, light): expected — "Ran a command", "Folder …", footer on hover only, "Retry" on a stopped turn.
- `thread-live-output` (dark, light, delta): expected — Python script without "$", indentation right.
- `thread-activity` (dark, light, delta): expected — one gap between tool row and dots.
- `thread-compaction` (dark, light): expected — one line that changes when done.
- `thread-retry` (dark, light): expected — errors wrap, buttons centred.
- `thread-details`, `thread-details-skills`, `thread-details-subagents` (dark, light): expected — "Uncommitted" dropped whole, cut in the middle without a gap.
- `branch-selector`, `python-selector` (dark, light): expected — sentence with "Details"; "Python 3.12.7 · suggested".
- `app-frame-tabs` (dark, light): expected — card button enabled where it was "no room".
- `athena-skills`, `middle-truncate`, `panel-diff`, `panel-diff-divider`, `settings-import` (dark, light): expected — the gap at the ellipsis is gone.
- `composer-asks`, `composer-subagent-asks` (dark, light): expected — no visible change beyond the cut path and glyph offsets.
- `panel-files-t3-dark`, `panel-skill-t3-dark`: expected — no pill behind the code language.
- `panel-subagent`, `panel-subagents-narrow` (dark, light): expected — "Running a command", plain names for old tool calls, a failed row's reason under its command.
- `thread-background-told`, `thread-now` (dark, light): expected — footer gone at rest, its place kept; a long command wraps before "--test-threads=1".
- `thread-delta`, `thread-t3-dark`: expected.
- `thread-edge`, `thread-live` (dark, light): expected — footer on hover only, "The context was not compacted.", "Retry" kept on the broken turn.
- `thread-find`, `thread-loaded`, `thread-navigator` (dark, light): expected — fade under "Scroll to end"; "Skill loaded" muted, lit on hover.
- `thread-row-status` (dark, light): expected — the branch name is drawn as one line (sub-pixel shift only).

No box, odd gap or missing glyph from the word joiners was seen.

Flaws (CP12.8):

1. Word joiners: a path longer than the line breaks inside a name (`thread-tools-long`). It should still break after a slash. Related to flaw 37.
2. The long Read line in `thread-tools-long` is cut at the card's edge with no ellipsis.
3. Long branch in the header: "…the" with a sliced letter.
4. Editor: attachments 2 logical px right of the text; the ✕ column does not line up with "Send".
5. A double gap before the newest turn's tool row (`thread-background`), against flaw 14.
6. Judgement: while the editor asks about files, "Cancel" and "Send" stay live above "Send anyway" and "Keep editing", two sets of buttons for one action.
7. Judgement: the kept "Retry" under "…then retry." is so faint in `thread-live` and `thread-edge` that it reads as disabled, above all in light. It was as faint before; check whether it is really disabled in that state.

Outside CP12.8:

- CP12.9: narrow panel approval card (`panel-subagents-narrow`): "Deny" sits on the card's padding edge and the title is cut ("Run the…").
- CP12.10: branch selector notice: the ✕ sits below the first text line's centre (same in the baseline).

### Review (Opus 5.6)

**The user's answers** (passed on by the orchestrator): Retry and Branch on a turn's last reply only is right; the edit field keeps its least width (200 px, 440 while it asks about files), so it may be wider than a
short bubble.

The question said Copy and the time are on every reply. **They are not:** a reply between tool calls has none (it is copied
from its right-click menu), as in t3code, and since a row kept for them there would open the gap step 5 closes. Copy and
the time without Retry and Branch are only on a last reply that has no footer (one a steer cut off, say). Left as built;
the orchestrator is told, so the user can say otherwise.

**Found and fixed**
- **Flaw 37, paths longer than a line** broke inside a name. `select::CodeText` now decides when the width is known: what
  fits on a line is on one, a longer path breaks after its slashes ("https://" stays whole), a name too long for a line
  after its own punctuation. Copying takes out only the joiners Athena put in, so one the text had itself stays, and
  output is copied untouched. Find in thread reads messages, not cards, so the joiners never reach it. Tests:
  `select.rs`; in `menu_tests.rs` a wrapped path is selected and copied whole.
- **`Esc` with the card over the conversation** went to the message box first: it declined a waiting request or gave up
  an edit, and the card stayed. It now closes the card and does nothing else. A skill or a subagent opened from that card
  closes it, as Changes did. The toggle's command without a thread no longer arms it.
- **While a thread opens** the message box was still the old thread's for up to 150 ms: a prompt typed and sent at once
  went to the wrong thread. The box changes at once and takes the keyboard; only the page is held. At start, "No active
  thread" no longer shows for a moment while the last thread is read.
- **A reply cut off by a steer** lost its actions, and moved the page, whenever a later turn ran. A reply with a tool call
  after it never keeps room for actions (visual check, flaw 5).
- **Copying a search card** lost the line numbers of its matches: Copy all has them again. A selection inside the card
  has the text without them, and a read file is copied without them.
- **Editor:** a long paragraph's scrollbar was outside the card (only typed line breaks were counted); a big pasted
  message no longer has every line measured each frame; files and the question start on the text's line and the ✕ is over
  "Send" (flaw 4); while it asks about files the question's two buttons stand instead of "Cancel" and "Send" (flaw 6).
- **A long numbered line** ends in an ellipsis again (flaw 2). **A cut in the middle** with less room than its tail
  shows the end of the tail, never a sliced letter (flaw 3).
- **Command folders** were cut at the wrong letter where lower case has another length ("İ").
- **The faint Retry** (flaw 7) was disabled: that story's failed turn had no stored prompt, as a real one has. The story
  has one now. `thread-edge` was not disabled.

**Flaw 37 in messages and replies stays.** The named stories are right (looked at: `thread-skills`, `welcome`), because
the app's font makes them fit. Elsewhere Kit's markdown can still break "/|tmp": joiners in its source would reach Find
and Copy, and its line breaking is not open to a caller. It needs a change in Kit.

**A turn stopped in the middle of its text** has no Retry in sight after a restart (it is there on hover). Looked for in
what is stored: the part that had come is saved as an ordinary reply (`InferenceRunner::take_output`), the message's
metadata has no mark, and a missing usage row proves nothing, as some providers send none. A stop during a tool call and
a failed turn are known. No schema change is needed to know it from now on: a mark in the message's own JSON or in a side
file, for new turns. That is more than this checkpoint: the user's to say.

**Left**
- A subagent's row in the conversation says a retry's error on one line, as the row is one line (CP12.1); its pane wraps it.
- CP12.9, CP12.10: the two flaws the visual check lists outside this checkpoint.

**Tests:** `cargo test -p athena`: 1418 passed, 6 ignored. `athena_core`, `athena_runtime`, `athena-acp`: all passed.
`cargo build --workspace --locked`: clean. `scripts/native/check.ps1`: all ok; `a11y-check.ps1`: ok. The same 80 images as in the
visual check, no other, are accepted. Looked at after the fixes, in one theme each: `thread-tools-long`, `thread-header`,
`thread-edit`, `thread-background`, `thread-live`, `thread-tools-command`, `thread-tools-lookup`, `thread-edge`, `thread-now`,
`panel-subagent`, `composer-asks`, `middle-truncate`. No live check with a model was run.

### After the review: a stopped turn keeps its Retry after a restart (Opus 5.6, 2026-12-26)

The user chose the mark. `athena_core::stopped` writes `stopped-turns.json` in the data folder: per thread, the message id of the last typed prompt of each turn that was stopped (`TurnRun::ending`, on a blocking thread). The history page
marks that turn's footer as a stopped one, so its Retry is in sight; the conversation and `sessions.db` are not touched.

- An id, not a row: a cut, an undo or a compaction moves rows, and an id that is gone names nothing. A retry and an edit store a new prompt, so the mark does not follow them. Ids no longer in the thread go when its next turn ends.
- A branch gets the marks of the messages it starts with; deleting the thread, also from an editor, removes them.
- Stopped before its prompt was stored: nothing is marked (the turn before is not the stopped one). A turn that background work started has no Retry and no mark.
- Turns stopped before v0.5.15 have no mark: their Retry shows on hover.

Tests: `stopped.rs` (the file, a branch, a retry, a damaged file), `a_stopped_turn_is_known_after_a_restart_until_it_is_retried` (a real turn, a second core on the same folder, a branch, a retry, a delete),
`a_stopped_turns_footer_keeps_its_mark` (the page). `athena`: 1434 passed; `athena_core`: 482; `athena-acp`: all; `check.ps1` and `native-thread-check.ps1`: ok, no image changed.

## CP12.9 — The message box

Model: Sonnet 5.6, effort high (subagent)

### What changed

1. **Model picker** (18): "Favourites" (a star on each row) and "Recent" (the last 5) on top, then the others under their provider's name; no model twice. The endpoint's readable name (`llm/discovery.rs`, `core/settings.rs`), the id in
   the tooltip and found by the search. Kept in `native-ui.json` (`models`). The same list serves a subagent's model and Settings. The panel is as tall as its rows (51), keeps that height while searched, and stays inside a narrow window.
2. **`/`** (16): "Commands", then "Skills" (used last first); no "[what to do with it]" in the list (the ghost hint after a pick stays). A search is one list, best match first.
3. **`@`** (17): an icon and a plain note for each kind.
4. **Edges** (19, 47): attachments, text, hint and the paperclip's sign start at `TEXT_EDGE` (18 px), also in the subagent's box. The hint (20) is drawn by the composer and ends in an ellipsis (Kit's placeholder cut mid-word).
   Queued messages (49): the buttons are under each message, at its right edge, as in t3code's `QueuedRunsControl.tsx`.
5. **Permissions** (50): a list of the modes, each with its name and one line; arrows and Enter as before.
6. **Narrow model name** (51): loses the provider's part, then the effort, then is cut in the middle keeping its end (`design::middle_truncate::ModelName`).
7. **Long change** (48): one line under it ("Showing 8 of 70 lines", or "Showing the first 8 lines" when only the beginning is kept), "Open whole change" ("Show more" for a kept beginning) opens it in place in a box that scrolls.
   Lines wrap (the 280 px "&m…"). Backticks in "Agent says" and "Flagged" mark code.

**Left by earlier checkpoints:** a click on Send keeps the keyboard in the box, and Stop does nothing for half a second after a send (the thread's box; the subagent's had both). "Auto" stays at 352 px. In the narrow pane "Deny" no
longer goes over the card's edge (a pair of buttons that does not fit wraps) and the header's time gives way to the subagent's name. **Model in the two boxes:** both now write it as t3code's `ComposerControl` does (foreground at 80 %,
medium, the effort muted); the thread's keeps its sign because it is a button, the subagent's line is not one.

Also found: Escape did not close the picker after a click on a star (fixed).

### Tests

See below the snapshot list. New: the model arrangement and short names (`data.rs`, `middle_truncate.rs`, `ui_state.rs`), picker favourites, `/` headings, the permissions list, the change's count and backticks, double click on Send, the
edges at two widths. New story states: `composer-menus` `model-picker-kept`, `model-picker-narrow`, `mode-menu-narrow`; `composer-mentions` `at-kinds`; `composer-commands` `slash-all`; `composer-asks` `edit-long`, `edit-whole`.
`testing.rs` treats `suggest-list` and `approval-diff` as scrolling lists.

`cargo test -p athena`: 1426 passed, 6 ignored. `athena_llm`, `athena_core`, `athena-acp`: passed. `cargo build --workspace --locked`: clean. `scripts/native/check.ps1`: build, tests, names and docs ok; snapshots differ
(below). No live check with a model, and `a11y-check.ps1` was not run.

### Snapshot differences (not accepted)

38 images, each as `target\claude\snapshots\<name>.diff.png` and `.actual.png`, both themes (`-t3-light`, `-t3-dark`):

- New or taller states: `composer`, `composer-queue` (taller: the buttons' row), `composer-menus`, `composer-mentions`, `composer-commands`, `composer-asks` (wider and taller).
- The box's left edge, the hint, the model chip's colour: `composer-new`, `composer-drop`, `composer-skills`, `composer-agents`, `composer-attachments`, `composer-reason`, `composer-subagent-asks`, `composer-models`,
  `app-frame-tabs`, `app-details-over`, `thread-edit`.
- `panel-subagent`, `panel-subagents-narrow` (the model line, the edges, the approval's buttons and lines, the header).

None was looked at by the implementer.

### For the reviewer

- "Open whole change" opens in place; the plan did not say where. The diff page was no option (out of scope, and a change that waits is not in the tree). A kept beginning says "Show more" and stays "the first N lines".
- Folded, the approval still shows 8 lines (the plan's "40 of 71" read as an example).
- Queued messages are taller by a row of buttons. The other way to one column (beside the bubbles) leaves little room in a narrow card.
- The permissions menu gives up t3code's row of icons for a list (the plan: each mode with its name and one line).
- The thread's and the subagent's model are written alike now (t3code); say if the two should differ.
- Starring a model moves it to "Favourites" while the list keeps its scroll, so the row under the pointer changes.
- `native-ui.json` gains `models`. No schema change, past messages untouched.
- The bar over a subagent's view opened in the conversation (`subagent_view.rs`) still names the model by its id: it has no model list. The pane's line has the readable name.
- Docs done here: FEATURES, GAPS 3.17, four user-guide pages. Not done: CHANGELOG, version, the window's checklist.

### Checklist for the user

1. Open the model button: star a model, close, open: it is under "Favourites"; a model you picked before is under "Recent". Search by the raw id.
2. Type `/`: "Commands", then "Skills". Type `/in`: one list. Type `@`: each kind has its own icon and note.
3. Attach a file: its chip, your text and the paperclip start on one line. Narrow the window: the empty box's hint ends in "…", and the model's name keeps its end.
4. Open Permissions: five modes, each with a line.
5. Queue two messages while a turn runs: their buttons stand under each, at the right.
6. Let the agent ask to write a long file (mode Manual): "Showing 8 of N lines", "Open whole change".
7. Double-click Send: the turn is not stopped, and you can type on.

### Visual check (Sonnet 5.6)

38 images: 32 expected, 6 unexpected. `{d,l}` is the dark and the light image.

- `composer-t3-{d,l}`: expected — text, hint and paperclip start on one column; queued buttons under each message, at the right.
- `composer-queue-t3-{d,l}`: expected — a row of buttons under each queued message.
- `composer-new-t3-{d,l}`, `composer-skills-t3-{d,l}`, `composer-agents-t3-{d,l}`, `composer-models-t3-{d,l}`: expected — the new text column; "Skills" heading without badges or "[what to do with it]"; a long model name keeps its end; the narrow hint ends in "…".
- `composer-attachments-t3-{d,l}`: expected — file rows, text and paperclip on one column.
- `composer-drop-t3-{d,l}`: expected — the same (the progress line: flaw 5).
- `composer-subagent-asks-t3-{d,l}`: expected — "Showing the first 8 lines", "Show more".
- `composer-commands-t3-{d,l}`: expected — "Commands" heading, no arguments in the list.
- `composer-reason-t3-{d,l}`: expected — "Agent says" shows code, not backticks.
- `app-frame-tabs-t3-{d,l}`, `app-details-over-t3-{d,l}`: expected.
- `thread-edit-t3-{d,l}`: expected — only the `/` list under the editor changed: "Commands", then "Skills".
- `panel-subagent-t3-{d,l}`: expected — the box's new text column; "kimi-k2.5 · High".
- `panel-subagents-narrow-t3-{d,l}`: expected — the header's time gives way to the name; change lines wrap; "Deny" is inside the card.
- `composer-asks-t3-dark`: unexpected — `edit-whole` (panel 11): "Open whole change" shows the same 8 lines as folded, with no scrollbar; only the line under the box changes ("The lines around the change are not shown.", "Show less").
- `composer-asks-t3-light`: unexpected — the same, panel 11.
- `composer-mentions-t3-dark`: unexpected — `at-kinds` (panel 5) lists only files and folders; no diff, staged, address or git row, so their icons and notes (flaw 17) are in no image.
- `composer-mentions-t3-light`: unexpected — the same, panel 5.
- `composer-menus-t3-dark`: unexpected — `model-picker-narrow` (panel 6): the rows lose the names ("A...Sonnet 5.6", "OpenAI: G...6 mini", "openrout...3.1-8b") while the effort column takes over half the picker; `mode-menu-narrow` (panel 7): the model chip is only "…odel".
- `composer-menus-t3-light`: unexpected — the same, panels 6 and 7.

End of window: also looked at the approved baselines, light and dark, of the sidebar, title bar and header,
conversation, tool cards, details card, branch and Python menus, subagent rows and list, settings and the
project dialog; against t3code's sidebar, thread, details card, model picker, `/` and permission references.
No image shows the model list of Settings open.

Named flaws: fixed where the images show it: 9 to 16, 18 to 20, 32, 33, 36, 38 to 41, 43 to 46, 49, 50. 34 is
a fade (accepted). 35: "No project" is listed only with a thread. Not or partly: 17 (not shown), 37 (flaw 4),
47 (flaw 5), 48 (flaw 1), 51 (flaw 2).

Flaws of CP12.7 to CP12.9:

1. "Open whole change" shows nothing more: the box stays capped at `COMMAND_MAX` (160 px, `composer/panel.rs`), which holds the folded 8 lines (`composer-asks` 11).
2. Narrow model picker and chip (`composer-menus` 6, 7; flaw 51): see above. Also the picker keeps empty room under four models (panel 1), and rows under "OpenRouter" still begin "openrouter/".
3. The `at-kinds` story shows no kinds: the fixture completes paths only (`gallery/composer.rs`, `model/backend.rs` `complete_path`).
4. The approval card breaks a path after the drive's colon: "the file C:" / "\Users\someone\…" (`composer-reason`).
5. "Copying 2 files" and its bar start 3 px left of the text and paperclip, and the bar ends 4 px short of Send's edge (`composer-drop` 1).
6. Narrow subagent pane: the question's answer field loses its bottom edge above "Skip"/"Send" (`panel-subagents-narrow` 4, also before); the approval's buttons take three rows, "Deny" alone (5); the hint "Send a message to decline and redirect" wraps to two lines.
7. The `/` list cuts its last row in half, with no fade or scrollbar (`composer-commands`, "/model"); t3code fades it.
8. A long queued message's "…" stands after a gap (`composer-queue`, also before).
9. The same gap in a message's file chip at a narrow width: "a-very-long-name-of...    1 GB" (`thread-files` 3).
10. File rows' ✕ ends about 13 px inside Send's edge; narrow, the cut name loses its extension (`composer-attachments`, also before).
11. The approval's buttons end about 4 px right of the change box above them (`composer-asks` 10).

For later checkpoints:

- CP12.10: in `/`, /compact, /settings and /model carry a Mac ⌘, and /context, /diff and /memory one bar chart.
- CP12.11: Settings' close button lies on the scrolling cards (`settings` 2, 6); the Python scope row "Subproject" cuts its text ("you're current...", `python-selector` 10); "also deletes the 1 later turn after this message" (`thread-timeline` 4).
- CP12.12: the to-do list is raw JSON (flaw 42, `thread-tools-agent` 4).
- CP12.14: a wide table is cut at the right with no fade ("Main are", `thread` 4); a narrow header's branch reads "…er" (`thread-header` 2); the `sidebar-waiting` story cuts off the thread under "No project"; no story opens Settings' model list.

### Review (Opus 5.6)

Read whole: the diff and the code around it; `/code-review medium` run on it (9 findings, all right, all fixed). main had not moved: nothing to merge.

**The steps, with their evidence**

1. Model picker: right after fixes 2, 4 and 5. Tests `the_picker_keeps_favourites_and_recent_picks_on_top`, `a_kept_model_names_its_provider`, `favourites_and_recent_picks_stand...` (`data.rs`); images `composer-menus` 5 and 6, `settings` 13 and 14 (new).
   A damaged or older `native-ui.json` gives an empty memory (`ui_state.rs`); a kept model whose provider is gone is skipped and comes back with it.
2. `/`: right. `a_bare_slash_lists_commands_then_skills_under_headings`; `composer-commands` 4.
3. `@`: right. `composer-mentions` 5 now has every kind the core gives, with its icon and note.
4. Edges: `the_attachments_the_hint_and_the_paperclip_start_on_one_line`; the copy line and the file rows' ✕ were off (fixed).
5. Permissions: right; `composer-menus` 3 and 7. It was cut off in a low window (fixed).
6. Narrow names: the chip and the picker's rows lost the name (fixed).
7. Long change: "Open whole change" showed nothing more (fixed).

Flaws: 16, 17, 18, 19, 20, 47, 48, 49, 50, 51 are done, each in the images above or `composer-queue` (49), `composer-attachments` (19, 47) and `composer` 7 (20).

**Fixed**

1. The second click of a double click on Send left the keyboard on Stop. It goes back to the message box.
2. A star rearranged the open list, so a second click could pick or star another model (the implementer's open question). An open list, also in Settings, keeps the order it opened with; the star itself changes at once.
3. A subagent's cut change said "Showing the first N lines" with all it has on show, though its **middle** is what is missing. It now says "Part of this change is left out".
4. A model under "Favourites" or "Recent" did not say whose it is. The provider stands at the right; in a narrow picker only when two have the same name.
5. The picker kept the height it had while the models were still being read.
6. "Open whole change": the box grows to 40 % of the window (at most 384 px), scrolls, and fades where it goes on. A huge change opens 300 lines at a time.
7. The next request took over the scroll place of the last one's change.
8. The permissions menu and the picker stay under the title bar of a low window and scroll.
9. The visual check's flaws: 2 (a narrower effort column headed "Effort"; rows lose the provider's part first; "openrouter/auto" under OpenRouter is "auto"; the model keeps 112 px of the footer before a long mode name is cut), 3, 4 (paths in the
   reason and the details stay whole, flaw 37), 5, 6 (the answer field is outside what scrolls), 7 (the `/`, `@`, model and Settings lists fade: `design::scroll::edges`), 9 and 10 (file names are cut in the middle), 11.
10. The bar in place of a subagent's message box names the model as the lists do. The approval's and Settings' list rows were drawn over the box's border.

**What stays, and why**

- Flaw 2, the empty room under four models: the picker is as tall as the effort list beside them.
- Flaw 6, the approval's buttons in three rows and the hint in two lines at 280 px: four buttons and that sentence do not fit otherwise; nothing is cut. In the pane the buttons keep 8 px to the edge, or "Always allow" would need a fourth row.
- Flaw 8, the gap before the "…" of a long queued message: hidden, wider lines of the same text set the bubble's width. No text is lost.
- A provider's name of its own in a model's readable name ("Anthropic: …") stays where there is room: it is the endpoint's name for it.

**The user's answers (2026-12-26):** a folded approval keeps 8 lines; "Open whole change" opens in place, inside the approval card; a queued message's buttons stay under it, as in t3code.

**Tests:** `cargo test -p athena`: 1433 passed, 6 ignored; `athena_core`, `athena_llm`, `athena-acp`: passed. `cargo build --workspace --locked`: clean. `scripts/native/check.ps1`: all ok; `a11y-check.ps1`, `native-approval-check.ps1`, `native-thread-check.ps1`, `native-subagents-check.ps1` (mock model): ok. 42 images accepted: the visual check's 38, `thread-files` (file names cut in the middle) and `settings` (the two new states).

## Window 3 (v0.5.15): checklist for the user

CP12.7, CP12.8 and CP12.9 together, in the real app with a real model. It replaces the three lists above.

Sidebar and title bar:

1. Point at a row, open a thread, pin one: the pointed row is faint, the open one stronger. Times and marks end where the folders' arrows do. Project signs have two letters; "No project" has a speech bubble, there and in the title bar.
2. Make the sidebar as narrow as it goes: a pinned thread with subagents still shows a few letters of its title. Open more tabs than fit: the cut one fades at the edge.
3. The title bar no longer names the model. A count of `-0` is grey. Titles, buttons and menu rows are a little heavier than the answers.
4. **Settings ▸ General**: the chosen part of a choice stands out. Switch to Ayu Light: the yellow and grey texts are readable.

The conversation:

5. Point at a turn's last answer: Copy, Retry, Branch and the time show, and nothing moves. Rest on the time: the tokens. `Tab` reaches them.
6. Stop a turn in the middle of its text: **Retry** stays in sight. Close Athena, start it, open the thread: it is still there. Press it, let the turn end, restart: it shows only on hover. (A turn stopped before this version shows it only on hover.)
7. Make the window narrow and press the details button in the title bar: the card opens over the conversation. `Esc` or a click elsewhere closes it. Its Python row has the name and version first.
8. Switch between two long threads: no empty page.
9. Open a command's card: the command is there once, the folder only if it is another one. Open a read file: line numbers in a column.
10. Edit a sent message: the text stays where it was, "Cancel" and "Send" are under it.
11. `/compact`: one line, which says when it is done. Switch to a branch that would overwrite a change: a sentence, with git's words under **Details**.

The message box:

12. Open the model button and star a model: no row moves. Close and open: it is under "Favourites" with its provider's name; one you picked is under "Recent". Search by the full name. **Settings ▸ Models ▸ Default model** has the same list.
13. Type `/`: "Commands", then "Skills"; the list fades where it goes on. Type `/in`: one list. Type `@`: each kind has its icon and a note.
14. Attach a file: its row, your text and the paperclip start on one line, and its ✕ is over Send. Narrow the window: the hint ends in "…", the file keeps its ending and the model the end of its name.
15. Open the permissions menu: five modes, each with a line on what it asks. Make the window as low as it goes: the menu scrolls and is not cut.
16. Queue two messages while a turn runs: their buttons are under each, at the right.
17. In **Manual**, ask for a new file of 100 lines: "Showing 8 of 100 lines". **Open whole change**: the box grows and scrolls to the last line; **Show less** folds it. Answer it.
18. Double-click Send: the turn is not stopped, and you can type on.
19. Open a subagent in the right panel at its narrowest and let it ask something: the answer field is whole and nothing is cut without an ellipsis.

How it looks:

20. Go through 5, 7, 12, 14 and 17 in both themes, with the window at its narrowest: nothing is cut without an ellipsis or a fade, overlaps or is out of line.

## CP12.10 — The new-thread screen, the palette, menus

Model: Sonnet 5.6, effort medium (subagent)

### What changed

1. **New thread** (`thread/new_thread.rs`): a row under the message box with the folder (left, a list of the projects and "No project"; what was typed goes with the thread unless the target already has a draft) and the branch (right, the
   branch list of CP11.3, now about a thread's or a project's folder: `branch_menu::Place`). The mode stays in the box. The title bar has the details button there when the project has a folder; it opens a card with "Open in", the branch and Changes (not clickable: the diff tab is a thread's), over the screen, never by itself. `Ctrl+O` opens the folder.
   New calls: `Core::switch_folder_branch` / `create_folder_branch` (refused while a thread runs in the folder's work tree), `Backend::draft_place`, `*_project_branch*`, `open_draft_folder`.
2. **Palette** (21, 52): every command has its own icon and other words (`keymap::CommandDef`; a query word matches the start of one); "New thread in <project>" is first, neither palette command is listed; before typing: that entry, "Recent threads" (5), "More actions", "Projects" (`palette::arrange`); a line of keys at the bottom.
3. **Menus** (22): `design::menu::ICON_GAP` (8 px, was GPUI Kit's 4) in `kit_menu` and the palette; label rows are one row high; shortcuts stand at the right edge (as before).

### Tests

New: `palette.rs` (own icons, other words, the order before typing), `new_thread_tests.rs` (the row at two widths, No project, the folder list and the draft going along, the branch list and a checkout, the card only from its button), `git` refusal for a folder (`removal_tests.rs`). Stories: `new-thread` (repository, no-repository, branches, card), `palette` (two more states).

Results: `cargo test -p athena` 1444 passed, 6 ignored; `cargo test -p athena_core` 482 passed, 2 ignored; `cargo build --workspace --locked` ok. `scripts/native/check.ps1`: names and docs ok, fails on the snapshots below only. `athena-acp` tests not run (the core changes only add calls). While two test runs overlapped by my mistake, two timing tests in `athena_core` (`wake::tests`) failed once; both pass alone.

### Snapshot differences (not accepted)

All under the worktree; 15 in the last run.

- `target/claude/snapshots/context-menus-t3-light.diff.png` / `.actual.png`, `target/claude/snapshots/context-menus-t3-dark.diff.png` / `.actual.png`: wider icon gap (menus are wider).
- `target/claude/snapshots/tree-menus-t3-light.diff.png` / `.actual.png`, `target/claude/snapshots/tree-menus-t3-dark.diff.png` / `.actual.png`: the same gap.
- `target/claude/snapshots/palette-t3-light.diff.png` / `.actual.png`, `target/claude/snapshots/palette-t3-dark.diff.png` / `.actual.png`: icons, order, key line, two new states (other-word, actions).
- `target/claude/snapshots/sidebar-remove-t3-light.diff.png` / `.actual.png`, `target/claude/snapshots/sidebar-remove-t3-dark.diff.png` / `.actual.png`: likely the menu gap; to be confirmed by eye.
- `target/claude/snapshots/thread-details-t3-light.diff.png` / `.actual.png`, `target/claude/snapshots/thread-details-t3-dark.diff.png` / `.actual.png`: likely the menu gap; to be confirmed by eye.
- `target/claude/snapshots/panel-folders-t3-light.diff.png` / `.actual.png`, `target/claude/snapshots/panel-folders-t3-dark.diff.png` / `.actual.png`: likely the menu gap; to be confirmed by eye.
- New, no baseline: `target/claude/snapshots/new-thread-t3-light.actual.png`, `target/claude/snapshots/new-thread-t3-dark.actual.png`.
- `target/claude/snapshots/thread-find-t3-dark.diff.png` / `.actual.png`: differed in the last of two full runs only, with no change between them that reaches that story. Looks unsteady, not from this checkpoint.

### For the reviewer

- "The details card opens from its button": read as never open by itself on the new-thread screen, also where there is room beside the box (t3code's screenshot has it open). It is drawn over the screen until Esc, a press elsewhere or the button.
- "New thread in ..." is read as the one entry named after the project (t3code's first row); no sub-page "New thread in..." was built, the Projects group does that.
- Before typing only 5 threads are listed (the rest are found by typing), and the other actions come after them under "More actions".
- The card has no Push and no Python row (both need a thread); Changes cannot be clicked.
- Attachments are not carried when the folder is picked (the composer is made anew); typed text and chips are.
- Send is not blocked while a checkout from the row runs (the thread's branch row has the same gap).
- The branch is read on opening, on window activation and after a switch, not after another thread's turn.
- `thread-find-t3-dark`: see above.
- The window checklist, CHANGELOG and version are not done (CP12.11 ends the window).

### Checklist for the user

1. `Ctrl+N` in a project with git: under the message box, the project at the left and the branch at the right.
2. Type a few words, click the project, pick another: the words stay.
3. Click the branch, pick another: it changes. With a change that would be overwritten: a toast says what to do.
4. Press the details button in the title bar: "Open in", branch, Changes. `Esc` closes it.
5. `Ctrl+K`: "New thread in ..." first, then five threads; each action has its own icon; the keys at the bottom. Type `dark`: **Cycle theme**.
6. Right-click a thread, and open the details card's editor menu: a clear gap between icon and word.

### Visual check (Sonnet 5.6)

12 expected, 3 unexpected.

- `context-menus-t3-light`: expected — wider icon-to-word gap, menus wider; rows, order, separators unchanged.
- `context-menus-t3-dark`: expected — the same.
- `tree-menus-t3-light`: expected — the same gap in all four menus.
- `tree-menus-t3-dark`: expected — the same.
- `palette-t3-light`: unexpected — "Cycle theme" (first, fourth and fifth states) and "Show project files" (fifth, bottom) have an empty icon slot; CP12.10 step 2 asks for an icon on each action. Likely cause: `SunMoon` and `FolderTree` are not in `ExtraIcons` (`design/icons.rs`); they are named in the `command!` table without `IconName::`. Other names there may be hidden the same way (not all seen in these states). The rest (order, key line, new states) is as described.
- `palette-t3-dark`: unexpected — the same two blank icons.
- `sidebar-remove-t3-light`: expected — only the two project menus changed (gap); both dialogs unchanged.
- `sidebar-remove-t3-dark`: expected — the same.
- `thread-details-t3-light`: expected — only the "Open in" lists differ (gap); the cards are unchanged.
- `thread-details-t3-dark`: expected — the same.
- `panel-folders-t3-light`: expected — folder menus' check-to-name gap wider; the two-path menu a little wider.
- `panel-folders-t3-dark`: expected — the same.
- `new-thread-t3-light`: expected — folder left and branch right under the box, mode in the box, card from the title-bar button with "Open in", branch, Changes. Note: the third state's branch list checks "main" while the row and card say "master" (likely fixture data); the list covers the box's model and Send buttons while open.
- `new-thread-t3-dark`: expected — the same.
- `thread-find-t3-dark`: unexpected — first state only: "6 of 6" (baseline "1 of 6"), scrolled to the end, no current-match highlight in view and no "Scroll to end". A different find/scroll state, not pixel noise; as it differed in one of two runs, it looks like timing in the story rather than a change from this checkpoint (not proven).

### Review (Sonnet 5.6)

`/code-review high` ran, and a pass by hand over the changed code. `main` had not moved.

Fixed:

1. **Seven palette actions had a blank icon** (Cycle theme, Show project files, both text size steps, Find in thread,
   Next and Previous tab): not in `ExtraIcons`, and the bundling test could not see names written in the command
   table. Added, and `every_icon_the_app_names_is_bundled` now loads each command's icon.
2. **A folder pick lost the attachments, the mode, the effort and the agent** (the composer is made anew).
   `ComposerModel::hand_over` / `take_over` carry them; an agent the other project has not got is dropped. A pick is
   ignored while a first message is on its way or a file is still being read.
3. **Send was not held during a checkout from the row**, so the first message could run in a folder that was
   changing. `NewThreadEvent::CheckingOut` holds it, and the folder button is disabled meanwhile.
4. The row kept the old folder after the project's folders were edited; it is read again. An older read can no
   longer land over a newer one.
5. A refusal git has no sentence for said "see under Details" in a toast, which has none: it says git's words. A
   failed create says so.
6. A project's name alone found "New thread in ..." and put it above the thread of that name, under Enter.
7. `set_lane_shift` had lost its doc comment to `set_under`.
8. The story's row said `master` and its branch list `main`: both `main`.
9. `thread-find` was unsteady on its own (this checkpoint did not touch it): the search could answer before the
   history was in and chose the last match. The story asks again once it is loaded; six runs match the baselines.

The open doubts:

- The card opens from its button only: kept, it is what step 1 says.
- No Push and no Python row in that card: kept, both belong to a thread.
- "Show all actions" not listed: right, it is the palette itself; `Ctrl+Shift+P` still opens it.
- The two `wake` tests: pass in a run on their own; nothing here reaches waking.
- The branch is not read again after another thread's turn: kept, window activation and a switch read it.

Left:

- A thread's own branch row still does not hold Send (older than this checkpoint; `GAPS.md` 3.19).
- A checkout that fails after you have left the screen says nothing.

Done criteria: (1) `new_thread_tests.rs` and the `new-thread` story, both themes; the mode chip is inside the box.
(2) `palette.rs` tests (own icon, other words, the order before typing), the icon test, the `palette` story; flaws 21
and 52. (3) one `ICON_GAP` for the menus and the palette (the composer's and branch lists had 8 px already), rows of
`menu::SMALL`, the shortcut at the right edge; `context-menus` and `tree-menus`; flaw 22.

Baselines accepted: the 12 the visual check called expected or that fix 1 changed, and the two of `new-thread`.

Results after the review: `cargo test -p athena` 1449 passed, 6 ignored; `cargo test -p athena_core` 482 passed,
2 ignored; `cargo test -p athena-acp` 162 passed; `cargo build --workspace --locked` ok; `scripts/native/check.ps1` all ok.

## CP12.11 — Settings, Usage, Files, dialogs and wording

Model: Sonnet 5.6, effort high (subagent)

### What changed

1. **Settings' frame** (53, 54, 61): the page's title stands above the part that scrolls (`settings/render.rs`); title, group headings and cards share one left edge (the headings' 4 px went); a field's box adds no padding to GPUI Kit's own 10 px, so text starts 11 px in as in the project dialog (`design/field.rs`, which the dialog's name uses too). The list is in four groups, **App, Models, Agent, Data** (`settings::Group`; `Section::ALL` is in that order, so the arrow keys follow it), with `scroll::edges` fading where more lies.
2. **Rows** (56, 58, 62, 63, 23): a group has `about`, a line under its title, for the tools' note, "when memory changes count", what applying does, the folders' and agents' explanations. Toolsets are described in words (`athena_core::toolsets`), their tool names in the tooltip and the search. Skill folders stand after the skills. No "Make default" on the default. A row's children (an endpoint's form) stand apart from its own lines.
3. **Destructive actions** (55): no red button on a row (`Look::Danger` is gone). Red only in the question, and only for what cannot be undone: archiving a skill, the Recycle Bin and "Always allow" are not red.
4. **One question** (64, 65): `design/confirm.rs`, title, what is lost, Cancel and the verb at the right. Settings and the sidebar show it over a scrim; the Diff and Files bars, the branch list, "Retry from here" and "Send anyway" show the same body in their own place. The project dialog says an error under its field (name, picture, folders) and marks the name field.
5. **Staging and Memory** (57, 59): `athena_core::staging::title` names a write ("Change to the skill release-checklist", "Two changes to memory"); the staged diff names each file in one line instead of git's `---`/`+++`/`@@` (`settings/athena/diff.rs`). A long memory entry is its own title, once. A blocked entry says why and what to change (`athena_core::memory::why_blocked`); a refused save says the same (`memory::in_words`). The messages the model reads are unchanged.
6. **Usage** (60): the six figures in a grid of 6, 3, 2 or 1 columns ("Rate limited" also at 0); "Try again" when the report cannot be read; a share bar is as wide as its share.
7. **Files** (66): the viewer leaves out the newline a file ends with (no numbered empty line); "·" between the facts; a skill's header is a small table, in Settings and in the Files tab (as written when it holds nested values).
8. **Wording** (67): `athena_core::words` (`plural`, `word`, `spelled`, `list`) replaces the hand-made plurals; "(s)" and curly quotes are gone from the app's and the core's text, "Colour" in the project menu. `wording_tests.rs` reads the string literals and fails on either.
9. **Flaw 68**: a labelled button grows with a larger interface text (padding and height); the welcome page's bottom row stands on the page's edges, also when it wraps.

Docs: `docs/user/` (settings, memory, skills, projects-and-threads), `FEATURES.md`, `docs/native-ui/README.md` (the two design modules), `GAPS.md` 3.33. The `athena` skill's facts did not change.

### Tests

New: `settings/tests.rs` (the title stays and the left edge, a field's inset, the groups, explanations as lines, the dialog's buttons, the usage grid and "Try again"), `sidebar/tests.rs` (the name's error), `wording_tests.rs`, `athena_core` `words`, `staging` titles, `memory::in_words`, the diff's lines, `frontmatter_table`. Changed with the behaviour: the athena page tests (explanations, wrapped entry, table), the usage test ("Rate limited" at 0), the file view's Select all and Copy (without the final newline), the bright-colour list (the name field's red edge), `athena-acp` ("0 folders").

Results: `cargo test -p athena` 1459 passed, 6 ignored; `athena_core` 486 passed, 2 ignored; `athena_tools` 539 passed, 3 ignored; `athena-acp` 162 passed; `cargo build --workspace --locked` ok. `scripts/native/check.ps1`: build, tests, names and docs ok; fails on the snapshots below only. `athena_runtime` tests not run (the tools change only adds a method).

### Snapshot differences (not accepted)

50 images (25 stories, both themes), all under the worktree. For each: `target/claude/snapshots/NAME-t3-light.diff.png` / `.actual.png` and `NAME-t3-dark.diff.png` / `.actual.png`. No new stories, no new states.

- `settings`: the frame: title in place, groups, one left edge, explanations as lines, no "Make default" on the default: `target/claude/snapshots/settings-t3-light.diff.png`, `target/claude/snapshots/settings-t3-light.actual.png`, `target/claude/snapshots/settings-t3-dark.diff.png`, `target/claude/snapshots/settings-t3-dark.actual.png`.
- `settings-modal`: the frame, in the modal over the app: `target/claude/snapshots/settings-modal-t3-light.diff.png`, `target/claude/snapshots/settings-modal-t3-light.actual.png`, `target/claude/snapshots/settings-modal-t3-dark.diff.png`, `target/claude/snapshots/settings-modal-t3-dark.actual.png`.
- `settings-modal-narrow`: the frame in a narrow window: `target/claude/snapshots/settings-modal-narrow-t3-light.diff.png`, `target/claude/snapshots/settings-modal-narrow-t3-light.actual.png`, `target/claude/snapshots/settings-modal-narrow-t3-dark.diff.png`, `target/claude/snapshots/settings-modal-narrow-t3-dark.actual.png`.
- `settings-updates`: the frame: `target/claude/snapshots/settings-updates-t3-light.diff.png`, `target/claude/snapshots/settings-updates-t3-light.actual.png`, `target/claude/snapshots/settings-updates-t3-dark.diff.png`, `target/claude/snapshots/settings-updates-t3-dark.actual.png`.
- `settings-import`: the frame: `target/claude/snapshots/settings-import-t3-light.diff.png`, `target/claude/snapshots/settings-import-t3-light.actual.png`, `target/claude/snapshots/settings-import-t3-dark.diff.png`, `target/claude/snapshots/settings-import-t3-dark.actual.png`.
- `usage`: the grid of six, the share bars: `target/claude/snapshots/usage-t3-light.diff.png`, `target/claude/snapshots/usage-t3-light.actual.png`, `target/claude/snapshots/usage-t3-dark.diff.png`, `target/claude/snapshots/usage-t3-dark.actual.png`.
- `athena-memory`: long entry once, blocked reason, explanation as a line, quiet Delete: `target/claude/snapshots/athena-memory-t3-light.diff.png`, `target/claude/snapshots/athena-memory-t3-light.actual.png`, `target/claude/snapshots/athena-memory-t3-dark.diff.png`, `target/claude/snapshots/athena-memory-t3-dark.actual.png`.
- `athena-skills`: folders below the skills, the header table, quiet Archive: `target/claude/snapshots/athena-skills-t3-light.diff.png`, `target/claude/snapshots/athena-skills-t3-light.actual.png`, `target/claude/snapshots/athena-skills-t3-dark.diff.png`, `target/claude/snapshots/athena-skills-t3-dark.actual.png`.
- `athena-agents`: explanations as lines: `target/claude/snapshots/athena-agents-t3-light.diff.png`, `target/claude/snapshots/athena-agents-t3-light.actual.png`, `target/claude/snapshots/athena-agents-t3-dark.diff.png`, `target/claude/snapshots/athena-agents-t3-dark.actual.png`.
- `athena-staging`: names in words, the diff's file line, no hole above "What applying does": `target/claude/snapshots/athena-staging-t3-light.diff.png`, `target/claude/snapshots/athena-staging-t3-light.actual.png`, `target/claude/snapshots/athena-staging-t3-dark.diff.png`, `target/claude/snapshots/athena-staging-t3-dark.actual.png`.
- `athena-learned`: the frame: `target/claude/snapshots/athena-learned-t3-light.diff.png`, `target/claude/snapshots/athena-learned-t3-light.actual.png`, `target/claude/snapshots/athena-learned-t3-dark.diff.png`, `target/claude/snapshots/athena-learned-t3-dark.actual.png`.
- `project-dialog`: the field box and the error under it; 4 px taller: `target/claude/snapshots/project-dialog-t3-light.diff.png`, `target/claude/snapshots/project-dialog-t3-light.actual.png`, `target/claude/snapshots/project-dialog-t3-dark.diff.png`, `target/claude/snapshots/project-dialog-t3-dark.actual.png`.
- `sidebar-more`: "Colour" and the shared dialog: `target/claude/snapshots/sidebar-more-t3-light.diff.png`, `target/claude/snapshots/sidebar-more-t3-light.actual.png`, `target/claude/snapshots/sidebar-more-t3-dark.diff.png`, `target/claude/snapshots/sidebar-more-t3-dark.actual.png`.
- `sidebar-remove`: the shared dialog: `target/claude/snapshots/sidebar-remove-t3-light.diff.png`, `target/claude/snapshots/sidebar-remove-t3-light.actual.png`, `target/claude/snapshots/sidebar-remove-t3-dark.diff.png`, `target/claude/snapshots/sidebar-remove-t3-dark.actual.png`.
- `welcome`: flaws 23 and 68: `target/claude/snapshots/welcome-t3-light.diff.png`, `target/claude/snapshots/welcome-t3-light.actual.png`, `target/claude/snapshots/welcome-t3-dark.diff.png`, `target/claude/snapshots/welcome-t3-dark.actual.png`.
- `branch-selector`: the force-delete question: `target/claude/snapshots/branch-selector-t3-light.diff.png`, `target/claude/snapshots/branch-selector-t3-light.actual.png`, `target/claude/snapshots/branch-selector-t3-dark.diff.png`, `target/claude/snapshots/branch-selector-t3-dark.actual.png`.
- `thread-timeline`: the retry question: `target/claude/snapshots/thread-timeline-t3-light.diff.png`, `target/claude/snapshots/thread-timeline-t3-light.actual.png`, `target/claude/snapshots/thread-timeline-t3-dark.diff.png`, `target/claude/snapshots/thread-timeline-t3-dark.actual.png`.
- `thread-edit`: the "Send anyway?" question: `target/claude/snapshots/thread-edit-t3-light.diff.png`, `target/claude/snapshots/thread-edit-t3-light.actual.png`, `target/claude/snapshots/thread-edit-t3-dark.diff.png`, `target/claude/snapshots/thread-edit-t3-dark.actual.png`.
- `thread-tools-agent`: likely the wording changes; to be confirmed by eye: `target/claude/snapshots/thread-tools-agent-t3-light.diff.png`, `target/claude/snapshots/thread-tools-agent-t3-light.actual.png`, `target/claude/snapshots/thread-tools-agent-t3-dark.diff.png`, `target/claude/snapshots/thread-tools-agent-t3-dark.actual.png`.
- `composer-asks`: "Always allow" no longer red: `target/claude/snapshots/composer-asks-t3-light.diff.png`, `target/claude/snapshots/composer-asks-t3-light.actual.png`, `target/claude/snapshots/composer-asks-t3-dark.diff.png`, `target/claude/snapshots/composer-asks-t3-dark.actual.png`.
- `composer-models`: likely the straight quotes: `target/claude/snapshots/composer-models-t3-light.diff.png`, `target/claude/snapshots/composer-models-t3-light.actual.png`, `target/claude/snapshots/composer-models-t3-dark.diff.png`, `target/claude/snapshots/composer-models-t3-dark.actual.png`.
- `panel-diff`: the confirm bar: `target/claude/snapshots/panel-diff-t3-light.diff.png`, `target/claude/snapshots/panel-diff-t3-light.actual.png`, `target/claude/snapshots/panel-diff-t3-dark.diff.png`, `target/claude/snapshots/panel-diff-t3-dark.actual.png`.
- `panel-files`: the ask bar, the "·" line, no numbered empty line: `target/claude/snapshots/panel-files-t3-light.diff.png`, `target/claude/snapshots/panel-files-t3-light.actual.png`, `target/claude/snapshots/panel-files-t3-dark.diff.png`, `target/claude/snapshots/panel-files-t3-dark.actual.png`.
- `panel-files-edit`: the same: `target/claude/snapshots/panel-files-edit-t3-light.diff.png`, `target/claude/snapshots/panel-files-edit-t3-light.actual.png`, `target/claude/snapshots/panel-files-edit-t3-dark.diff.png`, `target/claude/snapshots/panel-files-edit-t3-dark.actual.png`.
- `panel-skill`: the skill's header as a table: `target/claude/snapshots/panel-skill-t3-light.diff.png`, `target/claude/snapshots/panel-skill-t3-light.actual.png`, `target/claude/snapshots/panel-skill-t3-dark.diff.png`, `target/claude/snapshots/panel-skill-t3-dark.actual.png`.

### For the reviewer

- **This ends window 4.** Per PHASES.md, the visual check, the window's checklist (CP12.10 and CP12.11) and the `CHANGELOG.md` entry are still to do; none of the version or release steps were started.
- **The inline questions are not modal dialogs.** Diff, Files, branch list, Retry and Send anyway use the dialog's body where they were, so what is asked about stays in sight. The composer's "Always allow" keeps the panel's own design; only its colour changed.
- **The red accept button is outlined red text**, not a red fill: white on the fill is under 4.5:1 for button text (the reason "Retry anyway" was outlined since CP8.4). If the plan means a fill, it is one line in `design/confirm.rs`.
- "Retry anyway", "Send anyway" and "Force delete" are red (they lose turns, the reply or commits). "Remove project…" in the project dialog is a quiet button.
- The settings search reads rows only: the explanations that became lines ("When changes count", "What applying does") are no longer found by their words.
- Select all and Copy in the file view now lack the final newline; "Copy contents" still copies the file whole.
- "(s)" remains in texts the runtime and tools write (`GAPS.md` 3.33). The wording test lets through the two strings that read the model's messages.
- At an interface text above 14 px, labelled buttons are taller than icon buttons beside them.
- Seen in earlier visual checks, not in this checkpoint's list and not done: "Completed in 41s" against "Done · 41s"; the sidebar's rename field with its text on the left border; the "secondary" badge's ground almost unseen; the welcome page's "/v1" line break; the gap in a middle-cut Import path; "thread's / folder." wrapping on the drop card; "2 subagents need input" beside "Open approval"; the cut Subproject sentence in the Python list.

### Checklist for the user

1. **Settings** (`Ctrl+Alt+S`): the list has the headings App, Models, Agent, Data. Make the window low: the list fades where more lies below.
2. Open **Providers** or **General** and scroll: the title and ✕ stay. Title, headings and cards start on one line. The default endpoint has no "Make default".
3. **Tools**: one line under the heading, each tool described in words; rest on a description for the tool names.
4. **Archived threads ▸ Delete**: "Delete "…"?", Cancel then Delete (red text) at the right. No red buttons in the lists.
5. **Memory**: a long entry is shown once. Write "ignore all previous instructions" into an entry and save: the refusal says what to do.
6. **Usage**: the six figures fill their rows at any window width.
7. Files tab: open a text file (no empty last line number) and a `SKILL.md` (its header is a table).
8. Right-click a project ▸ **Edit project**, clear the name, Save: the message is under the field, whose edge is red.
9. Set **Appearance ▸ Interface text** to 20: the buttons' words have room.

### Visual check (Sonnet 5.6)

46 expected, 4 unexpected (one defect: the settings list's fade covers the selected entry).

- `settings-t3-light`: unexpected — states 9 and 11, list bottom left: the selected "Archived threads" row is scrolled flush to the bottom edge and the new fade washes out its lower half (the revealed entry should stand clear of the fade). The rest is as described: title and ✕ stay, one left edge, field text inset as in the project dialog, four groups, quiet Delete, no "Make default" on the default.
- `settings-t3-dark`: unexpected — the same row, the same states.
- `settings-modal-t3-light`: expected — groups, one left edge, fade at the list's end; at 20 px the buttons have room.
- `settings-modal-t3-dark`: expected — the same.
- `settings-modal-narrow-t3-light`: expected — title, heading and card on one left edge; the rail has a rule between groups and fades at the bottom.
- `settings-modal-narrow-t3-dark`: expected — the same.
- `settings-updates-t3-light`: expected — the frame only, all six states.
- `settings-updates-t3-dark`: expected — the same.
- `settings-import-t3-light`: expected — the frame behind the dialogs; the dialogs keep their layout.
- `settings-import-t3-dark`: expected — the same.
- `usage-t3-light`: expected — six figures in three columns with no hole, "Try again" on the error state, share bars by width (1% is a dot, 5% a short bar).
- `usage-t3-dark`: expected — the same.
- `athena-memory-t3-light`: expected — the two-line entry once, the refusal says what to change, the explanation is a line, quiet Delete, red only in the question.
- `athena-memory-t3-dark`: expected — the same.
- `athena-skills-t3-light`: expected — skills first, quiet Archive, the header as a table (in Settings the "Release checklist" heading sits close under it, closer than in the Files tab).
- `athena-skills-t3-dark`: expected — the same.
- `athena-agents-t3-light`: expected — explanations as lines under the headings.
- `athena-agents-t3-dark`: expected — the same.
- `athena-staging-t3-light`: expected — names in words, one file line per diff, no hole, what applying does stands under the heading.
- `athena-staging-t3-dark`: expected — the same.
- `athena-learned-t3-light`: unexpected — both states, list bottom left: the selected "Review results" row and its icon are washed out by the fade.
- `athena-learned-t3-dark`: unexpected — the same.
- `project-dialog-t3-light`: expected — the error under the Name field, which has a red edge.
- `project-dialog-t3-dark`: expected — the same.
- `sidebar-more-t3-light`: expected — the shared dialog, Cancel then red "Delete" at the right.
- `sidebar-more-t3-dark`: expected — the same.
- `sidebar-remove-t3-light`: expected — "Colour" in both menus; the shared dialog, "Remove" not red.
- `sidebar-remove-t3-dark`: expected — the same.
- `welcome-t3-light`: expected — a gap between the "New endpoint" note and the line under it; the bottom row is on the page's edges, also wrapped.
- `welcome-t3-dark`: expected — the same.
- `branch-selector-t3-light`: expected — the force-delete question, Cancel then red "Force delete" at the right.
- `branch-selector-t3-dark`: expected — the same.
- `thread-timeline-t3-light`: expected — "Retry from here?" as title, text and buttons; "deletes the turn after this message".
- `thread-timeline-t3-dark`: expected — the same.
- `thread-edit-t3-light`: expected — "Send anyway?" with "Keep editing" then red "Send anyway" at the right.
- `thread-edit-t3-dark`: expected — the same.
- `thread-tools-agent-t3-light`: expected — only "Applied 1 change." differs.
- `thread-tools-agent-t3-dark`: expected — the same.
- `composer-asks-t3-light`: expected — only "Always allow" in its question differs: blue, not red.
- `composer-asks-t3-dark`: expected — the same.
- `composer-models-t3-light`: expected — only the straight apostrophe in "Don't start".
- `composer-models-t3-dark`: expected — the same.
- `panel-diff-t3-light`: expected — only the discard bar: title, text, Cancel then red "Discard changes".
- `panel-diff-t3-dark`: expected — the same.
- `panel-files-t3-light`: expected — "224 bytes · 12 lines", twelve numbered lines.
- `panel-files-t3-dark`: expected — the same.
- `panel-files-edit-t3-light`: expected — the Recycle Bin bar, Cancel then a blue "Move to Recycle Bin".
- `panel-files-edit-t3-dark`: expected — the same.
- `panel-skill-t3-light`: expected — the header as a Field / Value table.
- `panel-skill-t3-dark`: expected — the same.

Flaws: 23, 53, 54, 55, 57, 58, 59, 60, 62, 63, 64, 65, 66, 67 and 68 are fixed in the images. 61 is fixed (groups,
fade), with the defect above. 56 cannot be judged by eye: no story shows Settings ▸ Tools. 62: the folders group is
past the fold in every state; only "skills first" is seen.

The window's CP12.10 screens (new-thread, palette, context and tree menus, details card; accepted baselines, light and
dark): as described, palette icons all drawn, no new fault. Against t3code: the confirm dialog has a smaller title than
`alert-dialog.tsx` (`text-xl`) and no footer band.

### Review (Sonnet 5.6)

`/code-review high` ran over CP12.10's commit and this diff, and a pass by hand over the changed code. `main` had not
moved.

Fixed:

1. **The Settings list's fade covered the open section** (the visual check's defect), and the chosen search result the
   same way. `design::scroll::keep_clear` brings a row into view past the fade, on a list's first frame too; a test
   walks every section down and up a low window, and the results. A `Tools` state in the `settings` story shows flaw
   56, which no story did.
2. **A link to a line past a file's end** selected bytes outside what the view draws, which is now without the final
   newline. The jump reads the drawn text; a test that expected the removed empty line was changed.
3. **The skill header's table changed text:** it ate quotes that belong to a value, and dropped lines of a `|` or `>`
   block that start with `#` or `-`. One pair of quotes goes; a block keeps every line.
4. **A waiting write over several skills did not say it deletes any.** Its title names what is made, deleted and
   archived: "Delete the skills a and b; change the skill x".
5. **Settings' search lost the explanations** that became lines. A group's line is found again.
6. A long memory entry showed twice while edited (title and editor): the title is then its first line.
7. A skill's table stands as far from the body's first heading in Settings as in the Files tab (the visual check's
   note).
8. From CP12.10: a new-thread screen left during a checkout and opened again let **Send** run in a changing folder, and
   a refused checkout said nothing. The row is kept until git answers. The title bar's details button no longer shows
   for a folder that is not there.
9. `design/confirm.rs` named stories that do not exist.
10. "(s)" in texts only the user reads: the curator's summary, `/sandbox remove-labels`, the skills' history line.

The open doubts:

- **Diff, Files, branch, Retry and Send-anyway questions stay in place.** They are the one component: title, what is
  lost, Cancel then the verb, red by the same rule, which is what flaw 64 named. A dialog would hide what is asked
  about. Each calls what it called before; no key or default focus was tied to the old buttons. Their buttons are now
  Cancel first everywhere (Retry and Send anyway had the verb first).
- **The red button stays outlined:** white on the red fill is under 4.5:1.
- **"(s)" in what the model reads stays** (the memory tool's answer, the sandbox's notes on a command's output, the
  context pack, the review packet); `GAPS.md` 3.33.
- **Select all and Copy without the final newline:** kept, they copy what is drawn; **Copy contents** gives the file
  whole.
- **The confirm dialog's title** stays at 14 px and it has no footer band, unlike t3code's `alert-dialog.tsx`
  (`text-xl`): one title size for a dialog and for the questions in a bar was the point of flaw 64.
- `athena_runtime`'s tests had not run: they did here.

Done criteria: flaws 23 and 68 (`welcome`, `onboarding.rs`, `button.rs`), 53, 54, 61 (`settings` stories and
`settings/tests.rs`), 55 (no `Look::Danger`; the danger flags read one by one: archiving a skill and revoking an
allowed command are not red), 56, 58, 63 (`explanations_are_lines_and_nothing_is_said_twice`, the `tools` state), 57, 59
(`athena_core::staging`, `memory`, `settings/athena/diff.rs`), 60 (the usage test and story), 62
(`skill_folders_are_listed_added_switched_and_removed` asserts the order; the group is below the fold in the story),
64, 65 (`design/confirm.rs`, `sidebar/tests.rs`), 66 (`panel-files`, `panel-skill`), 67 (`wording_tests.rs`). Steps 1
to 8 of CP12.11 are those, in that order. No schema change, no new dependency, no model-read message changed; views call
`athena_core` only.

The 50 snapshot differences are accepted: the visual check's expected ones, and `settings` (now with the `Tools` state),
`athena-learned` and `athena-skills`, looked at again after the fixes (the chosen entry stands clear of the fade).

## Window 4 (v0.5.17): checklist for the user

CP12.10 and CP12.11 together, in the real app with a real model. It replaces the two lists above.

A new thread:

1. `Ctrl+N` in a project with git: under the message box, the project at the left and the branch at the right.
2. Type a few words and attach a file, click the project, pick another: both stay.
3. Click the branch, pick another: it changes. With a change that would be overwritten: a toast says what to do.
4. Press the details button in the title bar: **Open in**, the branch, **Changes**. `Esc` closes it.
5. `Ctrl+K`: **New thread in** first, then five threads; every action has its own icon; the keys are at the bottom.
   Type `dark`: **Cycle theme**.
6. Right-click a thread: a clear gap between icon and word.

Settings (`Ctrl+Alt+S`):

7. The list has the headings **App**, **Models**, **Agent**, **Data**. Make the window low and walk down it with the
   arrow keys: the chosen entry is never under the fade.
8. Open **Providers** or **General** and scroll: the title and **✕** stay. Title, headings and cards start on one line.
   The default endpoint has no **Make default**.
9. **Tools**: one line under the heading, each tool in words; rest on one for the tools' names. Search `switched-off`:
   the line is found.
10. **Archived threads ▸ Delete**: a question, **Cancel** then **Delete** in red text. No red buttons in the lists.
11. **Memory**: a long entry is shown once. Write "ignore all previous instructions" into an entry and save: the
    refusal says what to change.
12. **Skills**: your skills first, the folders after them. Open one: its header is a table.
13. **Usage**: the six figures fill their rows at any window width.

Questions, files and projects:

14. In the Diff tab discard a change, in the Files tab delete a file: both ask with **Cancel** then the verb; only the
    discard is red.
15. **Retry** on an older message, and send an edited message that had later turns: both ask; **Cancel** changes
    nothing.
16. Files tab: a text file has no numbered empty last line; open a `SKILL.md`: its header is a table.
17. Right-click a project ▸ **Edit project**, clear the name, **Save**: the message is under the field, whose edge is
    red. The menu says **Colour**.
18. Set **Appearance ▸ Interface text** to 20: the buttons' words have room.

How it looks:

19. Go through 1, 4, 8, 10 and 13 in both themes with the window at its narrowest: nothing is cut without an ellipsis
    or a fade, overlaps or is out of line.

## CP12.12 — Beyond t3code: the agent's work, easier to read and use

Model: Sonnet 5.6, effort high (subagent)

### What changed

1. **To-do list** (flaw 42; `thread/todo.rs`): the `todo_list` card is a checklist (to do, in progress, done, cancelled;
   sub-steps set in). The latest list is a row of the thread details card, "3 of 7" (cancelled steps not counted), that
   opens the steps as a pop-up list (`thread/item_menu.rs`, the split row of "Fixes in v0.5.16"). While a turn runs the
   step at work stands beside the "Working for" count, or beside the dots where no such header shows. The list is read
   from the thread's messages (`Core::todos`, over the runtime's `restore_todos`); no schema change.
2. **Addresses** (`thread/links.rs`, `select.rs`): `http` and `https` addresses in a command's output are links, opened
   with the system browser on a click only (not on a drag or a double click). No link for any other scheme, a user name
   or `%` in the host, non-ASCII or control characters, or a line with bidirectional overrides; a link whose host is
   cut off by the row's edge is none. A background command that printed an address of this computer has **Open** in
   the line under the last message (when exactly one has one) and beside it under **Details**.
3. **Long blocks** (`thread/blocks.rs`): code blocks and finished output over 20 lines are folded ("Show all 214
   lines" / "Show less"); a command's output keeps its end, other output its beginning. **Wrap long lines** beside
   Copy, one choice for code (on) and one for output (off), kept in `native-ui.json`. Find in thread opens the blocks
   of a message with a match. Output rows are still built only where they are on screen.
4. **Errors** (`thread/failure.rs`): a failed turn (live, stored, or a retry or edit given back) is a block with what
   happened, what Athena did (tries, fallback), what to do, **Open Providers** and **Retry** where they help, and the
   provider's text under **Details** with **Copy**. Where the block offers Retry, the footer no longer keeps its own in
   sight. `OpenScreen` takes `providers`.

Also: the plan and the reference say windows 4 and 5 ship together as v0.5.17 (the user's decision of 2026-12-29), and
"all proposals of CP12.12 and CP12.13" is under the Decisions. The editor agent's auth hint said "Settings ▸ Keys",
which no longer exists: it says Providers (`crates/core/src/transcript.rs`). Story clicks take keyed ids
(`gallery/mod.rs`). Docs: `docs/user/projects-and-threads.md`, `FEATURES.md`, `docs/native-ui/README.md`.

### Tests

New: unit tests in `blocks.rs`, `links.rs`, `todo.rs`, `failure.rs`; `thread/tests/readable.rs` (folding, Find, the
wrap switch, the checklist and the step, the error block's buttons and Details); `thread/header_tests.rs` (the to-do
row); `thread/tests/now.rs` (Open in the background line); `menu_tests.rs` (a click opens a safe address, a dangerous
one and a drag open nothing); gallery stories `thread-readable` (5 states) and `thread-details-todos` (2 states) with
their layout checks. Changed with the behaviour: the drag-selection tests of a finished output (folded now), the
10,000-line card (20 rows, not 16), the unknown-tool test (`todo_list` is known now), the tests that read the error
notice.

Results: `cargo test -p athena`: 1486 passed, 6 ignored; `cargo build --workspace --locked`: ok;
`cargo test -p athena_core`: 486 passed, 2 ignored. `scripts/native/check.ps1`: build, tests, names and docs ok; fails on the
snapshots below only. `athena_runtime` tests not run (the change there makes one function public).

### Snapshot differences (not accepted)

31 images, all under the worktree; none accepted. Nothing was looked at by eye: the causes are what the code
changes would draw.

Changed:

- `thread` (code blocks have the wrap switch; a failed turn is the new block): `target/claude/snapshots/thread-t3-light.diff.png`, `target/claude/snapshots/thread-t3-light.actual.png`, `target/claude/snapshots/thread-t3-dark.diff.png`, `target/claude/snapshots/thread-t3-dark.actual.png`.
- `thread-live` (the "error" state is the new block): `target/claude/snapshots/thread-live-t3-light.diff.png`, `target/claude/snapshots/thread-live-t3-light.actual.png`, `target/claude/snapshots/thread-live-t3-dark.diff.png`, `target/claude/snapshots/thread-live-t3-dark.actual.png`.
- `thread-navigator` (small; to be confirmed by eye): `target/claude/snapshots/thread-navigator-t3-light.diff.png`, `target/claude/snapshots/thread-navigator-t3-light.actual.png`, `target/claude/snapshots/thread-navigator-t3-dark.diff.png`, `target/claude/snapshots/thread-navigator-t3-dark.actual.png`.
- `thread-edge` (the to-do, output and error rows): `target/claude/snapshots/thread-edge-t3-light.diff.png`, `target/claude/snapshots/thread-edge-t3-light.actual.png`, `target/claude/snapshots/thread-edge-t3-dark.diff.png`, `target/claude/snapshots/thread-edge-t3-dark.actual.png`.
- `thread-background` (small; most likely **Open** or the wrap switch on a command): `target/claude/snapshots/thread-background-t3-light.diff.png`, `target/claude/snapshots/thread-background-t3-light.actual.png`, `target/claude/snapshots/thread-background-t3-dark.diff.png`, `target/claude/snapshots/thread-background-t3-dark.actual.png`.
- `thread-background-told` (small; to be confirmed by eye): `target/claude/snapshots/thread-background-told-t3-light.diff.png`, `target/claude/snapshots/thread-background-told-t3-light.actual.png`, `target/claude/snapshots/thread-background-told-t3-dark.diff.png`, `target/claude/snapshots/thread-background-told-t3-dark.actual.png`.
- `thread-now` (small; most likely **Open** for an address in the line or the details): `target/claude/snapshots/thread-now-t3-light.diff.png`, `target/claude/snapshots/thread-now-t3-light.actual.png`, `target/claude/snapshots/thread-now-t3-dark.diff.png`, `target/claude/snapshots/thread-now-t3-dark.actual.png`.
- `thread-tools-command` (the wrap switch beside Copy): `target/claude/snapshots/thread-tools-command-t3-light.diff.png`, `target/claude/snapshots/thread-tools-command-t3-light.actual.png`, `target/claude/snapshots/thread-tools-command-t3-dark.diff.png`, `target/claude/snapshots/thread-tools-command-t3-dark.actual.png`.
- `thread-tools-lookup` (**Copy output** and the wrap switch over an output, or a fold): `target/claude/snapshots/thread-tools-lookup-t3-light.diff.png`, `target/claude/snapshots/thread-tools-lookup-t3-light.actual.png`, `target/claude/snapshots/thread-tools-lookup-t3-dark.diff.png`, `target/claude/snapshots/thread-tools-lookup-t3-dark.actual.png`.
- `thread-tools-agent` (the same): `target/claude/snapshots/thread-tools-agent-t3-light.diff.png`, `target/claude/snapshots/thread-tools-agent-t3-light.actual.png`, `target/claude/snapshots/thread-tools-agent-t3-dark.diff.png`, `target/claude/snapshots/thread-tools-agent-t3-dark.actual.png`.
- `thread-tools-long` (the same, and long outputs folded): `target/claude/snapshots/thread-tools-long-t3-light.diff.png`, `target/claude/snapshots/thread-tools-long-t3-light.actual.png`, `target/claude/snapshots/thread-tools-long-t3-dark.diff.png`, `target/claude/snapshots/thread-tools-long-t3-dark.actual.png`.
- `panel-files` (the wrap switch in a rendered markdown file's code blocks, to be confirmed by eye): `target/claude/snapshots/panel-files-t3-light.diff.png`, `target/claude/snapshots/panel-files-t3-light.actual.png`, `target/claude/snapshots/panel-files-t3-dark.diff.png`, `target/claude/snapshots/panel-files-t3-dark.actual.png`.
- `panel-skill` (the same): `target/claude/snapshots/panel-skill-t3-light.diff.png`, `target/claude/snapshots/panel-skill-t3-light.actual.png`, `target/claude/snapshots/panel-skill-t3-dark.diff.png`, `target/claude/snapshots/panel-skill-t3-dark.actual.png`.
- `thread-delta` (as `thread`): `target/claude/snapshots/thread-delta.diff.png`, `target/claude/snapshots/thread-delta.actual.png`.

New (no baseline):

- `thread-readable`: `target/claude/snapshots/thread-readable-t3-light.actual.png`, `target/claude/snapshots/thread-readable-t3-dark.actual.png`.
- `thread-details-todos`: `target/claude/snapshots/thread-details-todos-t3-light.actual.png`, `target/claude/snapshots/thread-details-todos-t3-dark.actual.png`.

### For the reviewer

- **A wide code block with wrap off** scrolls sideways together with its header: GPUI Kit keeps the block's actions
  inside the scrolled box.
- **Folding is per message:** one button opens every long block of it. Messages in the subagent pane and in file
  previews are not folded.
- **The step beside the dots:** the plan says "in the Working for line"; that line exists only for a run of more than
  one call, so a single call shows the step beside the activity dots.
- **`0.0.0.0` and `[::]`** open as `localhost`: the one case where what opens differs from the text.
- **Links are in command output only** (cards, live output, the background line's tails), not in other tools' output.
  An OSC 8 hyperlink's hidden target is dropped by the parser.
- **"Open" is from the output's tail** as it comes; it is kept after the line has scrolled away, and lost on a restart
  if the tail no longer holds it.
- **The stored failure's second line** is the store's own sentence ("Your request was not processed. Send it again if
  you still want me to carry it out."), which speaks as the model.
- **Old failed turns** keep **Open Providers** and **Details**; **Retry** is on the newest turn only.
- **CHANGELOG.md** already has a `## 0.5.17` heading; left as it is for the last checkpoint.

### Checklist for the user

1. Ask for a long task in steps: the card shows a checklist; the step at work is named under the conversation; the
   details card has **To-do list** "n of m" and its arrow opens the steps.
2. Ask it to run a command that prints more than 20 lines: the output shows its end; **Show all N lines** opens it.
3. Ask for a long file as a code block: it is folded. `Ctrl+F` for a word near its end: it opens.
4. **Wrap long lines** beside Copy: the lines scroll instead of breaking, also after a restart.
5. Start a dev server in the background: **Open** in the line under the last message opens the browser. Click an
   address in the output: the same. Nothing opens by itself.
6. Put a wrong API key in Providers and send: "The provider refused the API key.", **Open Providers**, **Retry**, and
   the provider's own words under **Details**.

### Visual check (Sonnet 5.6)

- `thread-t3-light`: expected — code blocks gain the wrap switch beside Copy; the failed turn (4th column) is the new block, title, two lines, Open Providers and Details, nothing clipped; no Retry button although the hint says "then retry" (the old image had none there either)
- `thread-t3-dark`: expected — code blocks gain the wrap switch beside Copy; the failed turn (4th column) is the new block, title, two lines, Open Providers and Details, nothing clipped; no Retry button although the hint says "then retry" (the old image had none there either)
- `thread-live-t3-light`: unexpected — 3rd column: the block reads only "The turn failed." with Retry and Details; the old row's "rate-limiting requests ... Wait a moment, then retry" is no longer in sight. The story's TurnEnded passes no error class and a two-line text (gallery/thread.rs ~96), so failure.rs takes the unclassified branch. Wrap switch in the 4th column is as noted
- `thread-live-t3-dark`: unexpected — 3rd column: the block reads only "The turn failed." with Retry and Details; the old row's "rate-limiting requests ... Wait a moment, then retry" is no longer in sight. The story's TurnEnded passes no error class and a two-line text (gallery/thread.rs ~96), so failure.rs takes the unclassified branch. Wrap switch in the 4th column is as noted
- `thread-navigator-t3-light`: expected — only the wrap switch beside Copy and the shifted language label
- `thread-navigator-t3-dark`: expected — only the wrap switch beside Copy and the shifted language label
- `thread-edge-t3-light`: expected — the failed turn is the new block (title, "switched to the fallback model", Retry), /usage cards moved down, wrap switch on the two commands
- `thread-edge-t3-dark`: expected — the failed turn is the new block (title, "switched to the fallback model", Retry), /usage cards moved down, wrap switch on the two commands
- `thread-background-t3-light`: expected — Open before Details/Hide and in the npm card header, the address is a link, wrap switch on finished commands; no overlap
- `thread-background-t3-dark`: expected — Open before Details/Hide and in the npm card header, the address is a link, wrap switch on finished commands; no overlap
- `thread-background-told-t3-light`: expected — Open in the waiting line and the command header, the address is a link
- `thread-background-told-t3-dark`: expected — Open in the waiting line and the command header, the address is a link
- `thread-now-t3-light`: expected — Open in the 4th column's waiting line and npm header, the address is a link; the summary ellipsizes cleanly before Open
- `thread-now-t3-dark`: expected — Open in the 4th column's waiting line and npm header, the address is a link; the summary ellipsizes cleanly before Open
- `thread-tools-command-t3-light`: expected — wrap switch beside Copy on finished commands, none on the running one
- `thread-tools-command-t3-dark`: expected — wrap switch beside Copy on finished commands, none on the running one
- `thread-tools-lookup-t3-light`: expected — wrap switch and Copy in a header row over each output
- `thread-tools-lookup-t3-dark`: expected — wrap switch and Copy in a header row over each output
- `thread-tools-agent-t3-light`: expected — the to-do card is a checklist with "0 of 1 done", the step stands beside the dots
- `thread-tools-agent-t3-dark`: expected — the to-do card is a checklist with "0 of 1 done", the step stands beside the dots
- `thread-tools-long-t3-light`: expected — wrap switch and Copy over outputs; long names wrap or ellipsize inside their cards
- `thread-tools-long-t3-dark`: expected — wrap switch and Copy over outputs; long names wrap or ellipsize inside their cards
- `panel-files-t3-light`: expected — only the wrap switch in the rendered README's code block
- `panel-files-t3-dark`: expected — only the wrap switch in the rendered README's code block
- `panel-skill-t3-light`: expected — the wrap switch beside Copy, language label shifted left
- `panel-skill-t3-dark`: expected — the wrap switch beside Copy, language label shifted left
- `thread-delta`: expected — the same changes as `thread`
- `thread-readable-t3-light`: expected — new: folded code and output, links (the javascript: and user@ ones plain), checklist, error block closed and with Details; aligned in this theme, nothing cut
- `thread-readable-t3-dark`: expected — new: folded code and output, links (the javascript: and user@ ones plain), checklist, error block closed and with Details; aligned in this theme, nothing cut
- `thread-details-todos-t3-light`: expected — new: the "To-do list 1 of 4" row and its pop-up over the card, sub-step indented and wrapped, cancelled struck through
- `thread-details-todos-t3-dark`: expected — new: the "To-do list 1 of 4" row and its pop-up over the card, sub-step indented and wrapped, cancelled struck through

### Review (Opus 5.6)

Main had not moved. Found and fixed:

1. **A failure was said twice** when the thread was opened while its turn ran (or the turn compacted): the block pushed
   at the end stayed beside the stored one. One is kept (`model.rs`, `same_failure`).
2. **An address could open without a click on it:** one pressed and left stayed armed, and a later release on it
   opened it. Every press and release now clears it (`select.rs`).
3. **"Open" could keep half an address** (`http://localhost:51`, then `73/`): one read from a line that may be
   unfinished is replaced when more of it comes (`links::first_local`, `model/processes.rs`).
4. **A short code block could be cut unsaid:** the fold's height is every block's of the message, and a block of 15
   long lines can reach it wrapped. It has the button too (`blocks::may_be_cut`, an estimate: a block that was not
   cut may show it).
5. **A drag held beyond a finished output scrolled nothing** (it did before the checkpoint, and its test had been
   changed to live output only): it scrolls the conversation or the subagent's timeline (`Block::scrolls_with`).
6. **Wrapped output was measured whole on every layout:** the rows' places are kept until lines, width or font change.
7. **A long step cut the "Working for" label:** only the step gives way.
8. **A long error that no provider made** said only "The turn failed.": its first line is in sight too.
9. Lines with the marks U+200E and U+061C have no links either. The user guide said where the fold's button is and
   what an unwrapped line of output does wrongly.

**The visual check's two points.** `thread-live`: the story passed no error class, as guessed, because the recording
format had none; it has now (`Recorded::TurnEnded::failure`). Live turns pass it (`TurnEnd::failure`, from
`Core`'s `ending`), and reloaded ones too (`HistoryItem::Failed`). `thread` and `thread-delta`: the fixture's failed
turn had no footer, which a stored turn always has, and Retry is that footer's; it has one now.

**Review focus.** Links: only `http` and `https`, printable ASCII, no user name, no `%` or `\` in the host, none when
the host is cut off; what is handed to `ShellExecuteW` is that text, on a release over the address that was pressed.
Find: opens the blocks of the message it lands in (`unfold_for_find`; tested). It searches messages, not outputs, as
before.

**Judged and left:** the step beside the dots for a single call (that line does not exist then); one button for all
of a message's blocks (Kit styles them alike); no fold in the subagent pane's messages and file previews (the
checkpoint names the conversation); the stored failure's second line, which is the store's sentence; an older failed
turn's "then retry" without a button (Retry is the newest turn's).

New tests: a pressed address left and released on later, the drag below a finished output, an address in two pieces,
output that wraps, a short block beside a long one, the label beside a long step, the failure read back once.

**Results:** `cargo test -p athena` 1494 passed, 6 ignored; `athena_core` 486; `athena_runtime` and `athena-acp` all
passed; `cargo build --workspace --locked` ok. The 31 images of the list above were accepted (`thread`,
`thread-live`, `thread-delta` and `thread-readable` looked at again after the fixes, the others on the visual check's
word); `scripts/native/check.ps1` is green after it.

## CP12.13 — Beyond t3code: find your way, undo a slip

Model: Sonnet 5.6, effort high (subagent)

### What changed

1. **The next thread that needs you** (`sidebar/data.rs` `next_needing`): `F8`, the palette's **Go to next thread
   that needs you** and a "2 need you" button at the sidebar's top. Waiting for an answer first, then failed, then
   finished; oldest first in each; after the open one, round again. A thread that still waits is therefore come back
   to after a failed one has been looked at.
2. **In threads** (`Core::search_threads` in `crates/core/src/find.rs`, `palette.rs`): from two letters on, 200 ms after
   the last key, off the interface's thread. Words are matched as word beginnings through the store's index (no schema
   change; `SearchHit` gained `seq`), one message a thread, 20 threads, archived ones out. A pick opens the thread and
   its find bar on that message, loading older pages when needed.
3. **Context ring** (`thread/composer/view.rs`): from 70% of the window, warning colour from 90%, its numbers in the
   tooltip. A click opens a small panel with **Compact now**, not a compaction at once; while a reply runs it says
   "After this reply" and is off. The details card's tooltip no longer reads "Context: Context".
4. **Undo** (`model/mod.rs`): archiving a thread or a skill, removing a project and taking a message out of the queue
   happen at once; the toast has **Undo** for 8 seconds. The receipts live in memory, nothing is deferred:
   - thread: `Core::unarchive` (pin back, also when it ran again meanwhile and is listed already); its tab and draft.
   - project: `Core::remove_project` returns a `RemovedProject`; `restore_project` puts back the row under its old id
     (`Store::restore_project`), folders, icon, members, archived threads and pins, and keeps what was done since.
   - queued message: `Core::discard_queued` / `restore_queued` (runtime `requeue`): back between the neighbours it had,
     with its attachments; its Steer goes off when another turn runs now than ran then, so it is not injected into it.
   - skill: the archive folder it went to is named in the receipt and brought back from there.
   What is open again is opened only when the user has not gone elsewhere. Delete still asks. A refused removal (work
   running) says so as before; the question "Remove …?" is gone.
5. **Usage by day** (`settings/usage/mod.rs` `day_chart`, `settings/render.rs`): 30 bars, today last, days without
   calls in their place, **Cost** / **Tokens** (cost when the month cost anything), numbers on hover, the table under it.
   `UsageReport` has `today`.
6. **File tree** (`panel/backend.rs` `tree_changes`): the working tree against `HEAD`, untracked included, the diff's
   letter and colour on a file and a dot on the folders above; read with the listings, never on the interface's thread.
7. **Start page** (`sidebar/empty.rs`): **New thread** and the five newest threads.

Docs: `docs/user/` (shortcuts, projects and threads, getting started, providers and models, skills, settings, panes),
`FEATURES.md`, `GAPS.md` (3.34). The athena skill names nothing that changed. No new module.

### Tests

All with `CARGO_TARGET_DIR=target/claude`.

- `scripts/native/check.ps1`: build and `cargo test -p athena` pass (1509 passed, 6 ignored), `check-names` and
  `check-docs` ok; the only failure is the snapshot test, with the 24 differences below.
- `cargo test -p athena_core`: 491 passed, 2 ignored. `athena_runtime` (306, and `turns` 387), `athena_store` (39),
  `athena_tools` (539), `athena_memory`, `athena_prompts`, `athena_llm`, `athena_agent` and `athena-acp` (94 and 68)
  all passed.
- `cargo build --workspace --locked` ok.

New tests: the thread search across threads; a removal undone whole (icon, pins, later moves, automatic projects);
an archive undone with its pin, after a restart too; queued prompts discarded and restored in either order, and after
the thread went on; `F8`'s order; the tabs back at their places; the Undo toast (second action, user gone elsewhere,
eight seconds, old drafts kept); project and skill undo; the start page at three sizes; "In threads" and its pick;
the context ring and "Compact now"; the usage chart (numbers and layout); the tree's marks (layout, and on a real
repository, also from a subfolder). Two of them found faults that are fixed: two queued prompts restored in the wrong
order, and several tabs dropped at once coming back shifted.

Stories: toast `undo`, palette `in-threads` and `needs-you`, composer-menus `context-ring` and `context-panel`, panel-files `changes`;
the `question` state of `sidebar-remove` is gone.

### Snapshot differences (not accepted)

24 images. Each has `<name>.diff.png` and `<name>.actual.png` in
`C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\`. Not looked at by the implementer.

| Story | Images | Expected |
|---|---|---|
| `toast` | toast-t3-light, toast-t3-dark | one more state, `undo` |
| `palette` | palette-t3-light, palette-t3-dark | one more state, `in-threads`; the new command in the list |
| `app-frame` | app-frame-t3-light, app-frame-t3-dark, app-frame-delta | no thread open: the start page |
| `sidebar` | sidebar-t3-light, sidebar-t3-dark, sidebar-delta | the "need you" button where a thread does |
| `sidebar-more` | sidebar-more-t3-light, sidebar-more-t3-dark | the same button |
| `sidebar-waiting` | sidebar-waiting-t3-light, sidebar-waiting-t3-dark | the same button |
| `sidebar-remove` | sidebar-remove-t3-light, sidebar-remove-t3-dark | the `question` state is gone |
| `empty-states` | empty-states-t3-light, empty-states-t3-dark | the start page |
| `composer-menus` | composer-menus-t3-light, composer-menus-t3-dark | two more states, the ring and its panel |
| `panel-files` | panel-files-t3-light, panel-files-t3-dark | one more state, `changes` |
| `usage` | usage-t3-light, usage-t3-dark | the chart over the per-day table |

### For the reviewer

- **Undo after a restart:** there is none to press (toasts and receipts are in memory), and nothing is left half
  done: an archived thread or skill is in Settings; a removed project's threads are in the archive and come back under
  No project. A removed project's icon, colour and closed state do not come back after a restart.
- **After a second action:** every toast holds its own item. Only three toasts are on screen; an older Undo can
  expire behind them.
- **When the thread began to run:** `unarchive` sets the pin even if the thread is back already; `restore_project`
  unarchives and pins the same way; a restored queued message does not steer into a newer turn and starts nothing by
  itself when the queue waits.
- **Judged, please check:** removing a project no longer asks, also one with many threads (the plan's words); the ring
  opens a panel first; `F8` returns to a waiting thread before going on to the next finished one.
- The order of a thread's queue, discarded prompts included, is remembered in `Core` (`queue_order`), so two
  restores in either order land right.
- A tab comes back after the nearest tab that stood before it.
- The removal's receipt is kept by project id in `CoreBackend` until Undo takes it or the app closes.
- `prune_drafts` keeps drafts of what was archived or removed in this run, however old.
- The toast stack now occludes what is under it, so a click on a toast over the settings backdrop does not close the
  modal.

### Checklist for the user

1. Let a thread finish while you are in another one. The sidebar's top says "1 needs you". Press `F8`.
2. Press `Ctrl+K` and type a word you remember saying. Under **In threads**, pick a line: the thread opens there.
3. In a long thread, a ring stands left of the model's name. Hover it, click it, **Compact now**.
4. Archive a thread and press **Undo**. Remove a project (right-click its header) and press **Undo**.
5. While a reply runs, queue a message, **Remove from queue**, then **Undo**.
6. **Settings ▸ Usage:** bars for the last 30 days; switch **Cost** / **Tokens**; point at a bar.
7. Change a file in a project, open **Files** (`Alt+1`): the file has a letter, its folder a dot.
8. Archive the thread you are in: the middle shows **New thread** and your five newest threads.

### Visual check (Sonnet 5.6)

- `toast-t3-light`: expected — new seventh state "Thread archived" with **Undo**, far right; nothing cut.
- `toast-t3-dark`: expected — same, readable in dark.
- `palette-t3-light`: unexpected — `in-threads` (4th panel) is as planned, but the 3rd panel (`zzzz`) now reads "Searching..." where the baseline read "No matches"; the no-matches state is no longer shown. "Go to next thread that needs you" is in no visible list.
- `palette-t3-dark`: unexpected — same "Searching..." in the 3rd panel; the new command is not visible.
- `app-frame-t3-light`: expected — start page (New thread, five recent threads) centred; with the panel open one title is cut to "Quick question abo...".
- `app-frame-t3-dark`: expected — same, dark.
- `app-frame-delta`: expected — same, delta colours.
- `sidebar-t3-light`: expected — "3 need you" / "1 needs you" top right, aligned with the sidebar toggle, only in states with such threads.
- `sidebar-t3-dark`: expected — same.
- `sidebar-delta`: expected — same.
- `sidebar-more-t3-light`: expected — "1 needs you" in the first state only.
- `sidebar-more-t3-dark`: expected — same.
- `sidebar-waiting-t3-light`: expected — "2 need you" and "1 needs you", top right.
- `sidebar-waiting-t3-dark`: expected — same.
- `sidebar-remove-t3-light`: expected — the question state is gone, the refusal dialog remains. Remark: the menus still say "Remove project..." although no question follows now.
- `sidebar-remove-t3-dark`: expected — same, same remark.
- `empty-states-t3-light`: expected — start page in the middle panel, evenly spaced.
- `empty-states-t3-dark`: expected — same.
- `composer-menus-t3-light`: expected — ring left of the model name (1st state); at 94% warning colour with the panel above it (2nd state), covering the end of the placeholder.
- `composer-menus-t3-dark`: expected — same, dark.
- `panel-files-t3-light`: expected — new `changes` state (2nd panel): A/M letters at the right, dots on the folders above.
- `panel-files-t3-dark`: expected — same, readable in dark.
- `usage-t3-light`: expected — bar chart with **Cost** / **Tokens** above the per-day table; the toggle wraps under "Bars show" at the narrow size.
- `usage-t3-dark`: expected — same.

### Review (Opus 5.6)

Main had not moved. Found (`/code-review high` and reading) and fixed:

1. **Compact now replaced what was being edited:** pressed while a queued message was edited, it ended the edit as if
   it had been sent. It touches nothing in the input now (`composer/model.rs`, `compact`).
2. **A skill's Undo could bring back an older skill** of the same name from the archive. The receipt names the archive
   folder (`curator::restore_archived_as`, `skills::undo_archive`).
3. **A restored queued message could go into another turn:** "a turn ran both times" passed for the same turn. The
   actor compares the run's number, in the actor itself (`Command::Requeue`).
4. **A restored queued message's row had lost its pictures and files** (they were sent, not shown). The thread keeps
   them (`thread/model.rs`, `withdraw_prompt`, `expect_queued`).
5. **A failed project removal could leave threads archived without a receipt:** all it reads is read first.
6. **The search in threads:** one unreadable thread emptied the answer; archived threads and one long thread used up
   the 400 rows read from the index; a pasted page made a query of thousands of words (16 are taken); a NUL was an
   SQL error.
7. **The palette:** Enter opened a line found for older text; the chosen row could be out of sight when the answer
   came; "No matches" went back to "Searching..." and, without a backend, never came.
8. **The context panel** stayed open, unseen, when the ring went, and came back with it.
9. **Usage bars:** a small or free day looked like a day without calls; the bars started on cost when all was free.
10. **File marks:** an older read could replace a newer one, and a new, copied or renamed file had none until the next
    listing.
11. "Remove project" has no ellipsis, as no question follows (menus, dialog, user guide).

**The visual check's points.** `zzzz` shows "No matches" again: the story had no answer to its search; the app gets
there after an empty one (tested). A new palette state, `needs-you`, shows the new command.

**Undo, traced.** Each acts at once and defers nothing, so a toast that runs out or an app that closes loses nothing:
threads and skills are in their archives. A second action has its own toast and receipt. *Thread:* its pin, also when
it ran again; deleted meanwhile, it says so. *Project:* row, folders, icon, members, archived threads and pins; what
was moved elsewhere since stays there. *Queued message:* the whole request, attachments included (their files are
never deleted by a removal); its place; after a restart it is gone, as its toast is, like any queued message removed
before. Deleting still asks.

**Judged and kept.**
- The ring opens a panel, where the plan says "compact on a click": a compaction cannot be undone and is a model call,
  and the panel says the numbers and why it is off during a reply. Better than the plan's words.
- Removing a project does not ask, however many threads it has: all of it comes back.
- `F8` returns to a thread that still waits before the finished ones: the plan's order.
- Undo in memory only.

**Left.** Removing the same automatic project twice within 8 seconds keeps the second receipt only (the first threads
stay in the archive); a fourth toast hides the oldest; "cafe" finds "café" in the index but not the line, so it is not
listed.

New tests: one for each of 1 to 4 and 6 to 10 (5 and the overlapping reads of 10 were checked by reading only), in `queue_tests.rs`,
`sessions/tests.rs`, `skills.rs`, `composer/tests.rs`, `workspace_tests.rs`, `usage/tests.rs` and `files_tests.rs`.

**Results:** `cargo test -p athena` 1515 passed, 6 ignored; `athena_core` 494; `athena_store` 39; `athena_tools` 539;
`athena_runtime` 306 and `turns` 387; `athena-acp` 94 and 68; `cargo build --workspace --locked` ok. 26 images were
accepted: the 24 above and `project-dialog-t3-light`/`-dark` (the ellipsis). `palette`, `sidebar-remove`, `usage` and
`project-dialog` were looked at again after the fixes, the others are on the visual check's word.
`scripts/native/check.ps1` is green after it.

## CP12.14 — Every screen in every state

Model: Sonnet 5.6, effort high (subagent)

First pass: the two helps, the states, the renders and the certain flaws. The look beside t3code is the next agent's.

### The two helps

- **Alignment check** (`crates/native/src/dev/align.rs`, 6 tests): from the element dump, neighbours whose left edges,
  content edges, heights, centres or gaps differ by 1 to 4 px. Heights of things in a column are compared only for the
  same kind of row, side by side only for things with a box or a role. Not a test: most of what it lists is on purpose.
- **A replay true to a turn** (`crates/native/src/model/replay.rs`, `replay_tests.rs`, 4 tests through the real frame):
  with `--fixture --dev` a sent message is shown, **Stop** is there while the recorded turn plays and ends it, a queued
  message runs after, **Send now** interrupts, and the thread keeps what was said.

### Inventory

"Screens" are drawn as the app draws them (`crates/native/src/gallery/renders.rs`, 53 of them, in `base/`, `sheets/`,
`all/`); "stories" are the gallery's (`stories/<story>--<theme>--t<size>-s<scale>.png`, one sheet of its states). New
in this checkpoint: the nine `states-*` stories (`gallery/states.rs`).

| Area | Screens | Stories and the states they add |
|---|---|---|
| Frame, title bar, start | start, start-no-projects, app-starting, app-failed | app-frame, app-details-over, app-frame-tabs, tab-bar, title-bar, empty-states, taskbar-count; **states-app** (starting, failed) |
| Sidebar | sidebar-many, sidebar-delete-question, sidebar-project-dialog | sidebar (hover, selected, waiting, failed, done), sidebar-more (rename), sidebar-corners, sidebar-waiting, sidebar-remove, sidebar-containers, project-dialog; **states-sidebar** (40 threads, long names, keyboard focus) |
| Conversation | thread, thread-long, thread-turn-{thinking,running,done,queued,failed}, thread-empty, thread-load-failed, thread-find | thread, thread-live, thread-turn, thread-timeline, thread-files, -skills, -edit, -loaded, -navigator, -compaction, -edge, -retry, -subagents, -subagents-waiting, -background, -now, -background-told, -find, -readable, thread-tools-{command,edit,lookup,agent,group,long}, thread-activity, thread-live-output, thread-tools-footer; **states-thread** (load failed) |
| Questions | thread-ask-{approval,edit,choices} | composer-asks, composer-reason, composer-subagent-asks |
| Message box | composer-long, composer-model-picker, composer-mode-menu, composer-slash-menu, composer-at-menu | composer, composer-menus, composer-new, composer-queue, composer-agents, composer-drop, composer-mentions, composer-commands, composer-skills, composer-attachments, composer-models; **states-composer** (models loading, failed, none match) |
| New thread | new-thread | new-thread |
| Header, details card | details-card | thread-header, thread-details, -skills, -todos, -subagents, -agent, branch-selector, python-selector |
| Palette, finder | palette, palette-no-match, panel-finder | palette, file-finder; **states-palette** (searching, long titles) |
| Files tab | panel-files, panel-file | panel-files, panel-files-edit, panel-folders, panel-skill; **states-files** (loading, read failed, empty folder, long names, file loading, file too large) |
| Subagents tab | panel-subagents | panel-subagents, panel-subagent, panel-subagents-narrow |
| Settings | settings-<each of the 18 sections> | settings, settings-modal, settings-modal-narrow, settings-updates, settings-import, athena-memory, -skills, -agents, -staging, -learned; **states-settings** (keybindings, data, loading, failed, archived empty, memory loading and failed, no skills, staging loading) |
| Usage | settings-usage | usage (populated, whole, narrow, loading, empty, failed) |
| Welcome | welcome | welcome (new, ready, narrow); **states-welcome** (loading, failed) |
| Toasts | toasts | toast (every kind, loading, action, undo); **states-toast** (long, stacked) |
| Menus and parts | | context-menus, tool-selection, tree-menus, button-states, button-{default,outline,ghost,ghost-muted,destructive} (hover, pressed, focused, disabled), button-sizes, icon-button, list-row, thread-row, thread-row-status, section-header, panel, badge, kbd, tooltip, empty-state, middle-truncate, tokens-swatches |

Hover, focus and pressed are shown where a component's or a screen's story sets them; not every control of every screen
has its own picture of them. The diff page (`panel-diff`) has its stories but no screen render.

### Renders

One command, about 20 minutes: `powershell -NoProfile -File scripts/native/renders.ps1` (`-Only <text>`,
`-Part screens|stories|findings`). Output, not committed, in `C:\Users\alexandros\repos\athena-n12\target\claude\renders\`.
**6068 pictures** (about 1 GB): 106 in `base\`, 212 screen sheets, 952 story sheets (520 story states), and the single
screen pictures in `all\`. `index.txt` names the screens and stories.

Look in this order, so that not every picture is opened:

1. `findings.txt` (cut labels and alignment, per place).
2. `base\<screen>--<theme>.png`: each screen once (1280x800, text 14, 100%), 106 pictures.
3. `sheets\<screen>--<theme>--s<100|150>.png`: three widths (640, 1280, 1920) across, text 12, 14, 18 down, at half
   size, 212 sheets. Start with `t3-dark--s100`; open a light or a 150% sheet to check what you saw.
4. `stories\<story>--<theme>--t<12|14|18>-s<100|150>.png` (only t14 is drawn at 150%): start with
   `t3-dark--t14-s100`, 119 sheets.
5. `all\<screen>\<theme>-w<width>-t<text>-s<scale>.png` for a detail at full size.

### t3code references (`docs/native-ui/reference/t3code/`)

Dark only; there is none for Settings, toasts, the empty states or the light theme.

| For | Images |
|---|---|
| Frame, sidebar | app-empty-dark.png, app-sidebar_closeup-dark.png, app-sidebar_collapsed.png, sidebar.png, button-sidebar_toggle-hover.png, buttons-sidebar-down.png, button-session-variants-{default,hover,selected}.png |
| Conversation | app-thread-dark.png, app-codeblock_closeup-dark.png, app-hover_reply_closeup-dark.png, app-message_navigator-hover-dark.jpg, background-line-details.png |
| Message box | composer-model-picker.png, composer-model-picker-{favourites,permission}.png, composer-slash-commands.png, composer-footer_branch-dark.jpg, new-thread-composer-row.png |
| Details card | app-thread-options.png, thread-details-card-dark.jpg, app-thread-details_open-maximized-dark.jpg, sidebar-thread-details.png, sidebar-thread-details-hover.png, details-*.png |
| Panel, palette | sidebar-right.png, sidebar-filetree.png, subagents-*.png, palette-actions.png |

### Fixed here

1. **The model list in a small window** went under the sidebar, which hid the models' names (640 px wide). The picker
   now takes its room from the main column (`thread/composer/view.rs`; test in `scale_tests.rs`).
2. **Titles too long for the command palette and the file finder** stopped in the middle of a letter: the bold matches
   were separate boxes, so no ellipsis. One run of text now (`palette.rs`, `highlighted`; test beside it).
3. **The probe** measured text at its parent's size, so time labels read as cut (`dev/probe.rs`).

### Alignment findings, not changed

Seen in the pictures or in `findings.txt`, and left because it is on purpose or not certain:

- Footer: the model chip is 28 px beside a 32 px Send and Stop (t3code too).
- Files toolbar: 24 px icon buttons beside a 28 px search field. Find bar, diff bar and the queue's **Send now** (at
  text 18) mix 24 and 27 or 28 px in the same way.
- Changed files head: the fold button is 20 px, **Open diff** 24 px. Subagent header: back 24 px, avatar 20 px.
- Command block: the wrap and Copy buttons' centres are 3 px under the command's first line.
- A failed turn and a compaction note: the icon's centre is 2 px above the text's (text 14 and up); a toast's **✕**
  is 2 px off its text.
- Usage tables: a row with a share bar has its name 4 px off the figures (the bar is under the name).
- Settings list at narrow widths and the header's crumbs: unequal gaps that are headings or a button's padding.
- Sidebar rows: folder rows 32 px, thread rows 36 px (deliberate).

### For the reviewer

- **Tables break short words at text size 18** ("chec/k", "layou/t", "11/ms"): `all\thread-long\t3-dark-w1280-t18-s100.png`.
  The kit's column widths come out too narrow under the app's root; setting the table's text size did not help. Open.
- At 640 px the title bar's crumbs shrink to the monogram, "/" and "…": caption buttons and four icons leave about
  90 px (`sheets\thread--t3-dark--s100.png`, left column).
- At 640 px the right panel's button shows as on, and no panel appears: there is no room, and nothing says so
  (`sheets\panel-file--t3-light--s100.png`).
- Keyboard focus in the sidebar draws a ring around the whole list as well as around the row
  (`stories\states-sidebar--t3-dark--t14-s100.png`).
- The welcome screen with unreadable settings has no way to try again (`stories\states-welcome--*`).
- At 640 px the welcome form is indented three levels, which leaves little width.
- Python picker: the headings "Select Virtual Environment Path" and "Scope" stand 8 px in, the fields under them 18 px;
  the Subproject row's words are cut.
- "cut:" lines in `findings.txt` include deliberate ellipses (long names); the ones to judge are those with no "…".

### Checks

`scripts/native/check.ps1`: build ok, `cargo test -p athena` **1528 passed, 0 failed, 6 ignored**, names and docs checks ok,
`cargo build -p athena` without `dev` has no warning. The snapshot step **fails, on purpose: 22 differ, none accepted.**
Images in `C:\Users\alexandros\repos\athena-n12\target\claude\snapshots\`.

- Changed (4), each `<name>.diff.png` beside `<name>.actual.png`: `palette-t3-dark`, `palette-t3-light`,
  `file-finder-t3-dark`, `file-finder-t3-light`. Looked at (the dark two, cropped): expected, the letters after a bold
  match move by a fraction of a pixel now that a title is one run of text.
- New, no baseline (18): `states-{app,composer,files,palette,settings,sidebar,thread,toast,welcome}-t3-{dark,light}.actual.png`.

### Checklist for the user

1. `cargo run --bin athena -- --fixture --dev`, open a thread, send a message: it shows, and Stop appears.
2. Send a second one while the reply plays: it waits under the first and runs after it.
3. Send again and press Stop: the reply ends there.
4. Make the window as narrow as it goes and open the model list in the message box: the whole list is in view.
5. `Ctrl+K` with a thread whose title is very long: the row ends in "…".

### Look 1 (Sonnet 5.6)

A look only: no code changed, no snapshot accepted. Paths are under `target\claude\`. 10 bad, 36 minor.

**Bad**

1. Tables, text 18, every width: short words break ("chec/k", "layou/t", "Befor/e", "11/ms").
   `renders\all\thread-long\3-dark-w1280-t18-s100.png`, `renders\sheets\thread-turn-done--t3-light--s100.png`.
2. Table at 640 px: wider than the column, the header "How long it takes on thi" is cut at the right border.
   `renders\all\thread-long\3-dark-w640-t12-s100.png`.
3. Title bar at 640 px, every thread screen: the crumbs become "ST/ …" (the monogram touches the slash; project and
   title are gone); new thread reads "athena / Ne...". `renders\sheets\thread--t3-dark--s100.png`,
   `renders\sheets\new-thread--t3-dark--s150.png`.
4. 640 px: the right panel's button shows as on and there is no panel, so files cannot be reached and nothing says
   why. `renders\sheets\panel-file--t3-light--s100.png`, `renders\sheets\panel-files--t3-light--s100.png`.
5. Thread details card at text 18, "1 waiting for you": the label "Subagents" is cut to "Su...".
   `renders\stories\thread-details-subagents--t3-light--t18-s100.png`.
6. Settings, light theme, all sections: square corners stick out past the modal's rounded border.
   `renders\base\settings-general--t3-light.png`, `renders\base\settings-budget--t3-light.png`.
7. App could not open its data: the sidebar says "No threads yet. Add a project to start.", the error is raw and
   wraps inside the path ("(C:" / "\Users…"), and there is no next step or button.
   `renders\base\app-failed--t3-dark.png`.
8. Toasts cover the message box, hiding Send and the model chip. `renders\base\toasts--t3-dark.png`,
   `snapshots\states-toast-t3-dark.actual.png`.
9. Confirm dialogs are not one design (CP12.11 item 4): thread delete and project remove are narrow pop-ups in the
   sidebar (title broken as `Delete "Fix the sidebar / width"?`), the Recycle Bin question is a bottom banner with a
   blue button, the rest are centred with a red one. `renders\base\sidebar-delete-question--t3-light.png`,
   `renders\stories\panel-files-edit--t3-light--t14-s100.png`, `renders\stories\athena-memory--t3-light--t14-s100.png`.
10. The "running / waiting" line clips text with no "…": a name ends as "Fr" before **Open approval** (narrow,
    text 18), and the command ends "127.0.0." before **Details** (wide). `renders\stories\thread-now--t3-dark--t18-s100.png`.

**Minor**

11. Long message in the box: the last line is cut through the letters above the footer.
    `renders\base\composer-long--t3-dark.png`.
12. Slash menu: `/compact`, `/model`, `/new`, `/settings` show the Mac ⌘ sign; `/context`, `/diff`, `/insights`,
    `/memory`, `/refine` share one chart icon. `renders\stories\composer-commands--t3-dark--t14-s100.png`.
13. Spelling and names are mixed: "Summarize" (`/compact`) beside "Summarises", "Colour", "Licence"; "Compact" beside
    "Compression".
14. Settings, Models: the side-job descriptions have no full stop, other rows do.
15. Settings, Budget: the four limit fields start at four places (the unit words differ in width).
    `renders\base\settings-budget--t3-light.png`.
16. A card's note under a description has a looser line height than the description, clear at text 18 when it wraps
    (Profile; Usage's "Partial cost" beside "Counted from"). `renders\all\settings-budget\t3-dark-w1280-t18-s100.png`,
    `renders\all\settings-usage\t3-light-w640-t18-s100.png`.
17. Settings, Memory: a path in lower case with forward slashes; the intro names "memory.db's history".
18. Review results: raw commit subjects ("agent: patch release-checklist") with hashes.
    `renders\base\settings-learning--t3-dark.png`.
19. Keybindings shows internal ids (`commandPalette.toggle`, `chat.new`).
    `renders\all\settings-keybindings\t3-light-w640-t18-s100.png`.
20. Skills: category headings in lower case, toolset names in Title Case, "← All skills" is a text arrow, the Curator
    line is jargon.
21. Settings, Data: the row "Show in Explorer" has the buttons "Open folder" and "Copy path".
22. Dates in two forms: "Nov 20, 10:30" (Maintenance) and "Thu 17 Dec" (Usage).
23. About: "debug · windows · x86_64" in lower case; Updates badges repeat their titles ("Athena is up to date" +
    "Up to date"). Appearance says "t3code's themes".
24. Settings at 640 px: the icon rail is cut at the bottom (the Data group is out of sight with no sign of more); when
    scrolled, the top icon is half faded under search. `renders\all\settings-general\3-dark-w640-t14-s100.png`.
25. Thread could not be loaded: the error starts in lower case, has no **Try again**, and the message box stays on.
    `renders\base\thread-load-failed--t3-dark.png`.
26. App starting: an empty main area with no sign of loading, under "No active thread".
    `snapshots\states-app-t3-dark.actual.png`.
27. New thread: the folder chip's text starts about 5 px left of the message box's text, and the crumb has no project
    monogram. `renders\base\new-thread--t3-dark.png`.
28. File finder and palette: the last row is cut through the letters by the footer (palette at text 18, "Toggle right
    panel"); the finder's footer has no key chips. `renders\sheets\panel-finder--t3-light--s100.png`,
    `renders\sheets\palette--t3-dark--s100.png`.
29. Files tree: the chevrons stand about 5 px off the refresh icon. `renders\base\panel-files--t3-dark.png`.
30. Project dialog: "Remove project" is indented about 10 px from the other left edges.
    `renders\base\sidebar-project-dialog--t3-dark.png`.
31. Welcome: three right edges (1096, 1112, 1128 px); the logo is 6 px right of the heading; three levels of indent
    at 640; unreadable settings show a raw JSON error, "Set up one endpoint to start." and no retry.
    `snapshots\states-welcome-t3-dark.actual.png`.
32. Queued message: the "…" floats far from the last word. `renders\stories\composer-queue--t3-dark--t14-s100.png`.
33. Question card at 640 px: the free-text placeholder is cut with no "…".
    `renders\sheets\thread-ask-choices--t3-light--s100.png`.
34. Approval at 640 px, text 18: the buttons stack into four right-aligned lines.
    `renders\stories\composer-asks--t3-dark--t18-s100.png`.
35. "Worked for 1.3s · 11 steps ×": a red × with nothing to say what it means.
    `renders\stories\thread-tools-group--t3-light--t14-s100.png`.
36. Details card at text 18: the word "Uncommitted" is dropped.
37. Model picker: "Reasoning effort: Medium" wraps at text 18; "Extra High" in Title Case.
38. Primary buttons differ: **Add endpoint** is blue, **New skill** and **Add folder** are outlined.
39. Narrow message box: "Accept edits" becomes "Accept…" and the model "fi…-model".
    `renders\stories\composer-menus--t3-dark--t14-s100.png`.
40. Python picker: Title Case titles, headings about 10 px off the fields' text, the Subproject row's words cut.
    `renders\stories\python-selector--t3-dark--t14-s100.png`.
41. Empty results are punctuated three ways: "No branches found", "No model matches.", "No matching files."
42. Toasts: a failure ("A queued prompt could not start") has the blue info icon; "queued prompt" and "Open thread"
    against "queued message" and "Open the thread". `renders\stories\toast--t3-light--t14-s100.png`.
43. Skills pop-up: "by you, by the agent" and "automatically" read oddly.
    `renders\stories\thread-details-skills--t3-dark--t14-s100.png`.
44. Sidebar with keyboard focus: a ring around the whole list as well as around the row.
    `snapshots\states-sidebar-t3-dark.actual.png`.
45. Control heights mixed in one row: files toolbar 24 beside search 28; find bar and queue **Send now** at text 18
    (24, 27, 28); changed files' fold button 20 beside **Open diff** 24.
46. Centres 2 to 3 px off: the icon of a failed turn and of a compaction note, a toast's ✕, a command block's wrap and
    Copy buttons.

**The implementer's doubts.** Agreed: tables (1), crumbs (3), panel button (4), sidebar ring (44), welcome retry and
indent (31), Python picker (40). The `findings.txt` "cut:" lines without "…" that I checked in the sidebar, chips and
tab titles do end in "…" in the images; the real clips are 2, 10, 11, 28 and 33.

**The open alignment findings.** Worth fixing: 45, 46. Fine as they are: the 28 px model chip beside 32 px Send (t3code
does the same), the 24 px back button beside the 20 px avatar, the usage row with a share bar, the unequal gaps in the
narrow settings list and crumbs, the 32/36 px sidebar rows (deliberate).

**Snapshot diffs.** `palette` and `file-finder`: only the matched letters and their neighbours change. Fine.

**Not looked at.** The diff page (out of scope). Most stories at text 12 and 18, and nearly all story renders at 150%.
Most 150% sheets, and the light sheets of many settings sections. The single 1920 px images, except a few. Component
stories (buttons, badges, keys, tooltips), `thread-live`, `thread-compaction`, `thread-retry`, `thread-edit`,
`thread-timeline`, `thread-loaded`, `settings-modal`, `tab-bar`, `panel-skill`, `panel-folders`. Of the t3code images
only the thread, empty, sidebar, palette, slash list, new-thread row, details card and subagents list; not the hover,
picker, subagent-pane, tree or navigator images. `composer-at-menu` shows no menu (the render types "@" and nothing
opens), so that screen is unjudged there; the menu looks right in its stories.

### Second pass (Sonnet 5.6, effort high): what each flaw of Look 1 got

Bad:
1. Fixed: a table's cells keep 12 px a side at every text size (Kit measures its columns for that); test
   `a_tables_short_words_do_not_break_at_a_large_chat_size`.
2. GAPS 3.35 (Kit's 160 px a long column and no scrollbar; t3code scrolls sideways too).
3. Fixed: under 110 px of room the header has no project crumb and slash, and a new thread's bar says "New thread";
   header tests updated.
4. Fixed: with no room beside the conversation the right panel lies over it (t3code's narrow sheet); tested in
   the workspace size tests.
5. Fixed: the row says "1 waiting" (amber); its spoken name keeps "for you".
6. Fixed: what paints to the settings modal's edges rounds its corners.
7. Fixed: the screen says what to do, shows the error as a sentence in a wider column and has **Open data folder**;
   the sidebar says "Threads could not be read."
8. Fixed: notices stand top right, under the title bar; test and user guide follow.
9. Partly: the delete question is "Delete this thread?" with the name in its text. One design for all three: GAPS 3.35.
10. Fixed: the first name of the request's line goes to the hidden line where it has under 48 px, instead of being
    clipped.

Minor, fixed: 12 (an icon each for the app's and report commands), 13 ("Summarise"; "Compact" stays, it is the
command's name), 14, 15 (unit words one width), 16 (one line height for description, note and status), 17 (the
"memory.db" words only), 19 (no ids; still searched), 21 ("Open or copy"), 23, 25 (**Try again**, a capital),
26 ("Loading…"), 27 (the folder chip), 29 (with the toolbar's buttons at 28 px), 30, 33, 35 ("a step failed"),
37 ("Effort: Medium", "Extra high"), 38 (**Add endpoint** outlined), 41, 42, 43, 44, 45 (files toolbar, changed
files' fold button), 46 (failed turn's icon, a notice's ✕, the command block's wrap and Copy).

Minor, GAPS 3.35: 11, 17 (the project's path), 18, 20, 22, 24, 28, 31, 32, 34, 39, 40, 45 (find bar and Send now
at large text), and 25's message box, 27's monogram. 36 is as CP12.8 decided (the word moves to a second line that
is not drawn).

Harness: `composer-at-menu` now types into the box, and its render shows the menu.

**Checks after the second pass.** `cargo test -p athena`: 1529 passed, 0 failed, 6 ignored, after the four tests that read the old words
were updated (the delete question, "1 waiting" twice, the icon list); one more test (`sentence`, a file name keeps
its case) was added after and run on its own. `scripts/native/check.ps1`: build and layout
tests pass, check-names ok, check-docs ok (37 documents, 1008 links); it fails on the snapshots only. **No
baseline was accepted.** New, without a baseline: `states-{app,composer,files,palette,settings,sidebar,thread,
toast,welcome}-t3-{dark,light}.actual.png`. Changed (each `.diff.png` and `.actual.png` in
`target\claude\snapshots\`), in `-t3-dark` and `-t3-light`:
`athena-{agents,learned,memory,skills,staging}`, `composer-{asks,commands,menus,models,subagent-asks}`,
`file-finder`, `new-thread`, `palette`, `panel-{files,files-edit,folders,skill,subagent,subagents-narrow}`,
`project-dialog`, `settings`, `settings-modal`, `settings-modal-narrow`, `settings-updates`, `sidebar-more`,
`thread`, `thread-{activity,background,details-skills,details-subagents,edge,live,live-output,readable}`,
`thread-tools-{command,edit,group,long}`, `toast`, `welcome`; and `thread-delta.diff.png`,
`thread-activity-delta.diff.png`, `thread-live-output-delta.diff.png`. Looked at (dark): thread, athena-memory,
sidebar-more, new-thread, project-dialog, composer-asks, welcome, panel-subagents-narrow, thread-tools-group,
thread-readable, thread-details-subagents, composer-commands, toast, thread-background: the changes are the
fixes above.

For the user, added to the checklist: at 640 px open the right panel (it lies over the conversation, the same
button closes it); delete a thread (the new question); a notice appears top right; `/` shows an icon per command.

### Visual check (Sonnet 5.6)

All 101 differences looked at (83 changed, 18 new), from the images of the first run after the second pass.
99 are expected, 2 are not (`states-app`, made before the last capitalisation fix).

- athena-agents-t3-dark: expected — status and note line height evened; rows below move a few px
- athena-agents-t3-light: expected — status and note line height evened; rows below move a few px
- athena-learned-t3-dark: expected — same line-height shift
- athena-learned-t3-light: expected — same line-height shift
- athena-memory-t3-dark: expected — "memory.db's history" is now "its history"; line-height shift
- athena-memory-t3-light: expected — "memory.db's history" is now "its history"; line-height shift
- athena-skills-t3-dark: expected — line-height shift; the error text and Save/Cancel move up
- athena-skills-t3-light: expected — line-height shift; the error text and Save/Cancel move up
- athena-staging-t3-dark: expected — line-height shift
- athena-staging-t3-light: expected — line-height shift
- composer-asks-t3-dark: expected — placeholder now "Or type your own answer"
- composer-asks-t3-light: expected — placeholder now "Or type your own answer"
- composer-commands-t3-dark: expected — "Summarise"; an icon per command in place of the ⌘ and chart signs
- composer-commands-t3-light: expected — "Summarise"; an icon per command in place of the ⌘ and chart signs
- composer-menus-t3-dark: expected — "Effort: Medium/Minimal", "Extra high"
- composer-menus-t3-light: expected — "Effort: Medium/Minimal", "Extra high"
- composer-models-t3-dark: expected — "Extra high"
- composer-models-t3-light: expected — "Extra high"
- composer-subagent-asks-t3-dark: expected — placeholder now "Or type your own answer"
- composer-subagent-asks-t3-light: expected — placeholder now "Or type your own answer"
- file-finder-t3-dark: expected — "No matching files" without the full stop; sub-pixel shift at the bold match
- file-finder-t3-light: expected — "No matching files" without the full stop; sub-pixel shift at the bold match
- new-thread-t3-dark: expected — folder chip moved to line up with the box's text; branch pop-up unchanged
- new-thread-t3-light: expected — folder chip moved to line up with the box's text; branch pop-up unchanged
- palette-t3-dark: expected — sub-pixel shift after the bold match
- palette-t3-light: expected — sub-pixel shift after the bold match
- panel-files-edit-t3-dark: expected — toolbar icon buttons now 28 px
- panel-files-edit-t3-light: expected — toolbar icon buttons now 28 px
- panel-files-t3-dark: expected — toolbar icon buttons now 28 px
- panel-files-t3-light: expected — toolbar icon buttons now 28 px
- panel-folders-t3-dark: expected — toolbar icon buttons now 28 px
- panel-folders-t3-light: expected — toolbar icon buttons now 28 px
- panel-skill-t3-dark: expected — table cells padded 12 px
- panel-skill-t3-light: expected — table cells padded 12 px
- panel-subagent-t3-dark: expected — command block 8 px shorter (wrap/Copy centred); bottom-anchored content shifts with it
- panel-subagent-t3-light: expected — command block 8 px shorter (wrap/Copy centred); bottom-anchored content shifts with it
- panel-subagents-narrow-t3-dark: expected — same command-block shift
- panel-subagents-narrow-t3-light: expected — same command-block shift
- project-dialog-t3-dark: expected — "Remove project" now on the left edge
- project-dialog-t3-light: expected — "Remove project" now on the left edge
- settings-modal-narrow-t3-dark: expected — new built-in themes wording
- settings-modal-narrow-t3-light: expected — new built-in themes wording
- settings-modal-t3-dark: expected — even line height at large text; new theme wording
- settings-modal-t3-light: expected — even line height at large text; new theme wording
- settings-t3-dark: expected — unit words one width, so some descriptions wrap differently ("(1 to / 3,650)."); "Open or copy"; line heights
- settings-t3-light: expected — unit words one width, so some descriptions wrap differently ("(1 to / 3,650)."); "Open or copy"; line heights
- settings-updates-t3-dark: expected — "Up to date" badge gone; "Debug · Windows · x86_64"
- settings-updates-t3-light: expected — "Up to date" badge gone; "Debug · Windows · x86_64"
- sidebar-more-t3-dark: expected — "Delete this thread?" with the name in the text
- sidebar-more-t3-light: expected — "Delete this thread?" with the name in the text
- states-app-t3-dark: unexpected — "Loading…" is right; the failure screen says "Sessions.db" (capital), made before the last capitalisation fix: render again before accepting. It has no **Open data folder** button because the fixture has no data folder.
- states-app-t3-light: unexpected — "Loading…" is right; the failure screen says "Sessions.db" (capital), made before the last capitalisation fix: render again before accepting. It has no **Open data folder** button because the fixture has no data folder.
- states-composer-t3-dark: expected — new: model picker loading, failed and no match
- states-composer-t3-light: expected — new: model picker loading, failed and no match
- states-files-t3-dark: expected — new: loading, read failed, empty folder, long names, file loading, too large
- states-files-t3-light: expected — new: loading, read failed, empty folder, long names, file loading, too large
- states-palette-t3-dark: expected — new: palette states
- states-palette-t3-light: expected — new: palette states
- states-settings-t3-dark: expected — new: keybindings, data, loading, could not read, archived, memory loading and failed, no skills, staging loading (the two failure screens have no Try again: Look 2, 10)
- states-settings-t3-light: expected — new: keybindings, data, loading, could not read, archived, memory loading and failed, no skills, staging loading (the two failure screens have no Try again: Look 2, 10)
- states-sidebar-t3-dark: expected — new: sidebar states
- states-sidebar-t3-light: expected — new: sidebar states
- states-thread-t3-dark: expected — new: thread could not be loaded, with Try again
- states-thread-t3-light: expected — new: thread could not be loaded, with Try again
- states-toast-t3-dark: expected — new: long and stacked notices top right, over the user's bubble
- states-toast-t3-light: expected — new: long and stacked notices top right, over the user's bubble
- states-welcome-t3-dark: expected — new: welcome states (raw JSON error and no retry are GAPS 3.35)
- states-welcome-t3-light: expected — new: welcome states (raw JSON error and no retry are GAPS 3.35)
- thread-activity-delta: expected — tighter command block (delta theme)
- thread-activity-t3-dark: expected — tighter command block, buttons moved up
- thread-activity-t3-light: expected — tighter command block, buttons moved up
- thread-background-t3-dark: expected — tighter command blocks
- thread-background-t3-light: expected — tighter command blocks
- thread-delta: expected — table cell padding (delta theme)
- thread-details-skills-t3-dark: expected — "by you and the agent"
- thread-details-skills-t3-light: expected — "by you and the agent"
- thread-details-subagents-t3-dark: expected — "1 waiting"
- thread-details-subagents-t3-light: expected — "1 waiting"
- thread-edge-t3-dark: expected — tighter command blocks; failed-turn icon centred
- thread-edge-t3-light: expected — tighter command blocks; failed-turn icon centred
- thread-live-output-delta: expected — tighter command block (delta theme)
- thread-live-output-t3-dark: expected — tighter command block, buttons moved up
- thread-live-output-t3-light: expected — tighter command block, buttons moved up
- thread-live-t3-dark: expected — table cell padding
- thread-live-t3-light: expected — table cell padding
- thread-readable-t3-dark: expected — Field/Value table padding
- thread-readable-t3-light: expected — Field/Value table padding
- thread-t3-dark: expected — table cell padding
- thread-t3-light: expected — table cell padding
- thread-tools-command-t3-dark: expected — command block line gap tighter, buttons moved up
- thread-tools-command-t3-light: expected — command block line gap tighter, buttons moved up
- thread-tools-edit-t3-dark: expected — diffs shift by a few px
- thread-tools-edit-t3-light: expected — diffs shift by a few px
- thread-tools-group-t3-dark: expected — "· a step failed" in place of the red ×
- thread-tools-group-t3-light: expected — "· a step failed" in place of the red ×
- thread-tools-long-t3-dark: expected — long path wraps one segment earlier; Open diff and copy icons shift
- thread-tools-long-t3-light: expected — long path wraps one segment earlier; Open diff and copy icons shift
- toast-t3-dark: expected — "queued message"; warning triangle on the failure
- toast-t3-light: expected — "queued message"; warning triangle on the failure
- welcome-t3-dark: expected — endpoint descriptions wrap a little differently
- welcome-t3-light: expected — endpoint descriptions wrap a little differently

### Look 2 (Sonnet 5.6)

Paths are under `target\claude\renders\` unless they start with `snapshots\`.

**Look 1's fixes in the renders.** Seen: 1 (tables at text 18), 3 (header without the crumb), 4 (panel over the
conversation at 640), 5 ("1 waiting"), 6 (rounded corners, light Settings), 8 (notices top right), 9 ("Delete this
thread?"), 10's cut name. Not fully: 10 (flaw 1 below). 7: the text shows; **Open data folder** is in no render, story,
snapshot or test (the fixture has no data folder), so only the code (`workspace.rs`) says it is there.

**The three layout choices.** Notices: the title bar's buttons stay clear; what is under them does not (flaw 3).
Panel over the conversation: fine, its button stays reachable. Narrow header without the crumb: fine.

**Bad**

1. Thread, the "waiting" line at text 18: the command loses its last character with no "…" ("ping -n 60 127.0.0."
   before **Details**; whole at text 14). This is the second half of Look 1's flaw 10.
   `stories\thread-now--t3-dark--t18-s100.png` and `--t3-light--`, first state.
2. First run with no project, 640 px at text 18: **Add project** and **Start without a project** are wider than their
   column; the blue one touches the sidebar's edge and the other's right border is off the window.
   `all\start-no-projects\t3-light-w640-t18-s150.png` (`sidebar/empty.rs`, the row does not wrap).

**Minor**

3. Notices cover the thread details card's rows (**Open in**, branch, **Push**) for 5 to 10 s, a loading one until it
   is done. With the panel open they would cover its tabs and toolbar (from the code; no render has both). At 640 px a
   notice reaches a few px over the sidebar's edge. `sheets\toasts--t3-light--s150.png`,
   `all\toasts\t3-dark-w640-t14-s100.png`.
4. Subagent pane, a low pane at text 18: the question card's **Send** is half under the message box, with no sign that
   the card scrolls. `stories\panel-subagent--t3-dark--t18-s100.png`, second row, first state.
5. Subagent pane, an earlier subagent with names only: a failed step is marked by red alone ("Ran a command").
   The same image, last state.
6. "summarizing" and "summarizes" beside "Summarise": the compaction status line, `/compact`'s refusal and
   `/context`'s text (`core/src/stream.rs`, `core/src/commands.rs`, `thread/composer/model.rs`).
   `stories\thread-compaction--t3-dark--t18-s100.png`.
7. Retry line at text 18: "Trying again in 12 seconds · Attempt 2…" is cut where it could wrap.
   `stories\thread-retry--t3-dark--t18-s100.png`.
8. Python picker at text 18: the search hint is cut mid-word with no "…" ("…for the project roo").
   `stories\python-selector--t3-light--t18-s100.png`.
9. Settings, Providers at text 18: an endpoint's second line wraps so that it starts with the "·".
   `stories\settings--t3-light--t18-s100.png`, second row.
10. "The settings could not be read" and "This page could not be read" offer nothing to do next (no **Try again**).
    `snapshots\states-settings-t3-dark.actual.png`.

**Not covered.** The diff page. Most stories at text 12; at 150% only a few stories and about half the screen sheets
(dark Settings sheets not). Only some of the 1920 singles. The t3code hover, picker, subagent-pane, tree and navigator
images were not compared side by side. Hover and focus states were hardly judged. Nothing was re-rendered, and the
running app was not driven (so motion and scrolling are unjudged).

### Third pass (Sonnet 5.6, effort high): what each flaw of Look 2 got

All ten fixed.

1. The names of the waiting line are painted with their own "…": GPUI's ellipsis measures every character in the
   element's font, so a command in the code font lost its end with no mark (`thread/now.rs`, `cut_line`).
2. An empty screen's row of buttons wraps (`design/empty_state.rs`); test at 640 px and the largest text.
3. Notices stand beside the right panel and the thread details card, narrower (down to 280 px) and closer to the edge
   where the conversation is small. Where there is no room beside, they still lie over (GAPS 3.35). Test.
4. A subagent's question and choices scroll; the field and **Send** stay in sight, in the lowest window too (the pane's
   test checks it there now).
5. A failed step of a names-only subagent says "· failed".
6. "summarising", "summarises" everywhere the app says it, and in the user guide.
7. The retry line wraps.
8. The Python list is wider at a larger text size, never wider than the window.
9. The spaces before an endpoint's "·" do not break.
10. Both failure pages of Settings have **Try again**. Test.

**Open data folder** now shows in a render (`app-failed`) and a story state (`states-app`, failed): both name a data
folder that is only shown, nothing is written to it. A workspace test asserts the button with a data folder and its
absence without. The visual check's two "unexpected" (`states-app`) are of the capitalisation fix, in these pictures.

**Checks after the third pass.** Renders: 6068. `cargo test -p athena` (in `check.ps1`): 1534 passed, 0 failed,
6 ignored; `cargo test -p athena_core`: 494 passed, 0 failed, 2 ignored. `scripts/native/check.ps1`: build, layout
tests, check-names and check-docs ok; it fails on the snapshots only. **No baseline was accepted.** The list of
differences is the second pass's (the one the visual check read) with these changes:

- newly differing: `thread-compaction-t3-{dark,light}` ("summarising");
- other pixels than the visual check saw: `panel-subagent-t3-{dark,light}` ("· failed" only),
  `states-settings-t3-{dark,light}` (**Try again** on the two failure states), `states-app-t3-{dark,light}` (**Open
  data folder**, "sessions.db" in lower case);
- every other image is pixel for pixel the one the visual check read.

For the user, added to the checklist: with the thread details card shown, a notice stands left of it; at the largest
text in a small window, a project-less start screen's two buttons stand one under the other.

### Review (Opus 5.6)

Main had moved (Phases 13 and 14 planned): merged into the branch first, one conflict in PHASES.md. Found
(`/code-review medium`, reading, and the renders) and fixed:

1. **A notice lay over Settings' ✕**, and over the find bar and the open tabs. It starts under each of them now.
2. **The right panel covered the conversation when a window was made narrow.** It lies over it only when asked for
   (`Workspace::right_over`): the button or key opens it there, another thread or a found line puts it away, and it
   stands beside the conversation again when there is room.
3. **The thread details card opened under that panel.** Opening one closes the other.
4. **Try again on a thread that could not be read** did not read its index, skills, to-dos and header again.
5. **The sidebar had no focus ring at all** when the cursor's row was in a closed folder: the list shows its own then.
6. **"Loading…" flashed on every start.** It is said after 150 ms only.
7. **The story of an empty archive showed two archived threads:** the screen's first read put its data over the
   story's. The state's test asks for the empty line now.
8. **A failed start broke the data folder's path** after "(C:". It goes to the next line whole.
9. Two misplaced doc comments, a header that named a file that does not exist, a US spelling in the user guide.

**The done criteria.** The alignment check has six tests on made-up dumps with known faults. The replay is in the
fixture backend only: the app without `--fixture` never makes one. Every state of the inventory has a story. The flaws
of Look 1 and Look 2 were checked by reading the fixes and in a sample of the renders; what is left is GAPS 3.35.

**The three layout choices** (the panel over the conversation, notices beside the card, the panel's file list) look
right in the sheets; the first is kept with fix 2.

New tests: `the_panel_lies_over_the_conversation_only_when_asked_for`, `toasts_keep_clear_of_the_buttons_at_the_top_right`,
`only_a_slow_start_says_so`, `a_cursor_in_a_closed_folder_is_on_no_row`, `try_again_reads_the_whole_thread`.

**Results:** `cargo test -p athena` 1539 passed, 6 ignored; `athena_core` 494; `athena_runtime` 306 and `turns` 387;
`athena-acp` 94 and 68; `cargo build --workspace --locked` ok. 103 images were accepted. Against the pictures of the
third pass only `states-app`, `states-settings` (fixes 7 and 8) and `settings-updates` (the version) changed, and one
theme of each was looked at again; of the others a sample was, the rest are on the visual check's word.
`scripts/native/check.ps1` is green after it. Not done: the renders of `renders.ps1` were not drawn again after these
fixes, and nothing was tried in the running app.

## Window 5 (v0.5.17): checklist for the user

CP12.12, CP12.13 and CP12.14 together, in the real app with a real model. It replaces the three lists above. Window 4's
list (before CP12.12) belongs to the same release.

The agent's work:

1. Ask for a long task in steps: a checklist in the conversation, the step at work named under it, and **To-do list**
   "n of m" in the thread details, whose arrow lists the steps.
2. Ask for a command that prints more than 20 lines: its end shows; **Show all N lines** opens it. Press
   **Wrap long lines** beside **Copy**: the lines scroll instead, also after a restart.
3. Ask for a long file as a code block: it is folded. `Ctrl+F` for a word near its end: it opens.
4. Start a dev server in the background: **Open** in the line under the last message opens the browser, and so does a
   click on the address in the output. Nothing opens by itself.
5. Put a wrong API key in **Providers** and send: "The provider refused the API key.", **Open Providers**, **Retry**,
   and the provider's words under **Details**. Put the right key back.

Finding your way:

6. Let a thread finish while you are in another: the sidebar's top says "1 needs you". Press `F8`.
7. `Ctrl+K` and a word you remember saying: pick a line under **In threads**; the thread opens there.
8. In a long thread, rest on the ring beside the model's name, click it, **Compact now**.
9. **Settings ▸ Usage**: bars for 30 days; switch **Cost** / **Tokens**; point at a bar.
10. Change a file, open **Files** (`Alt+1`): the file has a letter, its folder a dot.

Undo:

11. Archive the thread you are in: the start page has **New thread** and your five newest threads. Press **Undo**.
12. Remove a project, **Undo**. While a reply runs, queue a message, **Remove from queue**, **Undo**.

Every screen in every state:

13. Make the window as narrow as it goes with the right panel open: the conversation stays in view. `Ctrl+Alt+B` lays
    the panel over it, and closes it again. Widen the window: the panel is beside the conversation.
14. In that narrow window open the model list in the message box: all of it is in view.
15. With the thread details shown, archive another thread: the notice stands left of the card.
16. Open **Settings** right after such a notice: **✕** is free.
17. Set **Appearance ▸ Interface text** to 18 and go through the sidebar, a thread and Settings: no words are cut
    without "…".
18. Optional, from the source: `cargo run --bin athena -- --fixture --dev`, send a message: it shows, **Stop** appears
    and ends the reply; a second one sent meanwhile waits and runs after it.
