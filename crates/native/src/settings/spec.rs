//! What a settings page is, as data: groups of rows, each row a label, a description and one
//! control. The pages ([`super::pages`]) build these from the core's [`super::api::Data`]; the view
//! ([`super::render`]) draws them with the design layer and turns what the user does into a
//! [`Press`] for [`super::SettingsView`]. Keeping a page as plain data is what lets the search read
//! every row of every page without drawing any, and lets the tests read what a page shows.
//!
//! This is the framework CP7.2 and CP7.3 plug their screens into: a page is a `Vec<GroupSpec>`;
//! the controls are the six t3code's settings use (a switch, a segmented choice, a select, a
//! text-like field, buttons, plain text), plus a switch beside buttons (a skill's row). A row may
//! also hold full-width [`Block`]s under its title line (CP7.2: an entry's text, a skill's
//! markdown, a staged write's diff, a size meter).
//!
//! t3code: `apps/web/src/components/settings/settingsLayout.tsx` (`SettingsSection`,
//! `SettingsRow`: title, description, status line, control at the right), `SettingsGroup.tsx`.

/// One option of a choice or a select.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opt {
    pub value: String,
    pub label: String,
    /// A model's option in a list of models: under its heading, with its star (CP12.9).
    pub model: Option<ModelRow>,
}

/// What a model's row in a select's list shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelRow {
    /// "Favourites", "Recent" or the provider's name.
    pub heading: String,
    /// The readable name, else the id (which `tip` then says).
    pub title: String,
    pub tip: Option<String>,
    pub provider: String,
    pub model: String,
    /// The provider, said beside a favourite or a recent pick.
    pub beside: Option<String>,
}

impl Opt {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            model: None,
        }
    }
}

/// What a text-like field holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    Number,
    /// A file or folder path; a "Browse" button picks one.
    Path,
    /// A secret: drawn as dots, never filled with a stored value, never shown.
    Secret,
    /// Several lines (a memory entry, a SKILL.md): full width, Enter starts a new line.
    Multiline,
}

/// A text-like field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldSpec {
    pub kind: FieldKind,
    /// What the core has (empty for a secret).
    pub value: String,
    pub placeholder: String,
    /// Saves on Enter and when it loses the focus; off for a field of a form (Save reads it).
    pub auto: bool,
    /// A unit shown after it ("days", "requests").
    pub unit: Option<String>,
    /// What a screen reader calls it when the row's title alone does not say (a Context window
    /// row is titled by its model); `None`: the row's title.
    pub name: Option<String>,
}

impl FieldSpec {
    pub fn new(kind: FieldKind, value: impl Into<String>) -> Self {
        Self {
            kind,
            value: value.into(),
            placeholder: String::new(),
            auto: true,
            unit: None,
            name: None,
        }
    }

    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    pub fn form(mut self) -> Self {
        self.auto = false;
        self
    }

    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = Some(unit.into());
        self
    }

    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }
}

/// How a button looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Primary,
    Outline,
    Ghost,
}

/// A button in a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonSpec {
    /// Pressed as `row id + "." + this`.
    pub id: String,
    pub label: String,
    pub look: Look,
    pub disabled: bool,
}

impl ButtonSpec {
    pub fn new(id: impl Into<String>, label: impl Into<String>, look: Look) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            look,
            disabled: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// The control at the right of a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control {
    None,
    Toggle(bool),
    /// A few options side by side (up to four).
    Choice { options: Vec<Opt>, value: String },
    /// A drop-down list.
    Select {
        options: Vec<Opt>,
        value: String,
        placeholder: String,
    },
    Field(FieldSpec),
    Buttons(Vec<ButtonSpec>),
    /// Read-only text (`mono`: a path or an id).
    Text { text: String, mono: bool },
    /// A shortcut, drawn as keys.
    Keys(String),
    /// A switch (pressed as a toggle) after some buttons.
    SwitchAndButtons { on: bool, buttons: Vec<ButtonSpec> },
    /// A number with a minus and a plus button beside it (pressed as the buttons `down` and
    /// `up`; v0.5.1, the text sizes): `value` and `unit` shown, each button disabled at its bound.
    Stepper { value: u32, min: u32, max: u32, unit: String },
}

/// Something drawn full width under a row's title line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// Wrapped text, whole (`mono`: a file's source).
    Text { text: String, mono: bool },
    /// Rendered markdown; web links open, other links do nothing.
    Markdown(String),
    /// A diff, whole and wrapped: what the user approves is never cut.
    Diff(std::sync::Arc<crate::thread::diff::Diff>),
    /// How full a store is.
    Meter { used: usize, limit: usize },
    /// A page's large figure and what it counts (the Usage page).
    Headline { value: String, caption: String },
    /// Labelled figures side by side, wrapping when narrow.
    Stats(Vec<Stat>),
    /// A table with a heading row.
    Table(Table),
    /// A bar a day (the Usage page, CP12.13).
    Chart(Chart),
    /// A muted explanation.
    Note(String),
    /// Muted lines in the middle of the card (nothing to show).
    Message(Vec<String>),
}

/// [`Block::Chart`]: bars over one scale, oldest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chart {
    pub id: String,
    /// What the whole chart shows, for a screen reader.
    pub name: String,
    /// The value at the top of the scale.
    pub top: String,
    /// The labels under the first and the last bar.
    pub ends: [String; 2],
    pub bars: Vec<ChartBar>,
}

/// One bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChartBar {
    /// Its day and figures, in the tooltip.
    pub tip: String,
    /// Its height in thousandths of the scale.
    pub height: u16,
    /// There is something on the day whose size is not known (calls with no price): a short
    /// grey stub, not an empty day.
    pub unknown: bool,
}

/// One figure of [`Block::Stats`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stat {
    pub label: String,
    pub value: String,
}

/// A table: a first column that takes the room left (a name, which wraps), then columns of fixed
/// width with their text at the right.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    /// Names the elements: `table:<id>`, `th:<id>:<column>`, `td:<id>:<row>:<column>`.
    pub id: String,
    /// The first column's heading.
    pub name: String,
    /// The other columns: heading and width in pixels.
    pub columns: Vec<(String, u16)>,
    pub rows: Vec<TableRow>,
    /// Said instead of rows when there are none.
    pub empty: String,
}

/// One row of a [`Table`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableRow {
    pub name: String,
    /// One for each of the table's columns.
    pub cells: Vec<Cell>,
    /// A thin bar under the name: this part of that whole.
    pub share: Option<(u64, u64)>,
}

/// One figure of a [`TableRow`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    /// A smaller line under it ("36 of 75 priced").
    pub note: Option<String>,
}

impl Cell {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            note: None,
        }
    }
}

/// A small label beside a title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Good,
    Warn,
}

/// One row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowSpec {
    /// Stable: the element id, the key of the row's saved or error state, and what a press names.
    pub id: String,
    pub title: String,
    pub description: String,
    /// What a hover over the description says (the whole of what it names shortly).
    pub description_tip: Option<String>,
    /// A line under the description in muted text (a note the core makes: "applies from the next
    /// turn", a warning about an entry).
    pub note: Option<String>,
    /// What a hover over the note says (the exact time behind "2 hours ago").
    pub note_tip: Option<String>,
    pub badges: Vec<(String, Tone)>,
    pub control: Control,
    /// Rows nested under this one (an endpoint's form), drawn under it inside the same group.
    pub children: Vec<RowSpec>,
    /// The title is shown whole, wrapped (a memory entry is its own title).
    pub wraps: bool,
    /// Full-width content under the title line.
    pub blocks: Vec<Block>,
    /// More words the search matches.
    pub keywords: String,
}

impl RowSpec {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: String::new(),
            description_tip: None,
            note: None,
            note_tip: None,
            badges: Vec::new(),
            control: Control::None,
            children: Vec::new(),
            wraps: false,
            blocks: Vec::new(),
            keywords: String::new(),
        }
    }

    pub fn describe(mut self, text: impl Into<String>) -> Self {
        self.description = text.into();
        self
    }

    /// Says more when the pointer rests on the description.
    pub fn description_tip(mut self, text: impl Into<String>) -> Self {
        self.description_tip = Some(text.into());
        self
    }

    pub fn note(mut self, text: impl Into<String>) -> Self {
        self.note = Some(text.into());
        self
    }

    /// Says more when the pointer rests on the note.
    pub fn note_tip(mut self, text: impl Into<String>) -> Self {
        self.note_tip = Some(text.into());
        self
    }

    pub fn badge(mut self, text: impl Into<String>, tone: Tone) -> Self {
        self.badges.push((text.into(), tone));
        self
    }

    pub fn control(mut self, control: Control) -> Self {
        self.control = control;
        self
    }

    pub fn keywords(mut self, words: impl Into<String>) -> Self {
        self.keywords = words.into();
        self
    }

    pub fn children(mut self, rows: Vec<RowSpec>) -> Self {
        self.children = rows;
        self
    }

    pub fn wrapping(mut self) -> Self {
        self.wraps = true;
        self
    }

    pub fn block(mut self, block: Block) -> Self {
        self.blocks.push(block);
        self
    }

    pub fn switch_and_buttons(self, on: bool, buttons: Vec<ButtonSpec>) -> Self {
        self.control(Control::SwitchAndButtons { on, buttons })
    }

    pub fn toggle(self, on: bool) -> Self {
        self.control(Control::Toggle(on))
    }

    pub fn choice(self, options: &[(&str, &str)], value: &str) -> Self {
        self.control(Control::Choice {
            options: options.iter().map(|(v, l)| Opt::new(*v, *l)).collect(),
            value: value.to_string(),
        })
    }

    pub fn select(self, options: Vec<Opt>, value: &str, placeholder: &str) -> Self {
        self.control(Control::Select {
            options,
            value: value.to_string(),
            placeholder: placeholder.to_string(),
        })
    }

    pub fn field(self, field: FieldSpec) -> Self {
        self.control(Control::Field(field))
    }

    pub fn buttons(self, buttons: Vec<ButtonSpec>) -> Self {
        self.control(Control::Buttons(buttons))
    }

    /// A stepper over `min..=max` at `value`, shown with `unit` (`14 px`).
    pub fn stepper(self, value: u32, min: u32, max: u32, unit: &str) -> Self {
        self.control(Control::Stepper {
            value,
            min,
            max,
            unit: unit.to_string(),
        })
    }

    pub fn text(self, text: impl Into<String>, mono: bool) -> Self {
        self.control(Control::Text {
            text: text.into(),
            mono,
        })
    }

    /// Whether `words` (lower case) all occur in the row's title, description or keywords.
    pub fn matches(&self, words: &[String]) -> bool {
        let haystack =
            format!("{} {} {}", self.title, self.description, self.keywords).to_lowercase();
        words.iter().all(|w| haystack.contains(w))
    }
}

/// A group's explanation ([`GroupSpec::about`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    pub id: String,
    pub text: String,
}

impl About {
    /// Whether every word of a search (lower case) is in it.
    pub fn matches(&self, words: &[String]) -> bool {
        let text = self.text.to_lowercase();
        words.iter().all(|word| text.contains(word.as_str()))
    }
}

/// A titled group of rows (t3code's `SettingsSection`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupSpec {
    pub id: String,
    pub title: String,
    /// What the group is about, under its title: a line of text, not a row (flaw 58).
    pub about: Option<About>,
    pub rows: Vec<RowSpec>,
    /// A button at the right of the title ("Add endpoint").
    pub action: Option<ButtonSpec>,
    /// Said instead of rows when there are none.
    pub empty: Option<String>,
}

impl GroupSpec {
    pub fn new(id: impl Into<String>, title: impl Into<String>, rows: Vec<RowSpec>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            about: None,
            rows,
            action: None,
            empty: None,
        }
    }

    /// `id` names the line and keys the state of a change said under it.
    pub fn about(mut self, id: impl Into<String>, text: impl Into<String>) -> Self {
        self.about = Some(About {
            id: id.into(),
            text: text.into(),
        });
        self
    }

    pub fn action(mut self, button: ButtonSpec) -> Self {
        self.action = Some(button);
        self
    }

    pub fn empty(mut self, text: impl Into<String>) -> Self {
        self.empty = Some(text.into());
        self
    }

    /// Every row, nested ones included.
    pub fn all_rows(&self) -> Vec<&RowSpec> {
        fn walk<'a>(rows: &'a [RowSpec], out: &mut Vec<&'a RowSpec>) {
            for row in rows {
                out.push(row);
                walk(&row.children, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.rows, &mut out);
        out
    }
}

/// What the user did to a row's control.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
    Toggle(bool),
    /// An option of a choice or a select.
    Pick(String),
    /// A field was committed (Enter, or it lost the focus changed).
    Text(String),
    /// A button of the row (its id inside the row).
    Button(String),
}

/// What a row shows about its last change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowState {
    Saving,
    /// Something slower than a save (a model request), said in these words; the row's buttons
    /// wait for it.
    Working(&'static str),
    /// Done; the text is what the core said (empty: just "Saved").
    Saved(String),
    /// The core refused it (its text): nothing changed.
    Failed(String),
}
