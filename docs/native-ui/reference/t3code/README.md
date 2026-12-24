# t3code reference screenshots

Supplied by the user as the visual ground truth for the native UI (see [README.md](../../README.md)). **Dark theme only so far.** Window size and scale were not
recorded: measure from the image (pixel size) and don't assume 100% scale.

## The set is not complete, and that is fine

The user took what was quick, not an exhaustive list. **If a screenshot you need is missing, take it
yourself:** t3code is at `C:\Users\alexandros\repos\t3code` (MIT; `apps/web` is the UI). The user has t3code installed and
allows you to use it (their instance and data included, user 2026-11-18; see its README). Change
nothing in it that they would notice afterwards (settings, threads, projects): look, toggle the
theme and put it back. Put it in the state you need and capture the one element or area you need
(cropped, not the whole window unless the frame itself is the subject). Save it here with the naming
below and add a row to the table. Light theme is only worth taking when a checkpoint needs it
(t3code has a light theme: toggle it in its settings). Stop and close only the processes you started.

## Naming

`<screen-or-component>-<detail>[-<light|dark>][-<state>].png`. A file with no theme suffix is dark.

## Files

The "Shows" column is inferred from the file names; the first reader who looks at an image corrects
its row if it is wrong.

| File | Shows |
|---|---|
| `app-empty-dark.png` | Whole window, empty thread (frame, sidebar, empty main area) |
| `app-thread-dark.png` | Whole window with a thread open |
| `app-thread-options.png` | Thread menu / options |
| `app-terminal-open.png` | Terminal drawer open |
| `app-sidebar_closeup-dark.png` | Sidebar close-up |
| `app-sidebar_collapsed.png` | Sidebar collapsed |
| `app-codeblock_closeup-dark.png` | Corrected by CP4.1: "Worked for 1.9s", two Python code blocks (language icon left, wrap and copy right), inline code between them |
| `app-hover_reply_closeup-dark.png` | Corrected by CP4.1: the hover footer under a reply: copy, branch and reply icons, then the time (`6:25 PM`) |
| `sidebar.png` | Sidebar |
| `sidebar-right.png` | Right sidebar / panel |
| `sidebar-diff.png`, `sidebar-diff-content.png` | Diff panel and its content |
| `sidebar-filetree.png` | File tree panel |
| `sidebar-thread-details.png`, `sidebar-thread-details-hover.png` | Corrected by CP2.2: the thread details card (Open in Zed, branch, Commit, Changes, Context), a glass panel |
| `button-session-variants-default.png` | Corrected by CP2.2: the three ghost icon buttons of the sidebar's search row (filter, add folder, new thread) |
| `button-session-variants-hover.png` | Not looked at |
| `button-session-variants-selected.png` | Corrected by CP2.2: three thread rows (project monogram and name, time; bold title; branch), the middle one selected |
| `button-sidebar_toggle-hover.png` | Corrected by CP2.2: the topbar's three panel toggles (the middle one hovered, with its "Toggle terminal drawer (Ctrl+J)" tooltip) and the Windows caption buttons |
| `buttons-sidebar-down.png` | Sidebar footer: settings, source control and usage icons, refresh at the right |
| `composer-model-picker.png`, `composer-model-picker-permission.png` | Composer model picker, and with the permission selector |

Most native screens were built without a new capture (t3code's window cannot be driven by an implementer): they follow t3code's
source, named in each module's header, checked against the screenshots above for colour and density. A reviewer should
say what differs. Not covered by any screenshot: the light theme, the button variants and sizes in the design system's sense,
the title bar and caption buttons, the command palette, toasts, tooltips, badge and kbd, empty states, the approval and
question panel, the settings modal and the diff scope switch. Take them when a checkpoint needs them.

## Added 2026-12-01 (orchestrator, with computer control of the user's t3code, no prompt sent)

Taken from the user's installed t3code at the start of CP8.2, with the user's permission. State changed and put back
(window maximised then restored, the "Settled" list expanded then collapsed, the details card toggled).
JPEG crops (the screen is about 3440 px wide; these are at the capture's scale: measure from the image).

| File | Shows |
|---|---|
| `thread-details-card-dark.jpg` | The top-right box of a thread: panel toggles and caption buttons above, then the card: "Open in Zed" (with a menu arrow), "Add project script", branch `main` (menu), "Push" (menu), "Changes vs origin/main +233 -2", and the context meter "Context [bar] 27k / 200k" |
| `app-thread-details_open-maximized-dark.jpg` | Whole maximised window with that card open at the top right, the message navigator (small marks at the left of the thread), an error banner, a user message, a provider error row, the composer |
| `app-message_navigator-hover-dark.jpg` | The message navigator column (short horizontal marks, one per user message, the active one longer) with its hover card: the message's first words as a title and its start below |
| `composer-footer_branch-dark.jpg` | The composer of a new thread and the row under it: folder icon "Current checkout" at the left; branch icon "master" and "Full access" at the right |

## Added 2026-12-01 (user, for CP8.2.5): the thread details card

| File | Shows |
|---|---|
| `details-ours-grey-chevron_hover.png` | OUR card (CP8.2, grey theme): "Open in editor" with the chevron hovered as a separate small rounded box, Context 21.7k / 256k |
| `details-changes-hover.png` | t3code, dark: the Changes row hovered (one long rounded highlight over the row, chevron part included), tooltip "Uncommitted" over the row and a table tooltip below it: Code +6,145 -0, Tests +149 -0, Generated +476 -0, Total +6,770 -0 |
| `details-commit-hover.png` | t3code: the Commit row hovered: one long highlight, the chevron part lighter; tooltip "Commit" |
| `details-branch-hover.png` | t3code: the branch row (master) hovered: same shape, chevron part lighter |
| `details-open_chevron-hover.png` | t3code: "Open in Zed" (Zed icon) split button with its chevron hovered, tooltip "Choose editor" |
| `details-open_menu.png` | t3code: the editor menu: Zed (Zed icon, Ctrl+O), File Explorer (yellow folder icon) |

## Added 2026-12-24 (planner of Phase 12, with computer control of the user's t3code, prompts sent)

Subagents and background work, taken at the user's request with OpenCode and a free model in "No
project". Crops of a screen capture at about 0.61 of the real size (100 px here are 163 CSS px), so
sizes come from t3code's source and not from these; the panes and close-ups are at 1.14 to 1.3 times
that capture. Left behind in t3code: the threads "Parallel subagent test" and "Subagent delegation test".

| File | Shows |
|---|---|
| `subagents-thread-running.png` | Two subagents running: a line each, "Waiting on 2 subagents" with Details and Stop at the end of the conversation, "Lineage · 2 running" in the details card |
| `subagents-thread-done-expanded.png` | The same turn when done, "Worked for 11s" opened: the ended lines with ticks, "Finished" lines where the agent was told |
| `subagents-thread-pane-composer.png` | A subagent t3code started, open in the right panel, with the full composer and red Stop; Details open in the conversation |
| `subagents-panel-list.png` | The Subagents tab: one running, one done, the counts at the bottom |
| `subagents-pane-running-readonly.png`, `subagents-pane-done-readonly.png` | A subagent of OpenCode's own, running (its task unfolded) and done: the read-only bar at the bottom |
| `subagents-pane-continued.png` | A subagent steered by the user, ended, then continued by the main agent |
| `subagents-approval-both.png` | Two subagents that need approval: on their lines, above the main composer, and in the pane ("Send a message to decline and redirect the agent") |
| `background-line-details.png` | Details open: a subagent's row and a command with its live output |

The same evening, for the polish checkpoints (CP12.7 to CP12.10):

| File | What it shows |
|---|---|
| `palette-actions.png` | The command palette: an icon for each action, keys on the right, the line of keys at the bottom |
| `composer-model-picker-favourites.png` | The model picker: star, provider column, readable names, reasoning beside them |
| `composer-slash-commands.png` | `/`: commands only, one line each (skills are under `$`) |
| `new-thread-composer-row.png` | A new thread: folder, branch and access under the message box |
