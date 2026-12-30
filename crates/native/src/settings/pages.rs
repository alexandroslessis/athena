//! The settings pages as data ([`GroupSpec`]s), built from what the core said ([`Data`]) and what
//! the app remembers ([`Native`]). Nothing here draws or calls anything: the same functions feed
//! the page, the search (every row of every page) and the tests.
//!
//! Row ids: `cfg:<dotted key>` is a key of the config record and is written by the generic rule in
//! [`super::SettingsView::press`] (a toggle writes a flag, a choice or a select its text, a field
//! its number or text); the other ids name what they do (`ep.<id>`, `aux.<slot>`, `fb.<n>`,
//! `native.*`, `theme.*`, `data.*`). What each setting means, and when it takes effect, is the
//! core's (`athena_core::config::defaults`, `Core::apply_settings`): the notes under the rows say
//! "applies from the next turn" where the core does.
//!
//! t3code: `components/settings/SettingsPanels.tsx` (General, Appearance, Archived, Maintenance
//! rows), `KeybindingsSettings.tsx`, `AboutVersionTitle.tsx`; the providers page is ours (t3code's
//! lists other agents' providers).

use athena_core::aux_models::EFFORTS;
use athena_core::words::plural;
use crate::design::empty_state::sentence;
use serde_json::Value;

use super::Section;
use super::api::{Data, EndpointForm, Tested};
use athena_runtime::budget::BudgetProfile;

use super::editor::{self, Editor, EditorChoice};
use super::spec::{
    ButtonSpec, Control, FieldKind, FieldSpec, GroupSpec, Look, ModelRow, Opt, RowSpec, Tone,
};
use crate::model::CuratorRun;
use crate::thread::composer::data::{FAVOURITES, Mode, ModelEntry, ModelMemory, RECENT};

/// What the app remembers beside the core's settings (`native-ui.json`).
#[derive(Clone, Debug, PartialEq)]
pub struct Native {
    pub notifications: bool,
    /// The count on the taskbar icon (CP11.16).
    pub taskbar_count: bool,
    pub editor: Editor,
    /// The editors found on this machine (the app model's list), in the order Automatic picks them.
    pub editors: Vec<EditorChoice>,
    /// The theme the user picked; `None` follows the system.
    pub theme: Option<String>,
    /// The theme in use is dark.
    pub dark: bool,
    /// The text sizes (pixels, v0.5.1) and density (CP8.9).
    pub text: crate::ui_state::TextPrefs,
    /// Threads show as tabs over the thread (CP11.5).
    pub tabs: bool,
}

impl Default for Native {
    fn default() -> Self {
        Self {
            notifications: true,
            taskbar_count: true,
            editor: Editor::Auto,
            editors: Vec::new(),
            theme: None,
            dark: true,
            text: Default::default(),
            tabs: false,
        }
    }
}

/// A theme the user can wear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeInfo {
    pub name: String,
    /// "Built in", "Bundled" or "Your folder".
    pub source: String,
    pub dark: bool,
}

/// A model the endpoints list.
pub type ModelOpt = ModelEntry;

/// An endpoint being added or edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    /// Empty: a new endpoint.
    pub id: String,
    pub initial: EndpointForm,
    /// The stored key as the core masks it ("sk-f…0000"); `None`: there is none.
    pub key_preview: Option<String>,
    pub test: TestState,
}

/// Where testing the endpoint stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TestState {
    Idle,
    Running,
    Done(Tested),
    /// The core refused to try (an empty URL).
    Refused(String),
}

/// Everything a page needs.
pub struct Ctx<'a> {
    pub data: &'a Data,
    pub native: &'a Native,
    pub themes: &'a [ThemeInfo],
    pub models: &'a [ModelOpt],
    /// The favourite and recently picked models, on top of every model list.
    pub memory: &'a ModelMemory,
    pub models_loaded: bool,
    /// Why the endpoints' models could not be listed (already masked).
    pub models_error: Option<&'a str>,
    pub draft: Option<&'a Draft>,
    /// Models picked under Context window ▸ Another model that have no window yet: each gets a
    /// row to type one into (the screen keeps them until it closes).
    pub context_added: &'a [(String, String)],
    pub curator: &'a CuratorRun,
    /// Where the update check is (About).
    pub update: &'a crate::model::update::UpdateState,
    /// The threads done and in all of an import that runs (General).
    pub importing: Option<(usize, usize)>,
    /// The app's version, for About.
    pub version: &'a str,
    /// The time the ages are told from.
    pub now_ms: i64,
}

/// The groups of a section's page.
pub fn page(section: Section, ctx: &Ctx) -> Vec<GroupSpec> {
    match section {
        Section::General => general(ctx),
        Section::Appearance => appearance(ctx),
        Section::Providers => providers(ctx),
        Section::Models => models(ctx),
        Section::Budget => budget(ctx),
        Section::Tools => tools(ctx),
        Section::Sandbox => sandbox(ctx),
        Section::Keybindings => keybindings(),
        Section::Archived => archived(ctx),
        Section::Maintenance => maintenance(ctx),
        Section::Data => data(ctx),
        Section::About => about(ctx),
        // Memory, skills, agents, staging and review results are `athena::pages`; usage is
        // `usage::page`.
        Section::Memory
        | Section::Skills
        | Section::Agents
        | Section::Staging
        | Section::Learning
        | Section::Usage => Vec::new(),
    }
}

fn cfg(key: &str) -> String {
    format!("cfg:{key}")
}

fn toggle(ctx: &Ctx, key: &str, title: &str, description: &str) -> RowSpec {
    RowSpec::new(cfg(key), title)
        .describe(description)
        .toggle(ctx.data.flag(key))
}

fn count(ctx: &Ctx, key: &str, title: &str, description: &str, unit: &str) -> RowSpec {
    RowSpec::new(cfg(key), title).describe(description).field(
        FieldSpec::new(FieldKind::Number, ctx.data.number(key))
            .placeholder("default")
            .unit(unit),
    )
}

// --- General ------------------------------------------------------------------------------------

/// The editor select's options: Automatic (naming what it picks), every editor found, the chosen
/// one when it is not found right now ("not found": kept, not dropped), the system's default and a
/// custom command.
fn editor_options(native: &Native) -> Vec<Opt> {
    let automatic = match native.editors.first() {
        Some(first) => format!("Automatic ({})", first.name),
        None => "Automatic".to_string(),
    };
    let mut options = vec![Opt::new("auto", automatic)];
    options.extend(
        native
            .editors
            .iter()
            .map(|choice| Opt::new(choice.editor.key(), choice.name.clone())),
    );
    if let Some(missing) = editor::unavailable(&native.editor, &native.editors) {
        options.push(Opt::new(native.editor.key(), format!("{missing} (not found)")));
    }
    options.push(Opt::new("system", "System default"));
    options.push(Opt::new("custom", "Custom command"));
    options
}

/// CP11.19: the row that opens Import threads, or says how far a running import is.
fn import_row(ctx: &Ctx) -> RowSpec {
    let (description, label) = match ctx.importing {
        Some((done, total)) => (format!("Importing: {done} of {total} threads done."), "Show"),
        None => (
            "Copy your threads from another app into No project. Its files are only read, never changed."
                .to_string(),
            "Import…",
        ),
    };
    RowSpec::new("import.threads", "Import threads")
        .describe(description)
        .buttons(vec![ButtonSpec::new("open", label, Look::Outline)])
        .keywords("migrate move copy history conversations another app database")
}

fn general(ctx: &Ctx) -> Vec<GroupSpec> {
    let native = ctx.native;
    let mut editor = RowSpec::new("native.editor", "Editor")
        .describe("What \"Open in\" and \"Open in editor\" start: the thread's folder from its details card, a file from the diff and the file views.")
        .select(editor_options(native), native.editor.key(), "")
        .keywords("zed vs code vscode cursor windsurf sublime notepad++ jetbrains intellij pycharm visual studio default program open file");
    if let Some(missing) = editor::unavailable(&native.editor, &native.editors) {
        let used = editor::default_choice(&native.editor, &native.editors).name;
        editor = editor.note(format!("{missing} was not found on this machine; {used} opens until it is back."));
    }
    if let Editor::Custom(command) = &native.editor {
        editor = editor.children(vec![
            RowSpec::new("native.editor.command", "Command")
                .describe("A program and its arguments; {file} and {line} are replaced. No shell is used.")
                .field(
                    FieldSpec::new(FieldKind::Text, command.clone())
                        .placeholder("code -g {file}:{line}"),
                ),
        ]);
    }
    vec![
        GroupSpec::new(
            "app",
            "This app",
            vec![
                RowSpec::new("native.notifications", "Notifications")
                    .describe("Show a Windows notification when a turn finishes or fails, or a thread waits for you, while this window is not where you look (a waiting thread also flashes the taskbar).")
                    .toggle(native.notifications)
                    .keywords("alerts taskbar toast approval question finished done turn"),
                RowSpec::new("native.taskbar_count", "Show a count on the taskbar icon")
                    .describe("The threads that finished, failed or wait for you, until you open or answer them.")
                    .toggle(native.taskbar_count)
                    .keywords("badge number unread red notifications"),
                editor,
            ],
        ),
        // CP11.5: a card of its own, under "This app" (whose rows stay where they were).
        GroupSpec::new(
            "tabs",
            "Threads",
            vec![
                RowSpec::new("native.tabs", "Show threads as tabs")
                    .describe("Open threads as tabs above the thread. A thread opened from the sidebar takes the tab in italics until you send a message in it or double-click it.")
                    .toggle(native.tabs)
                    .keywords("tabs tab bar preview pin pinned open threads sessions"),
                import_row(ctx),
            ],
        ),
        GroupSpec::new(
            "agent",
            "Agent",
            vec![
                RowSpec::new(cfg("approvals.mode"), "Default mode for new threads")
                    .describe("What the agent does on its own and what it asks you first. A thread's own mode wins.")
                    .note("Applies to threads started afterwards.")
                    .select(
                        Mode::ALL
                            .iter()
                            .map(|mode| Opt::new(mode.id(), mode.label()))
                            .collect(),
                        Mode::from_setting(&ctx.data.text("approvals.mode")).id(),
                        "Auto",
                    )
                    .keywords("approval permissions manual plan accept edits auto yolo"),
                RowSpec::new(cfg("agent.reasoning_effort"), "Reasoning effort")
                    .describe("How much the model thinks before it answers, for models that can. A thread's own pick wins.")
                    .note("Applies from the next turn.")
                    .select(
                        std::iter::once(Opt::new("", "Model default"))
                            .chain(EFFORTS.iter().map(|e| Opt::new(*e, *e)))
                            .collect(),
                        &ctx.data.text("agent.reasoning_effort"),
                        "Model default",
                    )
                    .keywords("thinking effort"),
                // The `agent.image_input_mode`, read by the core at each turn
                // (`Core::sends_images`) for every front end.
                RowSpec::new(cfg("agent.image_input_mode"), "Images")
                    .describe("How attached images reach the model: as images when it can see them, always, or never (the prompt names the file for the vision tool instead).")
                    .note("Applies from the next turn.")
                    .select(
                        vec![
                            Opt::new("auto", "When the model sees images"),
                            Opt::new("native", "Always as images"),
                            Opt::new("text", "Never (a file path)"),
                        ],
                        &match ctx.data.text("agent.image_input_mode").as_str() {
                            "native" => "native".to_string(),
                            "text" => "text".to_string(),
                            _ => "auto".to_string(),
                        },
                        "When the model sees images",
                    )
                    .keywords("vision attachments pictures screenshot"),
                toggle(
                    ctx,
                    "checkpoints.enabled",
                    "File checkpoints",
                    "Keep a copy of a file before the agent first changes it, so Revert file can put it back.",
                )
                .note("Applies from the next edit."),
                toggle(
                    ctx,
                    "queue.steer_by_default",
                    "Steer queued messages by default",
                    "A message you queue while the agent works goes in at its next step instead of waiting for the turn to end. Each queued message has its own Steer switch.",
                )
                .note("Applies to messages queued afterwards.")
                .keywords("queue follow up mid turn interrupt"),
                toggle(
                    ctx,
                    "subagents.choose_models",
                    "Choose models before subagents start",
                    "A panel above the composer shows each subagent's model and effort, to change or accept, before any of them starts. Not in YOLO mode.",
                )
                .keywords("delegate agents parallel ask panel"),
                subagent_model(ctx),
                toggle(
                    ctx,
                    athena_core::wake::SETTING,
                    "Wake the agent when background work finishes",
                    "When a background command or the last subagent of a call ends and the agent is not working, a turn starts by itself to tell it. Off: it is told with your next message.",
                )
                .note("At most five times in a row without a message from you.")
                .keywords("background subagent process notify idle automatic turn result"),
                // The budget's knob (CP11.14), here because it is about every request's failure
                // and not about spending: the profiles all have the same number.
                RowSpec::new(cfg("budget.http_retries"), "Retry failed requests")
                    .describe("How often a request that failed on a rate limit, a server error or a dropped connection is tried again (0 to 10). 0: never. Also for titles, reviews and subagents.")
                    .field(
                        FieldSpec::new(FieldKind::Number, ctx.data.number("budget.http_retries"))
                            .placeholder("4")
                            .unit("retries"),
                    )
                    .note("Applies from the next turn.")
                    .keywords("network retry error timeout 429 500 overloaded connection budget"),
            ],
        ),
    ]
}

/// The subagents' default model and, under it, its effort (CP11.23).
fn subagent_model(ctx: &Ctx) -> RowSpec {
    let data = ctx.data;
    let (provider, model) = (
        data.text("subagents.provider"),
        data.text("subagents.model"),
    );
    let own = !provider.is_empty() && !model.is_empty();
    let value = if own {
        format!("{provider}/{model}")
    } else {
        SAME_MODEL.to_string()
    };
    let mut options = vec![Opt::new(SAME_MODEL, "Same as the thread")];
    options.extend(model_options(
        ctx.models,
        ctx.memory,
        own.then_some(value.as_str()),
        |id| data.endpoint_name(id),
    ));
    let row = RowSpec::new("subagents.model", "Subagent model")
        .describe("What subagents run on when neither you nor the agent picks another.")
        .select(options, &value, "Same as the thread")
        .keywords("delegate agents default cheap effort");
    if !own {
        return row;
    }
    row.children(vec![
        RowSpec::new("subagents.effort", "Subagent effort").select(
            std::iter::once(Opt::new("", "Model default"))
                .chain(
                    crate::thread::composer::data::EFFORTS.map(|(id, label)| Opt::new(id, label)),
                )
                .collect(),
            &data.text("subagents.effort"),
            "Model default",
        ),
    ])
}

/// The value of "Same as the thread" (no model's name: those hold a `/`).
pub const SAME_MODEL: &str = "thread";

/// The themes the colour mode's Light and Dark pin: the ones a light or dark system wears while
/// no theme is picked (t3code's Default Light, and Delta since 2026-12-11).
pub const LIGHT_THEME: &str = crate::theme::DEFAULT_LIGHT;
pub const DARK_THEME: &str = crate::theme::DEFAULT_DARK;

// --- Appearance ---------------------------------------------------------------------------------

/// The three text size rows (v0.5.1; before, two percentages): the row's id, its kind, title,
/// description and search words.
pub(crate) const TEXT_ROWS: [(&str, crate::design::tokens::scale::Kind, &str, &str, &str); 3] = {
    use crate::design::tokens::scale::Kind;
    [
        (
            "text.ui",
            Kind::Ui,
            "Interface text",
            "The sidebar, title bar, menus, buttons and these settings.",
            "font size scale zoom bigger smaller ui",
        ),
        (
            "text.chat",
            Kind::Chat,
            "Conversation text",
            "Messages and the composer (which is a pixel larger).",
            "font size scale zoom bigger smaller messages chat composer",
        ),
        (
            "text.code",
            Kind::Code,
            "Code text",
            "Code blocks, paths, commands and the diff.",
            "font size scale zoom bigger smaller monospace diff",
        ),
    ]
};

fn appearance(ctx: &Ctx) -> Vec<GroupSpec> {
    let native = ctx.native;
    let mode = match (&native.theme, native.dark) {
        (None, _) => "system",
        (Some(name), _) if name == LIGHT_THEME => "light",
        (Some(name), _) if name == DARK_THEME => "dark",
        (Some(_), _) => "custom",
    };
    let mut modes = vec![("system", "System"), ("light", "Light"), ("dark", "Dark")];
    if mode == "custom" {
        modes.push(("custom", "Custom"));
    }
    let current = native.theme.clone().unwrap_or_default();
    vec![
        GroupSpec::new(
            "theme",
            "Theme",
            vec![
                RowSpec::new("theme.mode", "Colour mode")
                    .describe("Follow Windows' light or dark setting, or always use the light theme (Default Light) or the dark one (Delta).")
                    .choice(&modes, mode),
                RowSpec::new("theme.pick", "Theme")
                    .describe("The built-in themes and the theme files in your themes folder.")
                    .select(
                        ctx.themes
                            .iter()
                            .map(|t| Opt::new(t.name.clone(), format!("{}  ·  {}", t.name, t.source)))
                            .collect(),
                        &current,
                        "Follows the system",
                    )
                    .keywords("zed one ayu colours"),
                RowSpec::new("theme.folder", "Your themes folder")
                    .describe("Put Zed theme files (.json) here; they show in the list above and are re-read when they change.")
                    .buttons(vec![ButtonSpec::new("open", "Open folder", Look::Outline)]),
            ],
        ),
        GroupSpec::new(
            "text",
            "Text size and spacing",
            TEXT_ROWS
                .iter()
                .map(|&(id, kind, title, describe, keywords)| {
                    let bounds = kind.bounds();
                    RowSpec::new(id, title)
                        .describe(format!("{describe} {} px by default.", bounds.default))
                        .keywords(keywords)
                        .stepper(native.text.get(kind), bounds.min, bounds.max, "px")
                })
                .chain([
                RowSpec::new("text.reset", "Reset text sizes")
                    .describe("Ctrl+= and Ctrl+- change every size by a pixel; Ctrl+0 resets them.")
                    .keywords("font size default zoom shortcut")
                    .buttons(vec![ButtonSpec::new("reset", "Reset", Look::Outline).disabled(
                        native.text.reset_sizes() == native.text,
                    )]),
                RowSpec::new("text.density", "Density")
                    .describe("How close together rows and messages sit: Comfortable is the default.")
                    .keywords("compact spacing padding rows")
                    .choice(
                        &[("comfortable", "Comfortable"), ("compact", "Compact")],
                        match native.text.density {
                            crate::design::tokens::scale::Density::Comfortable => "comfortable",
                            crate::design::tokens::scale::Density::Compact => "compact",
                        },
                    ),
                ])
                .collect(),
        ),
        GroupSpec::new(
            "fonts",
            "Fonts",
            vec![
                RowSpec::new("fonts.ui", "Interface font")
                    .describe("Bundled with the app.")
                    .text("Inter", false),
                RowSpec::new("fonts.code", "Code font")
                    .describe("Used for code, paths and commands.")
                    .text("Consolas", false),
            ],
        ),
    ]
}

// --- Providers ----------------------------------------------------------------------------------

/// The ids of an endpoint form's fields.
pub const FORM_FIELDS: [&str; 6] = [
    "form.name",
    "form.url",
    "form.model",
    "form.key",
    "form.context",
    "form.limit",
];

fn providers(ctx: &Ctx) -> Vec<GroupSpec> {
    let mut rows = Vec::new();
    for e in &ctx.data.endpoints {
        let editing = ctx.draft.is_some_and(|d| d.id == e.id);
        let mut row = RowSpec::new(format!("ep:{}", e.id), e.name.clone())
            .describe(format!(
                "{}{}",
                super::redact::shown(&e.base_url),
                if e.model.is_empty() {
                    String::new()
                } else {
                    // Spaces that do not break: a wrapped line never starts with the dot.
                    format!("\u{a0}\u{a0}\u{b7}  {}", e.model)
                }
            ))
            .keywords(format!("{} endpoint provider ollama lm studio openrouter", e.id));
        if e.is_current {
            row = row.badge("Default", Tone::Good);
        }
        row = match (&e.api_key_preview, e.from_environment) {
            (Some(mask), true) => row.badge(format!("Key from environment {mask}"), Tone::Neutral),
            (Some(mask), false) => row.badge(format!("Key {mask}"), Tone::Neutral),
            (None, _) => row,
        };
        let mut buttons = vec![
            ButtonSpec::new("edit", if editing { "Close" } else { "Edit" }, Look::Outline),
            ButtonSpec::new("delete", "Remove", Look::Ghost),
        ];
        // The default is badged: a greyed "Make default" beside it said nothing (flaw 63).
        if !e.is_current {
            buttons.insert(0, ButtonSpec::new("default", "Make default", Look::Outline));
        }
        row = row.buttons(buttons);
        if editing {
            row = row.children(endpoint_form(ctx.draft.unwrap()));
        }
        rows.push(row);
    }
    if let Some(draft) = ctx.draft.filter(|d| d.id.is_empty()) {
        rows.push(
            RowSpec::new("ep:new", "New endpoint")
                .describe("Any OpenAI-compatible server: Ollama, LM Studio, llama.cpp, OpenRouter.")
                .children(endpoint_form(draft)),
        );
    }
    let add = ButtonSpec::new("add", "Add endpoint", Look::Outline).disabled(ctx.draft.is_some_and(|d| d.id.is_empty()));
    vec![
        GroupSpec::new("endpoints", "Endpoints", rows)
            .action(add)
            .empty("No endpoint yet. Add the server your models run on."),
    ]
}

fn endpoint_form(draft: &Draft) -> Vec<RowSpec> {
    let f = &draft.initial;
    let key_placeholder = match &draft.key_preview {
        // Short: the field is 300 px wide (the description says it is kept when left empty).
        Some(mask) => format!("Stored: {mask}"),
        None => "Not needed for a local server".to_string(),
    };
    let test_note = match &draft.test {
        TestState::Idle => None,
        TestState::Running => Some("Testing…".to_string()),
        TestState::Done(t) => Some(t.message.clone()),
        TestState::Refused(why) => Some(why.clone()),
    };
    let mut test = RowSpec::new("form.test", "Connection")
        .describe("Asks the server for its models with the URL and key typed here.")
        .buttons(vec![
            ButtonSpec::new("run", "Test connection", Look::Outline)
                .disabled(draft.test == TestState::Running),
        ]);
    if let Some(note) = test_note {
        test = test.note(note);
    }
    vec![
        RowSpec::new("form.name", "Name").field(
            FieldSpec::new(FieldKind::Text, f.name.clone())
                .placeholder("Local Ollama")
                .form(),
        ),
        RowSpec::new("form.url", "Base URL")
            .describe("Starts with http:// or https://. The /v1 may be left out; testing finds it.")
            .field(
                FieldSpec::new(FieldKind::Text, f.base_url.clone())
                    .placeholder("http://localhost:11434/v1")
                    .form(),
            ),
        RowSpec::new("form.model", "Default model")
            .describe("The model new threads start with on this endpoint (may be left empty).")
            .field(FieldSpec::new(FieldKind::Text, f.model.clone()).form()),
        RowSpec::new("form.key", "API key")
            .describe("Stored in Windows Credential Manager. It is never shown again; leave empty to keep the stored one.")
            .field(FieldSpec::new(FieldKind::Secret, "").placeholder(key_placeholder).form()),
        RowSpec::new("form.context", "Context window")
            .describe("Used for every model of this endpoint, over what the server says. Models ▸ Context window sets one model's.")
            .field(
                FieldSpec::new(
                    FieldKind::Number,
                    f.context_length.map(|n| n.to_string()).unwrap_or_default(),
                )
                .placeholder("from the model")
                .unit("tokens")
                .form(),
            ),
        RowSpec::new("form.limit", "Daily request limit")
            .describe("How many requests a day the provider allows; the request ledger holds the agent back near it.")
            .field(
                FieldSpec::new(
                    FieldKind::Number,
                    f.daily_limit.map(|n| n.to_string()).unwrap_or_default(),
                )
                .placeholder("none")
                .unit("requests")
                .form(),
            ),
        RowSpec::new("form.discover", "Ask the server for its models")
            .describe("Off: only the default model above is offered.")
            .toggle(f.discover_models),
        test,
        RowSpec::new("form.actions", "")
            .buttons(vec![
                ButtonSpec::new("save", if draft.id.is_empty() { "Add endpoint" } else { "Save changes" }, Look::Primary),
                ButtonSpec::new("cancel", "Cancel", Look::Ghost),
            ]),
    ]
}

// --- Models -------------------------------------------------------------------------------------

/// The select's options for the models, `provider/model` as the value, in the order every model
/// list has (favourites, recent, then by provider); `name` is what to call an endpoint the list
/// doesn't have the value's model on.
pub fn model_options(
    models: &[ModelOpt],
    memory: &ModelMemory,
    keep: Option<&str>,
    name: impl Fn(&str) -> String,
) -> Vec<Opt> {
    let all: Vec<&ModelOpt> = models.iter().collect();
    let mut options: Vec<Opt> = memory
        .arrange(&all)
        .into_iter()
        .map(|(heading, m)| {
            let mut option = Opt::new(
                format!("{}/{}", m.provider, m.model),
                format!("{}  ·  {}", m.title(), m.provider_name),
            );
            let kept = heading == FAVOURITES || heading == RECENT;
            option.model = Some(ModelRow {
                heading,
                title: m.row_title().to_string(),
                tip: (m.row_title() != m.model).then(|| m.model.clone()),
                beside: kept.then(|| m.provider_name.clone()),
                provider: m.provider.clone(),
                model: m.model.clone(),
            });
            option
        })
        .collect();
    // The value in use is always offered, even if its endpoint is not listing it now.
    if let Some(value) = keep.filter(|v| !v.is_empty() && !v.ends_with('/'))
        && !options.iter().any(|o| o.value == value)
    {
        let label = match value.split_once('/') {
            Some((provider, model)) => format!("{model}  ·  {}", name(provider)),
            None => value.to_string(),
        };
        options.insert(0, Opt::new(value, label));
    }
    options
}

/// `provider/model` split at the first `/` (provider ids hold none).
pub fn split_model(value: &str) -> Option<(String, String)> {
    value
        .split_once('/')
        .filter(|(p, m)| !p.is_empty() && !m.is_empty())
        .map(|(p, m)| (p.to_string(), m.to_string()))
}

fn models(ctx: &Ctx) -> Vec<GroupSpec> {
    let data = ctx.data;
    let name = |id: &str| data.endpoint_name(id);
    let main = format!("{}/{}", data.current.provider, data.current.model);
    let loading = match ctx.models_error {
        Some(why) => Some(format!("Could not list the endpoints' models: {why}")),
        None => (!ctx.models_loaded).then(|| "Loading the endpoints' models…".to_string()),
    };
    let mut main_row = RowSpec::new("model.default", "Default model")
        .describe("The model new threads start with. A thread keeps the model it has until you pick another in its composer.")
        .select(model_options(ctx.models, ctx.memory, Some(&main), name), &main, "Choose a model")
        .keywords("main provider endpoint");
    if let Some(note) = loading {
        main_row = main_row.note(note);
    }
    let mut aux_rows = Vec::new();
    for task in &data.aux.tasks {
        let value = if task.provider == "auto" || task.provider.is_empty() {
            "auto".to_string()
        } else {
            format!("{}/{}", task.provider, task.model)
        };
        let mut options = vec![Opt::new("auto", "Same as the default model")];
        options.extend(model_options(ctx.models, ctx.memory, Some(&value), name));
        let (title, description) = match task.label {
            Some((title, description)) => (title.to_string(), description.to_string()),
            None => aux_label(task.slot),
        };
        let slot = task.slot;
        aux_rows.push(
            RowSpec::new(format!("aux.{slot}"), title)
                .describe(description)
                .select(options, &value, "Same as the default model")
                .keywords("auxiliary side job"),
        );
        // The effort is set only for a job that has a model of its own.
        if value != "auto" {
            aux_rows.push(
                RowSpec::new(format!("aux.{slot}.effort"), "Reasoning effort")
                    .select(
                        std::iter::once(Opt::new("", "Model default"))
                            .chain(EFFORTS.iter().map(|e| Opt::new(*e, *e)))
                            .collect(),
                        task.effort.as_deref().unwrap_or(""),
                        "Model default",
                    ),
            );
        }
    }
    aux_rows.push(
        RowSpec::new("aux.reset", "Use the default model for every job")
            .describe("Puts all four back on the model new threads use.")
            .buttons(vec![ButtonSpec::new(
                "reset",
                "Reset all",
                Look::Outline,
            )
            .disabled(data.aux.tasks.iter().all(|t| t.provider == "auto" || t.provider.is_empty()))]),
    );
    let mut fallback_rows: Vec<RowSpec> = Vec::new();
    for (at, entry) in data.fallbacks.iter().enumerate() {
        let value = format!("{}/{}", entry.provider, entry.model);
        let mut row = RowSpec::new(format!("fb.{at}"), format!("Fallback {}", at + 1))
            .select(
                model_options(ctx.models, ctx.memory, Some(&value), name),
                &value,
                "Choose a model",
            )
            .keywords("fallback chain quota");
        if let Some(why) = &entry.warning {
            row = row.badge("Not used", Tone::Warn).note(format!("Not used: {why}"));
        }
        fallback_rows.push(row);
    }
    let full = data.fallbacks.len() >= athena_runtime::fallback::MAX_FALLBACKS;
    fallback_rows.push(
        RowSpec::new("fb.add", "Add a fallback")
            .describe(format!(
                "When the default endpoint cannot answer (its daily quota is used up, it is down, or it lacks the model) the request moves to the next one, in order. At most {}. Each one receives your conversation when that happens.",
                athena_runtime::fallback::MAX_FALLBACKS
            ))
            .buttons(vec![
                ButtonSpec::new("add", "Add", Look::Outline)
                    .disabled(full || ctx.models.is_empty()),
                ButtonSpec::new("clear", "Remove all", Look::Ghost).disabled(data.fallbacks.is_empty()),
            ]),
    );
    vec![
        GroupSpec::new("main", "Default model", vec![main_row]),
        GroupSpec::new("vision", "Image input", vision_rows(ctx)),
        GroupSpec::new("aux", "Side jobs", aux_rows),
        GroupSpec::new("fallback", "Fallbacks", fallback_rows),
        GroupSpec::new("context", "Context window", context_rows(ctx)),
    ]
}

/// Whether pictures go to a model: a row for the default model and for each one the user decided
/// about, and a way to decide about another.
fn vision_rows(ctx: &Ctx) -> Vec<RowSpec> {
    let data = ctx.data;
    let endpoint = |id: &str| data.endpoint_name(id);
    let mut rows: Vec<RowSpec> = data
        .vision
        .iter()
        .enumerate()
        .map(|(at, v)| {
            let says = match v.listed {
                Some(true) => "its endpoint says it takes images",
                Some(false) => "its endpoint says it takes no images",
                None => "its endpoint has not said it takes images",
            };
            let value = match v.set {
                None => "auto",
                Some(true) => "yes",
                Some(false) => "no",
            };
            // By place, as the fallbacks: a model's name may hold what an element name can't.
            let row = RowSpec::new(format!("vision.{at}"), v.model.clone())
                .describe(format!("{}: {says}.", endpoint(&v.provider)))
                .choice(&[("auto", "Auto"), ("yes", "Yes"), ("no", "No")], value)
                .keywords("vision images pictures screenshot attach");
            match (v.set, v.listed) {
                (None, Some(true)) | (Some(true), _) => row.badge("Sends images", Tone::Good),
                _ => row.badge("Sends file paths", Tone::Neutral),
            }
        })
        .collect();
    let mut options = model_options(ctx.models, ctx.memory, None, endpoint);
    options.retain(|o| {
        !data
            .vision
            .iter()
            .any(|v| o.value == format!("{}/{}", v.provider, v.model))
    });
    let mut add = RowSpec::new("vision.add", "Another model takes images")
        .describe("Auto goes by what the endpoint says. Choose a model here when its server doesn't say it sees pictures, and attached images go to it as images.")
        .select(options, "", "Choose a model")
        .keywords("vision images pictures override llama ollama lm studio");
    let mode = data.text("agent.image_input_mode");
    if mode == "native" || mode == "text" {
        add = add.note("General ▸ Images is not on Auto: it decides for every model, over these.");
    }
    rows.push(add);
    rows
}

/// The row id of a model's context window: `ctx.` and a hash of the endpoint and the model. Not
/// by place (as Image input is): the row holds a text field whose typing and placeholder belong to
/// its model, and a row that is cleared away must not hand them to the next one. Not the name
/// itself: a model's name may hold what an element id can't.
pub fn context_row_id(provider: &str, model: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (provider, model).hash(&mut hasher);
    format!("ctx.{:016x}", hasher.finish())
}

/// The models the Context window group shows, in order: the core's rows (the default model, then
/// every model with a window of its own), then those picked under Another model that have none
/// yet (`None` for what Auto gives: not known here).
pub fn context_models(
    data: &Data,
    added: &[(String, String)],
) -> Vec<(String, String, Option<usize>, Option<usize>)> {
    let mut models: Vec<(String, String, Option<usize>, Option<usize>)> = data
        .context
        .iter()
        .map(|c| (c.provider.clone(), c.model.clone(), c.set, c.auto))
        .collect();
    for (provider, model) in added {
        if !models.iter().any(|(p, m, ..)| p == provider && m == model) {
            models.push((provider.clone(), model.clone(), None, None));
        }
    }
    models
}

/// A model's context window: a row for the default model and for each one with a window of its
/// own, a number field each (empty is Auto, whose value is the placeholder), and a way to set one
/// for another model.
fn context_rows(ctx: &Ctx) -> Vec<RowSpec> {
    let endpoint = |id: &str| ctx.data.endpoint_name(id);
    let tokens = athena_core::endpoints::thousands;
    let shown = context_models(ctx.data, ctx.context_added);
    let mut rows: Vec<RowSpec> = shown
        .iter()
        .map(|(provider, model, set, auto)| {
            let says = match auto {
                Some(n) => format!("Auto is {} tokens", tokens(*n)),
                None => "Auto: the endpoint has not said its window".to_string(),
            };
            let row = RowSpec::new(context_row_id(provider, model), model.clone())
                .describe(format!("{}. {says}.", endpoint(provider)))
                .field(
                    FieldSpec::new(
                        FieldKind::Number,
                        set.map(|n| n.to_string()).unwrap_or_default(),
                    )
                    .placeholder(match auto {
                        Some(n) => format!("Auto ({})", tokens(*n)),
                        None => "Auto".to_string(),
                    })
                    .unit("tokens")
                    .name(format!("Context window of {model}, in tokens")),
                )
                .keywords("context window length size tokens compression limit");
            match set {
                Some(_) => row.badge("Custom", Tone::Neutral),
                None => row,
            }
        })
        .collect();
    let mut options = model_options(ctx.models, ctx.memory, None, endpoint);
    options.retain(|o| !shown.iter().any(|(p, m, ..)| o.value == format!("{p}/{m}")));
    rows.push(
        RowSpec::new("ctx.add", "Another model")
            .describe("Set the window a model really has when its server says a wrong one, or none. It wins over the endpoint's own Context window and what the server lists, from the next message. Leave a field empty for Auto.")
            .select(options, "", "Choose a model")
            .keywords("context window length size tokens override compression ollama lm studio"),
    );
    rows
}

fn aux_label(slot: &str) -> (String, String) {
    let (title, description) = match slot {
        "compression" => ("Compression", "Summarises a long conversation to make room."),
        "approval" => ("Approvals", "Judges risky commands in the Auto mode."),
        "title_generation" => ("Thread titles", "Names a thread from its first message."),
        _ => ("Side job", ""),
    };
    (title.to_string(), description.to_string())
}

// --- Budget -------------------------------------------------------------------------------------

fn budget(ctx: &Ctx) -> Vec<GroupSpec> {
    let data = ctx.data;
    let profile = RowSpec::new(cfg("budget.profile"), "Profile")
        .describe("How the agent spends model requests and tokens. Requests: the fewest requests per task (whole files per read, bigger tool results, late compression). Balanced: how it worked before profiles. Tokens: the smallest context (smaller tool results, early compression).")
        .note("Takes effect on the next message; the agent's instructions and the skill list change for new threads.")
        .choice(
            &[("requests", "Requests"), ("balanced", "Balanced"), ("tokens", "Tokens")],
            // As the runtime reads it: a word it does not know is its default.
            BudgetProfile::parse(&data.text("budget.profile")).unwrap_or_default().as_str(),
        );
    let review = RowSpec::new(cfg("budget.review_mode"), "Background review")
        .describe("When the agent reviews a finished conversation to learn from it (memory, skills). The profile's own choice unless set.")
        .select(
            vec![
                Opt::new("", "The profile's own"),
                Opt::new("idle_once", "Once, when the thread goes idle"),
                Opt::new("nudges", "Every 10 turns and after corrections"),
                Opt::new("agentic", "Every 10 turns"),
            ],
            &data.text("budget.review_mode"),
            "The profile's own",
        );
    let mut limits: Vec<RowSpec> = Vec::new();
    for e in &data.endpoints {
        limits.push(
            RowSpec::new(format!("limit:{}", e.id), e.name.clone())
                .describe("Requests per day this endpoint allows. Empty: no limit set (a limit the server states is learned).")
                .field(
                    FieldSpec::new(
                        FieldKind::Number,
                        e.daily_request_limit.map(|n| n.to_string()).unwrap_or_default(),
                    )
                    .placeholder("none")
                    .unit("requests / day"),
                )
                .keywords("daily quota ledger"),
        );
    }
    vec![
        GroupSpec::new("profile", "Request budget", vec![profile, review]),
        GroupSpec::new(
            "knobs",
            "Limits",
            vec![
                count(ctx, "budget.max_iterations", "Steps per turn", "The most model calls one turn may make (1 to 10,000). Empty: the profile's.", "steps"),
                count(ctx, "budget.result_size_pct", "Tool result size", "How large a tool result may be, as a percentage of the profile's base (1 to 400).", "%"),
                count(ctx, "budget.read_file_max_lines", "Lines per file read", "The most lines one read of a file returns (1 to 100,000).", "lines"),
                count(ctx, "budget.delegate_max_children", "Subagents at once", "How many subagents one delegation may start (1 to 50).", "agents"),
            ],
        ),
        GroupSpec::new("daily", "Daily request limits", limits)
            .empty("Add an endpoint first (Providers)."),
    ]
}

// --- Tools --------------------------------------------------------------------------------------

fn tools(ctx: &Ctx) -> Vec<GroupSpec> {
    let rows = ctx
        .data
        .toolsets
        .iter()
        .map(|t| {
            // Said once, in words; the tools' own names are in the tooltip and in the search
            // (flaw 56).
            let names = t.tools.join(", ");
            RowSpec::new(format!("tool:{}", t.name), t.label)
                .describe(t.description)
                .description_tip(format!("Tools: {names}"))
                .keywords(names)
                .toggle(t.enabled)
        })
        .collect();
    vec![
        GroupSpec::new("toolsets", "Toolsets", rows)
            .about("tools.about", "A switched-off toolset is not offered to the model and does not run, from the next turn (subagents included).")
            .empty("No tools."),
    ]
}

// --- Sandbox ------------------------------------------------------------------------------------

fn sandbox(ctx: &Ctx) -> Vec<GroupSpec> {
    let data = ctx.data;
    let grants: Vec<String> = data
        .get("terminal.sandbox_grants")
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    let mut grant_rows: Vec<RowSpec> = grants
        .iter()
        .enumerate()
        .map(|(at, folder)| {
            RowSpec::new(format!("grant.{at}"), folder.clone())
                .buttons(vec![ButtonSpec::new("remove", "Remove", Look::Ghost)])
        })
        .collect();
    grant_rows.push(
        RowSpec::new("grant.add", "Allow another folder")
            .describe("Commands run in the sandbox may write here, as they may in the thread's own folder.")
            .field(FieldSpec::new(FieldKind::Path, "").placeholder("C:\\path\\to\\folder")),
    );
    let names: Vec<String> = data
        .get("terminal.env_passthrough")
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    let allowed: Vec<RowSpec> = data
        .allowlist
        .iter()
        .enumerate()
        .map(|(at, key)| {
            RowSpec::new(format!("allow.{at}"), key.clone())
                .buttons(vec![ButtonSpec::new("revoke", "Revoke", Look::Outline)])
        })
        .collect();
    vec![
        GroupSpec::new("allowlist", "Always allowed commands", allowed)
            .empty("Nothing is allowed for good. A command you answer \"always\" to appears here."),
        GroupSpec::new(
            "sandbox",
            "Sandbox",
            vec![
                RowSpec::new(cfg("terminal.sandbox"), "Run commands in a sandbox")
                    .describe("Low: the shell runs with a low-integrity token, so it can write only where it was allowed (the thread's folder, scratch and the folders below). Off: commands run as you. Under Low the shell is PowerShell.")
                    .note("Applies to the next command.")
                    .choice(
                        &[("off", "Off"), ("low", "Low")],
                        // As the shell reads it: a word it does not know is off.
                        match data.text("terminal.sandbox").trim().to_ascii_lowercase().as_str() {
                            "low" => "low",
                            _ => "off",
                        },
                    ),
                RowSpec::new(cfg("terminal.env_passthrough"), "Variables the shell keeps")
                    .describe("Names of environment variables passed to commands although they look like secrets, separated by commas. Names that hold a key, token or password are never passed whatever is written here.")
                    .field(
                        FieldSpec::new(FieldKind::Text, names.join(", "))
                            .placeholder("MY_TOOL_HOME, CI"),
                    ),
            ],
        ),
        GroupSpec::new("grants", "Folders a sandboxed command may write", grant_rows),
    ]
}

// --- Keybindings --------------------------------------------------------------------------------

fn keybindings() -> Vec<GroupSpec> {
    let mut groups: Vec<GroupSpec> = Vec::new();
    for command in crate::keymap::COMMANDS {
        let labels = crate::keymap::shortcut_labels(command);
        let also = match labels.get(1..) {
            Some(rest) if !rest.is_empty() => format!("Also {}", rest.join(", ")),
            _ => String::new(),
        };
        // The command's id is searched, not shown: nothing the user sees is named by it.
        let row = RowSpec::new(format!("key:{}", command.id), command.title)
            .describe(also)
            .keywords(command.id)
            .control(match crate::keymap::shortcut_label(command) {
                Some(label) => Control::Keys(label),
                None => Control::Text {
                    text: "Not bound".into(),
                    mono: false,
                },
            });
        match groups.iter_mut().find(|g| g.title == command.group) {
            Some(group) => group.rows.push(row),
            None => groups.push(GroupSpec::new(
                format!("keys-{}", command.group.to_lowercase()),
                command.group,
                vec![row],
            )),
        }
    }
    groups
}

// --- Archived threads ---------------------------------------------------------------------------

fn archived(ctx: &Ctx) -> Vec<GroupSpec> {
    let data = ctx.data;
    let rows: Vec<RowSpec> = data
        .archived
        .iter()
        .map(|a| {
            RowSpec::new(format!("arch:{}", a.id), a.title.clone())
                .describe(format!(
                    "{}  ·  {}  ·  {}",
                    a.project,
                    plural(a.messages, "message", "messages"),
                    crate::sidebar::data::relative_time(ctx.now_ms, a.updated_ms)
                ))
                .buttons(vec![
                    ButtonSpec::new("restore", "Restore", Look::Outline),
                    ButtonSpec::new("delete", "Delete", Look::Ghost),
                ])
        })
        .collect();
    vec![
        GroupSpec::new(
            "auto",
            "Automatic archiving",
            vec![
                toggle(
                    ctx,
                    "sessions.auto_archive",
                    "Archive idle threads",
                    "Move threads you have not used for a while out of the sidebar (pinned threads and threads that are running stay). Once a day.",
                ),
                count(
                    ctx,
                    "sessions.auto_archive_days",
                    "Idle for",
                    "Days without use before a thread is archived (1 to 3,650).",
                    "days",
                ),
            ],
        ),
        GroupSpec::new("list", "Archived threads", rows)
            .empty("No archived threads. Archive one from the sidebar and it waits here."),
    ]
}

// --- Maintenance --------------------------------------------------------------------------------

fn maintenance(ctx: &Ctx) -> Vec<GroupSpec> {
    let curator = &ctx.data.curator;
    let at_ms = curator
        .last_run_at
        .as_deref()
        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
        .map(|t| t.timestamp_millis());
    let when = at_ms.map(|ms| crate::design::when::ago_local(ctx.now_ms, ms));
    let last = match (&ctx.curator.last, &when) {
        (Some((true, lines)), when) => {
            let result = lines.first().cloned().unwrap_or_else(|| "Finished.".into());
            match when {
                Some(when) => format!("Last run {when}. {result}"),
                None => result,
            }
        }
        (Some((false, lines)), _) => format!(
            "Failed: {}",
            lines.first().cloned().unwrap_or_else(|| "see the log".into())
        ),
        (None, Some(when)) => format!("Last run {when}."),
        (None, None) => "It has not run yet.".to_string(),
    };
    let last_tip = at_ms.map(crate::design::when::exact_local);
    let run = if ctx.curator.running {
        RowSpec::new("maint.run", "Run now").describe("The curator is running…")
    } else {
        let row = RowSpec::new("maint.run", "Run now")
            .describe("Looks through the skills now instead of waiting for the schedule.")
            .note(last);
        match last_tip {
            Some(tip) => row.note_tip(tip),
            None => row,
        }
    }
    .buttons(vec![
        ButtonSpec::new("run", "Run now", Look::Outline).disabled(ctx.curator.running),
    ]);
    vec![
        GroupSpec::new(
            "curator",
            "Skills curator",
            vec![
                RowSpec::new("maint.schedule", "Run on a schedule")
                    .describe(format!(
                        "Looks after the skills the agent made: archives the ones unused for {} days. Checked every ten minutes; it runs when {} hours have passed since the last run and nothing has been used for {} hours.",
                        curator.archive_after_days, curator.interval_hours, curator.min_idle_hours
                    ))
                    .toggle(!curator.paused),
                toggle(
                    ctx,
                    "curator.auto_apply",
                    "Apply its proposals without asking",
                    "Merge near-duplicate skills and repair the ones that often go wrong at once. Off: every proposal waits in Staging for you.",
                ),
                run,
            ],
        ),
        GroupSpec::new(
            "memory",
            "Memory",
            vec![
                toggle(ctx, "memory.memory_enabled", "Agent notes", "Keep the agent's notes (MEMORY.md) and give them to new threads.")
                    .note("Applies to new threads."),
                toggle(ctx, "memory.user_profile_enabled", "What it learns about you", "Keep a profile of you (USER.md) and give it to new threads."),
                toggle(ctx, "memory.write_approval", "Ask before it saves", "Hold the agent's memory writes for your review (Staging) instead of saving them."),
                count(ctx, "memory.memory_char_limit", "Notes size", "The most MEMORY.md may hold (100 to 200,000 characters).", "characters"),
                count(ctx, "memory.user_char_limit", "Profile size", "The most USER.md may hold (100 to 200,000 characters).", "characters"),
                count(
                    ctx,
                    "memory.project_char_limit",
                    "Project memory size",
                    &format!(
                        "The most one project's memory may hold, given to threads in that repository ({} to {} characters).",
                        athena_memory::PROJECT_LIMIT_MIN,
                        athena_memory::PROJECT_LIMIT_MAX
                    ),
                    "characters",
                ),
            ],
        ),
    ]
}

// --- Data ---------------------------------------------------------------------------------------

fn data(ctx: &Ctx) -> Vec<GroupSpec> {
    vec![
        GroupSpec::new(
            "folder",
            "Where it is kept",
            vec![
                RowSpec::new("data.folder", "Data folder")
                    .describe("Threads, settings, memory and skills. Back it up by copying this folder while the app is closed.")
                    .text(ctx.data.data_dir.clone(), true)
                    .keywords("path appdata location"),
                RowSpec::new("data.open", "Open or copy")
                    .buttons(vec![
                        ButtonSpec::new("open", "Open folder", Look::Outline),
                        ButtonSpec::new("copy", "Copy path", Look::Ghost),
                    ]),
            ],
        ),
        GroupSpec::new(
            "move",
            "Export",
            vec![
                RowSpec::new("data.export", "Export threads")
                    .describe("Saves every thread as a Markdown file in a folder you choose.")
                    .buttons(vec![ButtonSpec::new("export", "Export all…", Look::Outline)]),
            ],
        ),
    ]
}

// --- About --------------------------------------------------------------------------------------

/// The third-party notices shipped with the app.
pub const NOTICES: &str = include_str!("../../../../THIRD_PARTY_NOTICES.md");

fn about(ctx: &Ctx) -> Vec<GroupSpec> {
    let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
    vec![
        GroupSpec::new(
            "build",
            "Athena",
            vec![
                RowSpec::new("about.version", "Version").text(ctx.version.to_string(), false),
                RowSpec::new("about.build", "Build")
                    .text(
                        format!(
                            "{} · {} · {}",
                            sentence(profile),
                            sentence(std::env::consts::OS),
                            std::env::consts::ARCH
                        ),
                        false,
                    ),
                RowSpec::new("about.license", "Licence")
                    .describe("Free software under the GNU General Public License, version 3 or later.")
                    .text("GPL-3.0-or-later", false),
            ],
        ),
        super::updates::group(ctx.update, ctx.version),
        GroupSpec::new(
            "notices",
            "Third-party notices",
            vec![RowSpec::new("about.notices", "Notices")
                .describe("What this app contains of other projects (Zed, Goose, models.dev, GPUI Kit and the crates it builds on, and the MIT-licensed prompts and skills) and their licences.")
                .buttons(vec![ButtonSpec::new("copy", "Copy the notices", Look::Outline)])
                .keywords("licences licenses open source credits")],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::fixture::FixtureSettings;
    use crate::settings::api::SettingsApi as _;

    static MEMORY: std::sync::OnceLock<ModelMemory> = std::sync::OnceLock::new();

    fn ctx_for<'a>(
        data: &'a Data,
        native: &'a Native,
        themes: &'a [ThemeInfo],
        models: &'a [ModelOpt],
        curator: &'a CuratorRun,
    ) -> Ctx<'a> {
        Ctx {
            data,
            native,
            themes,
            models,
            memory: MEMORY.get_or_init(Default::default),
            models_loaded: true,
            models_error: None,
            draft: None,
            context_added: &[],
            curator,
            update: &crate::model::update::UpdateState::Idle,
            importing: None,
            version: "0.0.0-test",
            now_ms: 0,
        }
    }

    #[test]
    fn every_page_has_rows_with_unique_ids() {
        let data = FixtureSettings::sample().read().unwrap();
        let (native, curator) = (Native::default(), CuratorRun::default());
        let models = vec![ModelOpt {
            provider: "local".into(),
            provider_name: "Local".into(),
            model: "qwen3-coder".into(),
            name: None,
        }];
        let ctx = ctx_for(&data, &native, &[], &models, &curator);
        let mut ids = std::collections::HashSet::new();
        for section in Section::ALL.iter().filter(|s| !s.reads_own_data()) {
            let groups = page(*section, &ctx);
            assert!(!groups.is_empty(), "{section:?} has no groups");
            for group in &groups {
                for row in group.all_rows() {
                    assert!(ids.insert(row.id.clone()), "duplicate row id {}", row.id);
                }
            }
        }
    }

    /// Flaw 25 of Phase 12: with nothing saved yet, or a word in the file nobody knows, a row of
    /// choices has one chosen, a list shows its value or what stands for none, and a switch has a
    /// default to show.
    #[test]
    fn every_choice_shows_what_is_in_use() {
        let mut data = FixtureSettings::sample().read().unwrap();
        let (native, curator) = (Native::default(), CuratorRun::default());
        for odd in [false, true] {
            data.config = athena_core::config::defaults();
            if odd {
                let odd = serde_json::json!({
                    "approvals": {"mode": "sometimes"}, "terminal": {"sandbox": "high"},
                    "budget": {"profile": "fast", "review_mode": "never"},
                    "agent": {"reasoning_effort": "huge", "image_input_mode": "maybe"},
                });
                athena_core::config::deep_merge(&mut data.config, &odd);
            }
            let ctx = ctx_for(&data, &native, &[], &[], &curator);
            for section in Section::ALL.iter().filter(|s| !s.reads_own_data()) {
                let groups = page(*section, &ctx);
                for row in groups.iter().flat_map(|group| group.all_rows()) {
                    let has = |options: &[Opt], value: &str| options.iter().any(|o| o.value == value);
                    match &row.control {
                        Control::Choice { options, value } => {
                            assert!(has(options, value), "{}: none of its choices is {value:?}", row.id)
                        }
                        Control::Select { options, value, placeholder } => assert!(
                            has(options, value) || !placeholder.is_empty(),
                            "{} shows nothing for {value:?}",
                            row.id
                        ),
                        Control::Toggle(_) => {
                            if let Some(key) = row.id.strip_prefix("cfg:") {
                                assert!(data.get(key).is_boolean(), "{key} has no default");
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// Flaw 30 of Phase 12 read "A commands run in the sandbox may write here".
    #[test]
    fn the_sandboxs_folders_say_whose_commands_may_write_there() {
        let data = FixtureSettings::sample().read().unwrap();
        let (native, curator) = (Native::default(), CuratorRun::default());
        let ctx = ctx_for(&data, &native, &[], &[], &curator);
        let rows: Vec<RowSpec> = Section::ALL
            .iter()
            .filter(|s| !s.reads_own_data())
            .flat_map(|section| page(*section, &ctx))
            .flat_map(|group| group.all_rows().into_iter().cloned().collect::<Vec<_>>())
            .collect();
        let add = rows.iter().find(|row| row.id == "grant.add").expect("the row");
        assert_eq!(
            add.description,
            "Commands run in the sandbox may write here, as they may in the thread's own folder."
        );
    }

    #[test]
    fn model_options_always_offer_the_value_in_use() {
        let models = vec![ModelOpt {
            provider: "a".into(),
            provider_name: "A".into(),
            model: "m1".into(),
            name: None,
        }];
        // The id is the value; a person reads the name.
        let name = |id: &str| {
            if id == "b" {
                "Bee".to_string()
            } else {
                id.to_string()
            }
        };
        assert_eq!(model_options(&models, &Default::default(), Some("a/m1"), name).len(), 1);
        let with = model_options(&models, &Default::default(), Some("b/gone"), name);
        assert_eq!(with.len(), 2);
        assert_eq!(with[0].value, "b/gone");
        assert_eq!(with[0].label, "gone  ·  Bee");
        assert_eq!(model_options(&models, &Default::default(), Some("/"), name).len(), 1);
        assert_eq!(split_model("openrouter/anthropic/claude"), Some(("openrouter".into(), "anthropic/claude".into())));
        assert_eq!(split_model("nomodel"), None);
    }
}
