# Changelog

## Unreleased (planned 0.5.1)

- **Text sizes in pixels.** Settings > Appearance has a size for each kind of text instead of
  the two percentages: **Interface text** (14 px), **Conversation text** (14 px; the message box
  is a pixel larger, so it grew from 14 to 15 px) and **Code text** (13 px), each with **-** and
  **+**, and **Reset**. A size you chose before is kept: the old percentage becomes the pixels it
  drew with.
- **`Ctrl+=` / `Ctrl+-` / `Ctrl+0`** make every text a pixel larger or smaller, or reset them,
  as in Zed (`Ctrl++` works too); also in the command palette and from the terminal.
- **A rounded app icon**, like Windows 11's own (taskbar, Start menu, Alt+Tab, the installer).
- **No icon at the top left** of the window: the title bar and the sidebar show the name only.
- **Shorter tooltips** on buttons ("Refresh", "Skip the question", "Nothing to push").
- **Bundled skills:** `dogfood` and `sdlc-review` are no longer bundled (they needed a browser
  tool and a kanban board Athena does not have; a copy already in your skills folder stays), and
  the others no longer point at tools, skills or chat apps Athena does not have.
- **Staging named right:** the curator's **Apply its proposals without asking** and `/memory` now
  send you to **Settings ▸ Staging** (they named pages that no longer exist).
- **Smoother running indicators:** the spinning ring and the three dots both draw at 90 frames a
  second (60 and 30 before), where the display is that fast.

## 0.5.0 (2026-12-10): Athena

The app has a new name, **Athena**, and is now one native app: a Rust window (GPUI) over the same
agent backend, with nothing hosted and no accounts. This release is a clean break from 0.4.x:
Athena starts empty under its own names and does not read the old data.

### What you must do
- **Set up again in Athena:** add your endpoints and re-enter their API keys (Settings >
  Providers; keys are stored in Windows Credential Manager under the service `athena`), add your
  projects again, and copy any memory notes or skills you want to keep by hand from the old app's
  data folder under `%APPDATA%` into Athena's (`%APPDATA%\athena`; see
  [docs/user/data-and-troubleshooting.md](docs/user/data-and-troubleshooting.md)).
- In your repositories, Athena reads `.athena` folders and ATHENA.md or .athena.md instruction
  files: rename the old ones if you used them. The data folder override is `ATHENA_HOME`, and every
  other environment setting starts with `ATHENA_`.
- **Uninstall the old app** (Settings > Apps > Installed apps, under its old name) when you no
  longer need it: Athena installs beside it and does not replace it. Delete the old data folder and
  its Credential Manager entries once you are sure you have what you need.

### Athena
- **One app.** The web-page app (Tauri and WebView2) and its page server are retired; the native
  app that was a preview in 0.4.5 is now the app (`athena.exe`). The older GPUI app is gone too.
- **The editor agent stays:** `athena-acp.exe` lets Zed and t3code use Athena over the Agent Client
  Protocol, on the same data folder ([docs/user/editors.md](docs/user/editors.md)).
- **A new installer:** a per-user NSIS installer (no administrator prompt) into
  `%LOCALAPPDATA%\Programs\Athena`, with a Start menu shortcut, an optional desktop shortcut, an
  "Installed apps" entry and an uninstaller. Installing, updating and uninstalling never touch your
  data. Both exes carry their name and version (Task Manager shows "Athena").
- **A user guide** in [docs/user/](docs/user/README.md): getting started, providers and models,
  modes and approvals, projects and threads, skills, memory, the panes, settings, shortcuts,
  editors, data and troubleshooting.
- **The `athena` skill**, bundled and installed into your skills folder: it tells the agent how
  Athena is set up and changed (where settings and data live, how to add an endpoint, a skill, a
  memory note, a theme; how the code fits together).
- The new name and icon everywhere: the title bar, the sidebar, the welcome page, notifications.

### Fixed and improved after the 0.4.5 preview (the trial)
- **Threads:** a details card per thread, projects as containers (with or without a folder,
  threads moved between projects), smoother scrolling, long prompts folded, a message navigator,
  retry from a message.
- **Tool cards and activity:** clearer command and edit cards, activity rings and dots that move
  smoothly, selection and right-click menus in tool output and in every text field.
- **Composer and attachments:** drop files anywhere on the window, large files copied in the
  background, file chips, image input per model with an override, the mode's description and the
  branch under the message box.
- **The diff pane:** the file list first, only opened files' hunks, whole-row headers, a Branch
  scope.
- **Settings** as a large dialog over the window, with a Usage button, **text size and density**,
  and the curator's last run in words.
- One cached list of each endpoint's models (no wait when a menu opens), a gear to edit a project,
  dividers in the sidebar.

### Known limits
- Windows 10/11 x64 only. The installer is not code-signed: SmartScreen warns about an unknown
  publisher ("More info" > "Run anyway").
- A screen reader finds the controls but not the text of messages, tool output or the terminal.
- MCP servers cannot be added from the app; checkpoints are taken but there is no restore screen
  yet ([GAPS.md](GAPS.md)).

## Before Athena (0.1 to 0.4.x)

Releases 0.1.0 to 0.4.6 came out under the project's earlier name, as a web-page desktop app on a
Rust backend, with the native app added as a preview in 0.4.5. Along the way they brought the
request-frugal agent loop (daily request limits, budget profiles, provider fallback), the
self-improvement loop (a review after a session, the skill curator, staging of writes that follow
untrusted content), memory in a database with tiers and a local index, the path policy and the
optional low-integrity shell sandbox. Their notes are in this file's git history and on the
repository's GitHub releases.
