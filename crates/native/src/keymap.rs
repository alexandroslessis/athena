//! Actions and keybindings. Every user-visible action is a GPUI action with a name; the one
//! table here ([`COMMANDS`]) lists them with their title, their default shortcuts and the t3code
//! command they follow, and is what the command palette lists and what [`bind`] registers.
//!
//! **The default keys are Zed's JetBrains keymap** (CP8.2, the user's request): Zed's
//! `assets/keymaps/linux/jetbrains.json` laid over `default-windows.json`, read for which key each
//! JetBrains action has, and mapped onto the actions *this* app has (the table below is ours,
//! written from that reading; no Zed code). A command can have several keys: the first is the one
//! the palette, the tooltips and the Keybindings page show, the others also work. Where JetBrains
//! has no equivalent the key of earlier checkpoints (t3code's, `mod` read as `Ctrl`) stays:
//! `Ctrl+K` and `Ctrl+N` are such (JetBrains uses them for the commit window and "Go to class",
//! which this app does not have); `Ctrl+Shift+P`, `Ctrl+P` and `Ctrl+,` stay as second keys (Zed's
//! own defaults, and what the earlier builds used). Keys Windows already uses are never bound
//! (see [`RESERVED`]).
//!
//! | Command | Keys (the first is shown) | From |
//! |---|---|---|
//! | Show all actions | `Ctrl+Shift+A`, `Ctrl+Shift+P` | JetBrains "Find Action"; Zed default |
//! | Open command palette (threads, projects, actions) | `Ctrl+K` | t3code |
//! | New thread | `Ctrl+N` | t3code; Zed's agent panel |
//! | Toggle sidebar | `Ctrl+B` | Zed left dock |
//! | Toggle right panel | `Ctrl+Alt+B` | Zed right dock |
//! | Show project files | `Alt+1`, `Ctrl+Shift+E` | JetBrains "Project"; Zed default |
//! | Show changes | `Alt+0`, `Ctrl+Shift+G` | JetBrains "Git" window; Zed default |
//! | Open in editor | `Ctrl+O` | t3code `editor.openFavorite` |
//! | Go to file | `Ctrl+Shift+N`, `Ctrl+E`, `Ctrl+P` | JetBrains "Go to File", "Recent Files"; Zed default |
//! | Open settings | `Ctrl+Alt+S`, `Ctrl+,` | JetBrains "Settings"; Zed default |
//! | Cycle theme | `Ctrl+Alt+Shift+A` | ours |
//! | Focus next / previous region | `F6`, `Shift+F6` | t3code |
//! | Increase / decrease / reset text size | `Ctrl+=` (`Ctrl++`), `Ctrl+-`, `Ctrl+0` | Zed default (v0.5.1) |
//! | Find in thread | `Ctrl+F` | JetBrains "Find"; Zed and every browser (CP10.7) |
//! | Next tab / previous tab (the most recent order) | `Ctrl+Tab`, `Ctrl+Shift+Tab` | Zed default (`tab_switcher::Toggle`, CP11.5) |
//! | Close tab | `Ctrl+W` | Zed default (`pane::CloseActiveItem`) |
//! | Reopen closed tab | `Ctrl+Shift+T` | Zed default (`pane::ReopenClosedItem`) |
//! | Go to the next thread that needs you | `F8` | Zed default (`editor::GoToDiagnostic`: "the next one that wants you", CP12.13) |
//!
//! The four tab commands work only while Settings ▸ General ▸ "Show threads as tabs" is on (the
//! palette lists them only then); `Alt+2` to `Alt+9` (the n-th tab) are bound by
//! [`crate::tabs::bind`]. `Alt+1` stays "Show project files".
//!
//! `Ctrl+F` finds in the part of the window that has the focus: the sidebar's and Settings' own
//! `Ctrl+F` (their filter and search boxes) take it while the focus is in them, as JetBrains'
//! tool windows do; everywhere else it opens the thread's find bar (`thread/find.rs`, whose
//! `Enter`, `Shift+Enter`, `F3`, `Shift+F3` and `Esc` are bound in its own context).
//!
//! JetBrains keys this app has no action for are not bound: Shift Shift (search everywhere; GPUI
//! has no double tap of a modifier), `Ctrl+Shift+F12` (hide all tool windows), `Shift+Escape`
//! (hide the active one), `Ctrl+{` and `Ctrl+}` (previous and next tab), `Ctrl+Alt+Left/Right`
//! (back and forward), `Shift+F6` as rename (`F2` stays the sidebar's), every editor, debugger and
//! run key.
//!
//! t3code: `packages/shared/src/keybindings.ts` (`DEFAULT_KEYBINDINGS`), `apps/web/src/keybindings.ts`
//! (`formatShortcutKeyLabel`), `apps/web/src/shortcuts/commandPaletteCommands.ts` (what the
//! palette lists). No screenshot: the shortcuts show in the palette and tooltips.

use gpui_kit::{Action, App, KeyBinding, assets::IconName};

gpui_kit::actions!(
    athena_native,
    [
        ToggleSidebar,
        ToggleRightPanel,
        OpenCommandPalette,
        OpenActionPalette,
        OpenFileFinder,
        NewThread,
        OpenSettings,
        CycleTheme,
        FocusNextRegion,
        FocusPreviousRegion,
        ShowFilesTab,
        ShowChangesTab,
        ToggleDetails,
        OpenInEditor,
        IncreaseTextSize,
        DecreaseTextSize,
        ResetTextSize,
        FindInThread,
        NextTab,
        PreviousTab,
        CloseTab,
        ReopenClosedTab,
        ShowSubagents,
        NextThatNeedsYou,
    ]
);

/// One command: what the palette shows and what runs.
pub struct CommandDef {
    /// Stable name (`sidebar.toggle`, t3code's where it has one).
    pub id: &'static str,
    /// The title in the palette.
    pub title: &'static str,
    /// The palette group.
    pub group: &'static str,
    /// The default shortcuts in GPUI's spelling (`ctrl-b`); the first is the one shown.
    pub keys: &'static [&'static str],
    /// A GPUI action to dispatch.
    pub make: fn() -> Box<dyn Action>,
    /// Builds the key binding for one of the shortcuts.
    pub bind: fn(&'static str) -> KeyBinding,
    /// The palette's sign for it: every command has its own (CP12.10).
    pub icon: IconName,
    /// Other words the palette finds it by (CP12.10: "dark" finds "Cycle theme").
    pub words: &'static str,
}

macro_rules! command {
    ($id:literal, $title:literal, $group:literal, $keys:expr, $action:expr, $icon:ident, $words:literal) => {
        CommandDef {
            id: $id,
            title: $title,
            group: $group,
            keys: $keys,
            make: || Box::new($action),
            bind: |keys| KeyBinding::new(keys, $action, None),
            icon: IconName::$icon,
            words: $words,
        }
    };
}

/// Every command, in the order the palette lists them.
pub const COMMANDS: &[CommandDef] = &[
    command!(
        "commandPalette.toggle",
        "Open command palette",
        "General",
        &["ctrl-k"],
        OpenCommandPalette,
        Search,
        "search"
    ),
    command!(
        "commandPalette.actions",
        "Show all actions",
        "General",
        &["ctrl-shift-a", "ctrl-shift-p"],
        OpenActionPalette,
        Command,
        "commands"
    ),
    command!("chat.new", "New thread", "Threads", &["ctrl-n"], NewThread, SquarePen, "chat start conversation create"),
    command!(
        "sidebar.toggle",
        "Toggle sidebar",
        "View",
        &["ctrl-b"],
        ToggleSidebar,
        PanelLeft,
        "hide show left threads projects"
    ),
    command!(
        "rightPanel.toggle",
        "Toggle right panel",
        "View",
        &["ctrl-alt-b"],
        ToggleRightPanel,
        PanelRight,
        "hide show diff files side"
    ),
    // After the panel toggles: the palette's first rows (and its gallery story, which shows the
    // first five actions) stay the ones they were.
    command!(
        "files.find",
        "Go to file",
        "Files",
        &["ctrl-shift-n", "ctrl-e", "ctrl-p"],
        OpenFileFinder,
        FileSearch,
        "open find search file"
    ),
    command!(
        "appearance.cycle",
        "Cycle theme",
        "View",
        &["ctrl-alt-shift-a"],
        CycleTheme,
        SunMoon,
        "dark light theme appearance color colour mode"
    ),
    command!(
        "workspace.focusNext",
        "Focus next region",
        "View",
        &["f6"],
        FocusNextRegion,
        ArrowRight,
        "move keyboard area"
    ),
    command!(
        "workspace.focusPrevious",
        "Focus previous region",
        "View",
        &["shift-f6"],
        FocusPreviousRegion,
        ArrowLeft,
        "move keyboard area"
    ),
    command!(
        "settings.open",
        "Open settings",
        "General",
        &["ctrl-alt-s", "ctrl-,"],
        OpenSettings,
        Settings,
        "preferences options config providers models"
    ),
    // CP8.2: JetBrains' tool-window keys. `Alt+1` opens the project (files) tool window and,
    // pressed again while it shows, closes it, as the IDE does; `Alt+0` the same for changes.
    command!(
        "files.show",
        "Show project files",
        "View",
        &["alt-1", "ctrl-shift-e"],
        ShowFilesTab,
        FolderTree,
        "tree explorer browse"
    ),
    command!(
        "changes.show",
        "Show changes",
        "View",
        &["alt-0", "ctrl-shift-g"],
        ShowChangesTab,
        FileDiff,
        "diff git review"
    ),
    command!(
        "details.toggle",
        "Toggle thread details",
        "View",
        &[],
        ToggleDetails,
        Info,
        "info card context branch"
    ),
    // CP8.2.5: t3code's `editor.openFavorite` (`Mod+O`): the thread's folder in the editor the
    // details card's "Open in" button names. `Ctrl+O` is free in JetBrains' and Zed's keymaps
    // here (JetBrains' "Override methods" has no equivalent in this app).
    command!(
        "editor.openFavorite",
        "Open in editor",
        "Files",
        &["ctrl-o"],
        OpenInEditor,
        ExternalLink,
        "zed code cursor folder ide"
    ),
    // v0.5.1: Zed's font size keys (`zed::IncreaseBufferFontSize` and its kin in
    // `default-windows.json`), which here move every text size of Settings > Appearance by a
    // pixel at once. `Ctrl++` is the same key as `Ctrl+=` with Shift on a US keyboard.
    command!(
        "textSize.increase",
        "Increase text size",
        "View",
        &["ctrl-=", "ctrl-+"],
        IncreaseTextSize,
        AArrowUp,
        "zoom in font bigger larger"
    ),
    command!(
        "textSize.decrease",
        "Decrease text size",
        "View",
        &["ctrl--"],
        DecreaseTextSize,
        AArrowDown,
        "zoom out font smaller"
    ),
    command!(
        "textSize.reset",
        "Reset text size",
        "View",
        &["ctrl-0"],
        ResetTextSize,
        ALargeSmall,
        "zoom font default"
    ),
    // CP10.7: the find bar over the open thread's timeline. Last in the table, so the palette's
    // first rows stay as they were.
    command!(
        "thread.find",
        "Find in thread",
        "Threads",
        &["ctrl-f"],
        FindInThread,
        TextSearch,
        "search conversation messages"
    ),
    // CP11.5: the session tabs, Zed's keys. Last in the table (the palette's first rows stay);
    // the workspace answers them only while tabs are on, and the palette lists them only then.
    command!("tabs.next", "Next tab", "Tabs", &["ctrl-tab"], NextTab, ArrowRightToLine, "switch thread"),
    command!(
        "tabs.previous",
        "Previous tab",
        "Tabs",
        &["ctrl-shift-tab"],
        PreviousTab,
        ArrowLeftToLine,
        "switch thread"
    ),
    command!("tabs.close", "Close tab", "Tabs", &["ctrl-w"], CloseTab, X, "hide"),
    command!(
        "tabs.reopen",
        "Reopen closed tab",
        "Tabs",
        &["ctrl-shift-t"],
        ReopenClosedTab,
        Undo2,
        "restore undo"
    ),
    // CP12.1: the right panel's Subagents tab. The palette lists it only in a thread that has had a
    // subagent.
    command!(
        "subagents.show",
        "Show subagents",
        "View",
        &[],
        ShowSubagents,
        Bot,
        "agents delegate background"
    ),
    command!(
        "thread.nextNeedsYou",
        "Go to next thread that needs you",
        "Threads",
        &["f8"],
        NextThatNeedsYou,
        Bell,
        "waiting approval question answer failed finished unread attention"
    ),
];

/// Whether command `id` is one of the session tabs' (CP11.5): those work, and are listed, only
/// while tabs are on.
pub fn is_tab_command(id: &str) -> bool {
    id.starts_with("tabs.")
}

/// Keys Windows or the text widgets already use: no command may bind them (`Alt+F4` closes the
/// window, `Ctrl+C/V/X/Z/Y/A` edit text, `Win+...` belongs to the shell).
pub const RESERVED: &[&str] = &[
    "alt-f4",
    "ctrl-c",
    "ctrl-v",
    "ctrl-x",
    "ctrl-z",
    "ctrl-y",
    "ctrl-a",
    "alt-tab",
    "ctrl-alt-delete",
    "ctrl-shift-escape",
    "alt-space",
];

/// Registers every default binding with GPUI (global context, so they work wherever focus is).
pub fn bind(cx: &mut App) {
    let bindings: Vec<KeyBinding> = COMMANDS
        .iter()
        .flat_map(|c| c.keys.iter().map(|keys| (c.bind)(keys)))
        .collect();
    cx.bind_keys(bindings);
}

/// Registers every key binding of the app in the order the app needs: the commands first, the
/// contexts after them. The app and the test that looks for clashes both call this.
pub fn bind_all(cx: &mut App) {
    bind(cx);
    crate::palette::bind(cx);
    crate::panel::files::bind(cx);
    crate::panel::finder::bind(cx);
    crate::sidebar::keys::bind(cx);
    crate::settings::bind(cx);
    crate::thread::header::bind(cx);
    crate::thread::find::bind(cx);
    crate::thread::composer::view::bind(cx);
    crate::thread::branch_menu::bind(cx);
    crate::thread::python_menu::bind(cx);
    crate::thread::item_menu::bind(cx);
    crate::tabs::bind(cx);
    crate::workspace::bind(cx);
}

/// The command called `id`.
pub fn find(id: &str) -> Option<&'static CommandDef> {
    COMMANDS.iter().find(|c| c.id == id)
}

/// The shortcut of `command` as shown to the user (`Ctrl+Shift+A`): its first key.
pub fn shortcut_label(command: &CommandDef) -> Option<String> {
    command.keys.first().and_then(|keys| label_of(keys))
}

/// The label of one key spelling (`ctrl-shift-p` is `Ctrl+Shift+P`).
fn label_of(keys: &'static str) -> Option<String> {
    let keystroke = gpui_kit::Keystroke::parse(keys).ok()?;
    Some(crate::design::kbd::chord_label(&keystroke))
}

/// Every shortcut of `command` as shown to the user, the main one first.
pub fn shortcut_labels(command: &CommandDef) -> Vec<String> {
    command.keys.iter().filter_map(|k| label_of(k)).collect()
}

/// A tooltip for the control that runs command `id`: `text` and the shortcut in parentheses
/// (`Toggle right panel (Ctrl+Alt+B)`), from the keymap, so a rebinding changes the tooltip too.
/// Just `text` for a command without a shortcut.
pub fn tooltip(id: &str, text: &str) -> String {
    match find(id).and_then(shortcut_label) {
        Some(shortcut) => format!("{text} ({shortcut})"),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashSet};

    use super::*;

    #[core::prelude::v1::test]
    fn every_default_shortcut_parses_and_is_unique() {
        let mut seen = HashSet::new();
        for command in COMMANDS {
            for keys in command.keys {
                let parsed = gpui_kit::Keystroke::parse(keys)
                    .unwrap_or_else(|e| panic!("{}: {keys:?} does not parse: {e}", command.id));
                // Normalised, so `ctrl-shift-p` and `shift-ctrl-p` count as one.
                let label = crate::design::kbd::chord_label(&parsed);
                assert!(
                    seen.insert(label.clone()),
                    "{label} is bound twice ({})",
                    command.id
                );
            }
        }
    }

    #[core::prelude::v1::test]
    fn command_ids_and_titles_are_unique() {
        let ids: HashSet<_> = COMMANDS.iter().map(|c| c.id).collect();
        let titles: HashSet<_> = COMMANDS.iter().map(|c| c.title).collect();
        assert_eq!(ids.len(), COMMANDS.len());
        assert_eq!(titles.len(), COMMANDS.len());
    }

    #[core::prelude::v1::test]
    fn no_command_takes_a_key_windows_owns() {
        let reserved: HashSet<String> = RESERVED
            .iter()
            .map(|k| crate::design::kbd::chord_label(&gpui_kit::Keystroke::parse(k).unwrap()))
            .collect();
        for command in COMMANDS {
            for label in shortcut_labels(command) {
                assert!(!reserved.contains(&label), "{} binds {label}", command.id);
                // The Windows key belongs to the shell.
                assert!(!label.contains("Win"), "{} binds {label}", command.id);
            }
        }
    }

    /// The defaults are Zed's JetBrains keymap where it has the action, t3code's where it has not
    /// (CP8.2; the table is in the module's header).
    #[core::prelude::v1::test]
    fn the_defaults_follow_the_jetbrains_keymap() {
        let labels = |id: &str| shortcut_labels(find(id).unwrap());
        // The terminal pane is gone (CP11.6); its three keys stay free.
        assert!(find("terminal.toggle").is_none());
        let free = ["ctrl-`", "alt-f12", "ctrl-j"];
        assert!(COMMANDS.iter().all(|c| c.keys.iter().all(|k| !free.contains(k))));
        assert_eq!(labels("files.show"), ["Alt+1", "Ctrl+Shift+E"]);
        assert_eq!(labels("changes.show"), ["Alt+0", "Ctrl+Shift+G"]);
        assert_eq!(labels("commandPalette.actions"), ["Ctrl+Shift+A", "Ctrl+Shift+P"]);
        assert_eq!(labels("files.find"), ["Ctrl+Shift+N", "Ctrl+E", "Ctrl+P"]);
        assert_eq!(labels("settings.open"), ["Ctrl+Alt+S", "Ctrl+,"]);
        // No JetBrains equivalent: the keys of the earlier builds (t3code's), unchanged.
        assert_eq!(labels("sidebar.toggle"), ["Ctrl+B"]);
        assert_eq!(labels("rightPanel.toggle"), ["Ctrl+Alt+B"]);
        assert_eq!(labels("commandPalette.toggle"), ["Ctrl+K"]);
        assert_eq!(labels("chat.new"), ["Ctrl+N"]);
        assert_eq!(labels("workspace.focusNext"), ["F6"]);
        assert_eq!(labels("workspace.focusPrevious"), ["Shift+F6"]);
        assert_eq!(labels("appearance.cycle"), ["Ctrl+Alt+Shift+A"]);
        // Zed's text size keys (v0.5.1).
        assert_eq!(labels("textSize.increase"), ["Ctrl+=", "Ctrl++"]);
        assert_eq!(labels("textSize.decrease"), ["Ctrl+-"]);
        assert_eq!(labels("textSize.reset"), ["Ctrl+0"]);
        // JetBrains' "Find" (CP10.7).
        assert_eq!(labels("thread.find"), ["Ctrl+F"]);
        // Zed's tab keys (CP11.5).
        assert_eq!(labels("tabs.next"), ["Ctrl+Tab"]);
        assert_eq!(labels("tabs.previous"), ["Ctrl+Shift+Tab"]);
        assert_eq!(labels("tabs.close"), ["Ctrl+W"]);
        assert_eq!(labels("tabs.reopen"), ["Ctrl+Shift+T"]);
        // The first key is the one shown.
        assert_eq!(
            shortcut_label(find("files.show").unwrap()).as_deref(),
            Some("Alt+1")
        );
        assert_eq!(
            tooltip("files.show", "Show project files"),
            "Show project files (Alt+1)"
        );
    }

    /// CP8.2: two actions on one key in one key context would make the later registration silently
    /// win. Registers every binding of the app (the Kit's own included) in a headless app and
    /// groups them by key sequence and context.
    #[test]
    fn no_two_actions_share_a_key_in_the_same_context() {
        let mut cx = crate::testing::headless_app();
        cx.update(bind_all);
        let seen: BTreeMap<(String, String), Vec<&'static str>> = cx.update(|cx| {
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            let mut seen: BTreeMap<(String, String), Vec<&'static str>> = BTreeMap::new();
            for binding in keymap.bindings() {
                let keys = binding
                    .keystrokes()
                    .iter()
                    .map(|k| crate::design::kbd::chord_label(k.inner()))
                    .collect::<Vec<_>>()
                    .join(" ");
                let context = binding
                    .predicate()
                    .map_or_else(|| "(global)".to_string(), |p| format!("{p:?}"));
                seen.entry((context, keys))
                    .or_default()
                    .push(binding.action().name());
            }
            seen
        });
        let clashes: Vec<String> = seen
            .iter()
            .filter(|(_, actions)| {
                let distinct: HashSet<_> = actions.iter().collect();
                distinct.len() > 1
            })
            .map(|((context, keys), actions)| format!("{keys} in {context}: {actions:?}"))
            .collect();
        assert!(clashes.is_empty(), "keys with two actions:\n{}", clashes.join("\n"));
        // The test sees the bindings: a table that bound nothing would pass for nothing.
        assert!(seen.len() > COMMANDS.len());
    }

    /// CP8.2: a command's key bound again in a narrower context (a text field, the finder) is
    /// taken there before the command sees it. Lists every such shadowing.
    #[test]
    fn no_text_field_or_list_takes_a_commands_key() {
        let mut cx = crate::testing::headless_app();
        cx.update(bind_all);
        let ours: HashSet<String> = COMMANDS
            .iter()
            .flat_map(|c| shortcut_labels(c))
            .collect();
        let shadowed: Vec<String> = cx.update(|cx| {
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            keymap
                .bindings()
                .filter_map(|binding| {
                    let keys = binding
                        .keystrokes()
                        .iter()
                        .map(|k| crate::design::kbd::chord_label(k.inner()))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let context = format!("{:?}", binding.predicate()?);
                    ours
                        .contains(&keys)
                        .then(|| format!("{keys} in {context}: {}", binding.action().name()))
                })
                .collect()
        });
        // The palette's and the finder's list keys (next and previous row while the list is open,
        // as in Zed and VS Code). Text fields take none: `Ctrl+E`, `Ctrl+P`, `Alt+1` typed in the
        // composer run their command (none of them edits text on Windows). `Ctrl+F` finds in the
        // region that has the focus (CP10.7): the sidebar filters its threads, Settings searches
        // its pages, elsewhere the thread's find bar opens. GPUI Kit's text fields bind it to
        // their own search, which only its code editors have: in ours it goes on up as
        // `input::Search`, and the thread view answers that with its find bar too. While the
        // Python environment list is open, `Ctrl+Shift+A` is its "Add Virtual Environment", as
        // Zed binds `toolchain::AddToolchain` in its toolchain selector (CP11.4); the palette's
        // key works everywhere else.
        let allowed = [
            r#"Ctrl+Shift+A in Identifier("PythonMenu"): python_menu::AddVirtualEnvironment"#,
            r#"Ctrl+Shift+A in Descendant(Identifier("PythonMenu"), Identifier("Input")): python_menu::AddVirtualEnvironment"#,
            r#"Ctrl+F in Identifier("Input"): input::Search"#,
            r#"Ctrl+N in Identifier("CommandPalette"): command_palette::SelectNext"#,
            r#"Ctrl+P in Identifier("CommandPalette"): command_palette::SelectPrevious"#,
            r#"Ctrl+N in Identifier("FileFinder"): command_palette::SelectNext"#,
            r#"Ctrl+P in Identifier("FileFinder"): command_palette::SelectPrevious"#,
            r#"Ctrl+F in Identifier("Sidebar"): athena_sidebar::FocusFilter"#,
            r#"Ctrl+F in Identifier("Settings"): settings::FocusSearch"#,
        ];
        let unexpected: Vec<&String> = shadowed
            .iter()
            .filter(|s| !allowed.contains(&s.as_str()))
            .collect();
        assert!(unexpected.is_empty(), "command keys taken by a context:\n{unexpected:#?}");
        assert_eq!(shadowed.len(), allowed.len(), "{shadowed:#?}");
    }

    /// CP9.4: the user guide's table of shortcuts (`docs/user/shortcuts.md`) is this table: one
    /// row per command, with its title, the shown key in the second column and its other keys in
    /// the third.
    #[core::prelude::v1::test]
    fn the_user_guide_lists_every_shortcut() {
        let guide = include_str!("../../../docs/user/shortcuts.md");
        let rows: Vec<&str> = guide
            .split("## Everywhere")
            .nth(1)
            .and_then(|rest| rest.split("\n## ").next())
            .expect("the guide's \"Everywhere\" section")
            .lines()
            .filter(|l| l.starts_with("| ") && !l.starts_with("| Command"))
            .collect();
        assert_eq!(rows.len(), COMMANDS.len(), "{rows:#?}");
        for command in COMMANDS {
            let row = rows
                .iter()
                .find(|r| r.starts_with(&format!("| {} |", command.title)))
                .unwrap_or_else(|| panic!("no row for {:?} in the guide", command.title));
            let cells: Vec<&str> = row.split(" | ").collect();
            assert_eq!(cells.len(), 3, "{row}");
            let labels = shortcut_labels(command);
            match labels.split_first() {
                Some((shown, others)) => {
                    assert!(cells[1].contains(shown.as_str()), "{row}");
                    for other in others {
                        assert!(cells[2].contains(other.as_str()), "{row}");
                    }
                    let also = cells[2].trim_end_matches('|').trim();
                    let listed = also.split(", ").filter(|k| !k.is_empty()).count();
                    assert_eq!(listed, others.len(), "{row}");
                }
                None => assert!(cells[1].contains("Not bound"), "{row}"),
            }
        }
    }

    #[core::prelude::v1::test]
    fn every_command_makes_its_action() {
        for command in COMMANDS {
            let action = (command.make)();
            assert!(!action.name().is_empty(), "{}", command.id);
        }
    }
}
