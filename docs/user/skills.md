# Skills

A skill is a set of instructions for one kind of task ("how we cut a release", "how to debug a
flaky test"), written as a `SKILL.md` file in a folder of its own. The agent sees a list of its
skills with one line each and loads the whole text when a task fits. Skills are how Athena gets
better at your work over time: the agent can write new ones and fix the ones that went wrong.

## Using a skill

You rarely have to do anything: the agent loads a skill when the task matches its description.
To use one on purpose, type `/` in the message box and pick it (at the start of a message the
skills are listed after the commands), optionally followed by what to do: `/systematic-debugging
the login test fails sometimes`.

`/` works anywhere in a message, at the start of a word, and a message can use several skills:
"fix the login test with `/systematic-debugging`, then `/requesting-code-review`". After the first
word the list has skills only; commands such as `/plan` and `/compact` stay at the start.

- A picked skill is a **chip**. One `Backspace` removes it. A name you type by hand becomes a chip
  at the space after it, when there is such a skill.
- Only a chip, or a name at the very start of the message, loads a skill. A `/name` inside a text
  you paste stays text.
- **Click a chip**, in the message box or in a message you sent, to read the skill in the right
  panel. The bundled skills, those of other tools and the project's are read-only there; your own
  have an **Edit** button that opens them in **Settings ▸ Skills**.

Athena says when a skill's text goes into the conversation: a **Skill loaded: name** line (several
share one) under your message for the ones attached because they fit it or named by you, and among
the agent's steps for the ones it read itself. Click a name to read the skill. The thread's details
card lists every one ([Thread details](projects-and-threads.md)).

Athena comes with a set of skills (debugging, test-driven development, code review, GitHub,
documents, research and more), and one about Athena itself, `athena`, which the agent loads when
you ask it to configure or change Athena.

## Seeing and managing skills

**Settings ▸ Skills** lists every skill by category, with **Search** and a **Show** filter (**All**,
**On**, **Off**, **Yours**). Each row has a switch: a skill switched off is not offered to the
agent from the next message on. **View** opens a skill: its text, its files, what the curator knows
about it, and buttons:

- **Edit**: change its `SKILL.md` and **Save**. The text is checked like the agent's own writes,
  with the same security scan.
- **Pin** / **Unpin**: a pinned skill is left alone by the curator.
- **Archive**: moves it to the skills archive, where the agent cannot load it; the **Archived**
  list at the bottom of the page has **Restore**.

A skill that came with the app (**Built in**) can be pinned or switched off, not edited or
archived here. One from a shared folder is marked with that folder and can only be switched off.

## Skill folders

Athena can also use the skills other tools keep on your machine. **Settings ▸ Skills ▸ Skill
folders** lists them with how many skills each holds:

- **Folders in your home folder** are on by default when they exist: `~\.agents\skills`,
  `~\.claude\skills` and `~\.codex\skills`. Each has a switch.
- **Your own folders:** **Add folder** picks one; **Remove** takes it off the list (nothing on
  disk is deleted).

These skills are read-only: neither you in the app nor the agent's skill tool changes them. When
two places hold a skill of the same name, yours wins, then the folder higher in the list (your
additions come before the home folders). To change one, make your own skill with the same name.

A change to the list of folders counts from the next thread; an open thread keeps the list it
started with, and can no longer load a skill from a folder you took out.

A skill added, changed or deleted by you or another program, in your own folder or one of these, is
picked up without a restart: from your next message, and in the `/` list when you open it. The list
in an open thread's instructions stays as it was when the thread started, but the new skill is found
with `/`, and attached or read when a task fits it.

Other programs write these folders, so Athena checks what it reads there: a skill that fails the
security scan (in its text, its name or the names of the folders it sits in), is too long or has
an unusable name is left out, and the folder's line names it. A linked skill folder is read;
other links are not followed. A very large folder is read only so far (a few thousand folders),
so add the folder that holds the skills, not a whole drive or your home folder (both are
refused).

What these skills say is treated like your own skills: the agent follows them, and loading one
does not make the thread careful the way a repository's skill does. Keep in them only skills you
trust, and switch a folder off if a tool you don't trust writes into it. Scripts inside them are
not checked, and run like any other command under your mode's rules.

If Athena runs with another data folder (`ATHENA_HOME`), it looks in no home folder: see
[Data, backup and troubleshooting](data-and-troubleshooting.md).

## Writing a skill

- **Ask the agent.** "Make a skill of what we just did" or `/learn` followed by what to learn
  from (a folder, a web page, this conversation). The agent writes it with its skill tool.
- **In the app.** **Settings ▸ Skills ▸ New skill**: a **Name** (lowercase letters, numbers,
  hyphens, dots and underscores), an optional **Category**, and the text, then **Create**.
- **By hand.** Make a folder with a `SKILL.md` in the skills folder (below). The file starts with a
  short header:

  ```markdown
  ---
  name: release-checklist
  description: Use when cutting a release. Tags, builds and checks the installer.
  ---

  # Release checklist

  1. ...
  ```

  The `description` is what the agent sees in its list, so say *when* to use the skill. A skill may
  keep extra files beside `SKILL.md` in `references/`, `templates/`, `scripts/` and `assets/`.

## Where skills live

- **Your skills:** `%APPDATA%\athena\skills\<category>\<name>\SKILL.md`. When Git is installed
  the folder is a git repository: every change, yours or the agent's, is a commit, so any change
  can be undone.
- **The built-in skills** are copied into the same folder when Athena starts. A new version replaces
  the copy only while you have not changed it; a built-in skill you deleted stays deleted.
- **A repository's own skills:** `.agents\skills\` in the repository (the agent may write there),
  plus, read only, `.athena\skills\` and `.claude\skills\`. They are used only in threads working in
  that repository, and are treated as the repository's files, not as your instructions. A skill of
  your own with the same name wins.
- **Other tools' skills:** the folders under [Skill folders](#skill-folders), read where they are.

## The curator, staging and review results

- **Settings ▸ Maintenance ▸ Skills curator** looks after the skills the agent made: on a schedule
  it archives skills unused for a long time, and proposes merging near-duplicates and repairing
  skills that often go wrong. **Run now** runs it
  at once; **Apply its proposals without asking** decides whether its proposals wait for you.
- **Settings ▸ Staging** holds writes waiting for your yes: skill and memory changes the agent made
  after reading something you did not write (a web page, a cloned repository), and every memory
  write while **Settings ▸ Maintenance ▸ Memory ▸ Ask before it saves** is on. Each says in one line
  what was read (files by name, web addresses by host; hover to see them whole), the thread and the
  age, and shows its diff, with **Apply** and **Discard**.
  - When the text changed since, a change that still fits says "Updated to the current text" and
    shows a new diff. Only the diff you see is applied.
  - A change that no longer fits is marked **Conflict**. **Adapt** has a model fit it to the current
    text (one request, two at most, to the **Background review** model of **Settings ▸ Models**). The
    new change waits there with its own diff; nothing is applied until you press **Apply**.
  - Changes to the same skill are together. **Review all** opens their diffs, then **Apply all**
    applies them in order and stops at the first that does not fit, and **Discard all** drops them.
- **Settings ▸ Review results** shows what the background reviews learned since Athena started, the
  learned skills, and the history of skill changes.
