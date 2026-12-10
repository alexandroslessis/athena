# Workflow: how to implement a feature or fix a bug

The procedure every feature in this repo is built with. Follow it in order.

## 0. Orient (5 minutes)

- `git log --oneline -15` and `git status`: what changed lately, is the tree clean.
- Read [AGENTS.md](../AGENTS.md) (rules), then [ARCHITECTURE.md](ARCHITECTURE.md) for where the
  feature lives.
- Find the feature in [GAPS.md](../GAPS.md) (the to-do list) and [FEATURES.md](../FEATURES.md) (what
  is kept, later or dropped). For interface work, the screen's section in
  [native-ui/README.md](native-ui/README.md).
- Search the code for the concept first (`grep -rn` in `crates/`): often the runtime part exists and
  the work is wiring.

## 1. Implement

1. **Backend first.** A new capability is a typed call on `athena_core::Core` in `crates/core`,
   plus a `CoreEvent` if the interface must react; agent behaviour lives in `crates/runtime` or
   `crates/tools`. See [CONVENTIONS.md](CONVENTIONS.md#where-new-code-goes).
2. **The model.** The call is wrapped in `crates/native/src/model/` (the `Backend` seam, with a
   fixture answer for `--fixture`). Nothing outside `model/` calls the core.
3. **The view** under `crates/native/src/<area>/`, reading the model.
4. Errors as readable sentences; blocking work in `spawn_blocking`; long work spawned, with
   progress as events.
5. A module header that says what it is and why (CONVENTIONS.md, "Module header").
6. A decision that changes what the user experiences in a way the plan does not settle goes into
   the module doc and the commit body.

## 2. Test

Unit tests, a runtime turn test if the loop is involved, layout assertions and snapshot stories for
interface work, a live check when a real turn matters, then a user checklist. Details and
templates: [TESTING.md](TESTING.md). Run the set listed there before you commit.

## 3. Document

In the same commit (AGENTS.md rule 9):

- [GAPS.md](../GAPS.md) and [FEATURES.md](../FEATURES.md): mark the item done with the date, and
  what works and what does not.
- [ARCHITECTURE.md](ARCHITECTURE.md) or `docs/native-ui/README.md` (its module table) for a new
  module or a changed flow.
- `scripts/perf/README.md` for a new live check.
- [PITFALLS.md](PITFALLS.md) if you learned a pitfall.

Then run both checks and fix what they report:

```powershell
powershell -NoProfile -File scripts/check-docs.ps1     # every doc link and repository path exists
powershell -NoProfile -File scripts/check-names.ps1    # the old name stays out
```

## 4. Commit and report

Format `cargo fmt -p <crate>` for the crates you changed, commit (format in
[CONVENTIONS.md](CONVENTIONS.md#commits)), push only when the user asked. Report: what they can do
now, what was left out and why, the checks that passed, and a numbered checklist for their own app
(where to click, what should happen).

## Phases and checkpoints (the native UI plan)

Native UI work is planned as phases of checkpoints in
[native-ui/PHASES.md](native-ui/PHASES.md), whose "How the work is run" section is the authority;
the `checkpoint` skill reads it. In short:

- Work in the phase's own worktree and branch (named in the plan's table, `native/p<N>-<slug>`), not in
  the user's checkout.
- One checkpoint at a time: an implementer does the checkpoint's steps in order and stops without
  committing; a fresh reviewer reviews, fixes and commits as `native p<N> cp<x>: ...`. Don't start
  the next checkpoint before the previous one is committed.
- A checkpoint that adds UI adds layout assertions, gallery entries and approved snapshots; the
  progress note under `docs/native-ui/progress/` records what was done and the checklist for the
  user.

## When something goes wrong

**First read [PITFALLS.md](PITFALLS.md).** Then:

1. **Reproduce on your own instance**, never the user's (`ATHENA_HOME` under `target/`; AGENTS.md,
   "Working with the user"). Write a small test that reproduces it.
2. **Find which layer is wrong** by comparing at each boundary: what the view asked the model, what
   the core returned or emitted, what the provider received (the mock provider logs every request),
   what the store holds, what the side files say.
3. **Fix at the root**, not with a view-side workaround, and add a test that fails before the fix.
4. **Don't** loosen a check or delete a failing test to get green, don't `cargo fmt` the whole
   workspace, don't change the store schema, don't kill processes you didn't start.

User reports come as observed behaviour ("clicking X does nothing"): reproduce each one, fix it,
and give a checklist line per symptom.

## When to ask the user

Ask (briefly, with a recommendation) when:

- A decision changes what they experience and the plan does not settle it (keep or drop a
  sub-feature, a default that costs tokens or money).
- Something needs their machine or accounts (signing in, a real API key, their data).
- The work would change the store schema, add a heavy dependency, or touch their running app.

Don't ask about things the code or these docs answer; pick the conventional option and say so in
the report.

## Performance

Out of scope unless asked ("no performance checks for the time being", 2026-11-04). Don't add work
to startup or the per-token streaming path; `scripts/perf/README.md` has the tools and past
findings if you are asked.
