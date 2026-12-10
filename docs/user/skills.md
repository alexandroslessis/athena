# Skills

A skill is a set of instructions for one kind of task ("how we cut a release", "how to debug a
flaky test"), written as a `SKILL.md` file in a folder of its own. The agent sees a list of its
skills with one line each and loads the whole text when a task fits. Skills are how Athena gets
better at your work over time: the agent can write new ones and fix the ones that went wrong.

## Using a skill

You rarely have to do anything: the agent loads a skill when the task matches its description.
To use one on purpose, type `/` in the message box and pick it (skills are listed after the
commands), optionally followed by what to do: `/systematic-debugging the login test fails
sometimes`.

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
archived here. One from a shared folder can only be switched off.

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

## The curator, staging and review results

- **Settings ▸ Maintenance ▸ Skills curator** looks after the skills the agent made: on a schedule
  it archives skills unused for a long time, and proposes merging near-duplicates and repairing
  skills that often go wrong. **Run now** runs it
  at once; **Apply its proposals without asking** decides whether its proposals wait for you.
- **Settings ▸ Staging** holds writes waiting for your yes: skill and memory changes the agent made
  after reading something you did not write (a web page, a cloned repository), and every memory
  write while **Settings ▸ Maintenance ▸ Memory ▸ Ask before it saves** is on. Each shows its diff, with **Apply** and **Discard**.
- **Settings ▸ Review results** shows what the background reviews learned since Athena started, the
  learned skills, and the history of skill changes.
