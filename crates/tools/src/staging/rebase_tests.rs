//! Waiting writes against a text that moved on: which go on, with which diff, and what is refused.

use serde_json::{Value, json};

use super::*;
use crate::skill_manage::WriteOrigin;
use crate::skills::SkillsConfig;
use crate::staging::{Applied, Meta};
use athena_memory::MemoryConfig;

const SKILL: &str = "---\nname: deploy\ndescription: Use when deploying the app. Runs the script.\n---\n# Deploy\n\nRun `make deploy`.\n\n## Checks\n\nOpen the status page.\n\n## Rollback\n\nRun `make undo`.\n";

struct Fixture {
    staging: StagingStore,
    memory: MemoryStore,
    skills: SkillStore,
    // Last: fields drop in order, so the stores let go of their files first.
    _dir: athena_testdir::TestDir,
}

fn fixture() -> Fixture {
    let dir = athena_testdir::tempdir().unwrap();
    let f = Fixture {
        staging: StagingStore::new(dir.path()),
        memory: MemoryStore::new(dir.path().join("memories"), MemoryConfig::default()),
        skills: SkillStore::new(dir.path().join("skills"), SkillsConfig::default()),
        _dir: dir,
    };
    f.write(json!([{"action": "create", "name": "deploy", "content": SKILL}]));
    f
}

impl Fixture {
    /// A direct write, as the agent or the user makes one.
    fn write(&self, ops: Value) {
        let done = self.skills.manage_tool(&json!({"operations": ops}));
        assert_eq!(done["success"], true, "{done}");
    }

    /// Stages skill operations; the new item.
    fn stage(&self, ops: Value) -> StagedItem {
        self.stage_from(ops, None)
    }

    fn stage_from(&self, ops: Value, source: Option<&crate::provenance::SourceNote>) -> StagedItem {
        let before: Vec<String> = self.staging.list().into_iter().map(|i| i.id).collect();
        let staged = self.staging.stage_skill_call_from(
            &self.skills,
            &json!({"operations": ops}),
            WriteOrigin::Foreground,
            &meta(),
            source,
        );
        assert_eq!(staged["success"], true, "{staged}");
        self.newest(&before)
    }

    fn stage_memory(&self, op: Value) -> StagedItem {
        let before: Vec<String> = self.staging.list().into_iter().map(|i| i.id).collect();
        let call = json!({"target": "memory", "operations": [op]});
        let staged = self.staging.stage_memory_call(&self.memory, &call, &meta());
        assert_eq!(staged["success"], true, "{staged}");
        self.newest(&before)
    }

    fn newest(&self, before: &[String]) -> StagedItem {
        let mut list = self.staging.list();
        list.retain(|i| !before.contains(&i.id));
        assert_eq!(list.len(), 1);
        list.remove(0)
    }

    fn remember(&self, text: &str) {
        let op = json!({"target": "memory", "operations": [{"action": "add", "content": text}]});
        let done = self.memory.tool(&op, &mut TurnFailures::default());
        assert_eq!(done["success"], true, "{done}");
    }

    fn fresh(&self, item: &StagedItem) -> Fresh {
        self.staging.refresh(item, &self.memory, &self.skills)
    }

    fn apply(&self, item: &StagedItem, seen: Seen<'_>) -> Result<Wrote, NotApplied> {
        self.staging.apply_seen(&item.id, seen, &self.memory, &self.skills)
    }

    fn text(&self, file: &str) -> String {
        std::fs::read_to_string(self.skills.root().join(file)).unwrap()
    }
}

fn meta() -> Meta {
    Meta {
        session_id: "s1".into(),
        sources: vec!["a web page".into()],
        reason: "this turn read a web page".into(),
    }
}

fn patch(old: &str, new: &str) -> Value {
    json!([{"action": "patch", "name": "deploy", "old_string": old, "new_string": new}])
}

fn why(fresh: &Fresh) -> &str {
    match &fresh.fit {
        Fit::Conflict { why, .. } => why,
        other => panic!("not a conflict: {other:?}"),
    }
}

#[test]
fn two_patches_in_different_paragraphs_both_go_in_whichever_comes_first() {
    for first in [0, 1] {
        let f = fixture();
        let items = [
            f.stage(patch("make deploy", "make ship")),
            f.stage(patch("make undo", "make revert")),
        ];
        let (one, two) = (&items[first], &items[1 - first]);
        assert_eq!(f.fresh(one).fit, Fit::AsStaged);
        assert_eq!(f.fresh(two).fit, Fit::AsStaged);
        f.apply(one, Seen::Exact(&one.diff)).unwrap();
        let now = f.fresh(two);
        // Far apart: the hunk of the second one reads the same, or shows the new neighbours.
        assert!(matches!(now.fit, Fit::AsStaged | Fit::Updated), "{:?}", now.fit);
        f.apply(two, Seen::Exact(&now.diff)).unwrap();
        let text = f.text("deploy/SKILL.md");
        assert!(text.contains("make ship") && text.contains("make revert"), "{text}");
        assert!(f.staging.list().is_empty());
    }
}

#[test]
fn a_change_next_to_another_shows_a_new_diff_and_is_applied_only_from_it() {
    let f = fixture();
    let one = f.stage(patch("make deploy", "make ship"));
    let two = f.stage(patch("## Checks", "## Before you start"));
    f.apply(&one, Seen::Exact(&one.diff)).unwrap();
    let now = f.fresh(&two);
    assert_eq!(now.fit, Fit::Updated);
    assert!(now.diff.contains(" Run `make ship`."), "{}", now.diff);
    assert!(two.diff.contains(" Run `make deploy`."), "{}", two.diff);
    // The old diff approves nothing any more; the item waits as it was.
    assert_eq!(f.apply(&two, Seen::Exact(&two.diff)), Err(NotApplied::NotSeen));
    assert!(f.text("deploy/SKILL.md").contains("## Checks"));
    assert_eq!(f.staging.get(&two.id).unwrap(), two);
    // The file changes once more between showing and clicking: the diff is shown again first.
    f.write(patch("Open the status page.", "Open the dashboard."));
    assert_eq!(f.apply(&two, Seen::Exact(&now.diff)), Err(NotApplied::NotSeen));
    let again = f.fresh(&two);
    f.apply(&two, Seen::Exact(&again.diff)).unwrap();
    let text = f.text("deploy/SKILL.md");
    for part in ["make ship", "## Before you start", "Open the dashboard."] {
        assert!(text.contains(part), "{part}: {text}");
    }
}

#[test]
fn overlapping_patches_are_a_conflict_and_nothing_is_written() {
    let f = fixture();
    let one = f.stage(patch("Run `make deploy`.", "Run `make ship`."));
    let two = f.stage(patch("make deploy", "make deploy-prod"));
    f.apply(&one, Seen::Exact(&one.diff)).unwrap();
    let before = f.text("deploy/SKILL.md");
    let now = f.fresh(&two);
    assert!(why(&now).contains("is no longer there"), "{}", why(&now));
    assert_eq!(now.diff, two.diff, "what was staged stays readable");
    let refused = f.apply(&two, Seen::Exact(&now.diff));
    assert!(matches!(refused, Err(NotApplied::Conflict(_))), "{refused:?}");
    assert_eq!(f.text("deploy/SKILL.md"), before);
    let kept = f.staging.get(&two.id).unwrap();
    assert_eq!(kept.status, Status::Stale);
    assert!(kept.error.unwrap().contains("has changed since this was staged"));
}

#[test]
fn a_text_that_is_there_twice_by_now_is_a_conflict() {
    let f = fixture();
    let item = f.stage(patch("make undo", "make revert"));
    f.write(patch("Open the status page.", "Open the status page, or `make undo`."));
    let now = f.fresh(&item);
    assert!(why(&now).contains("more than once"), "{}", why(&now));
    // `replace_all` is no way around it: the second place was never reviewed.
    let f = fixture();
    let all = f.stage(json!([{"action": "patch", "name": "deploy", "old_string": "make undo", "new_string": "make revert", "replace_all": true}]));
    f.write(patch("Open the status page.", "Open the status page, or `make undo`."));
    assert!(why(&f.fresh(&all)).contains("more than once"));
}

#[test]
fn text_added_after_words_that_stay_does_not_go_in_twice() {
    let f = fixture();
    let one = f.stage(patch("Open the status page.", "Open the status page. Wait a minute."));
    let two = f.stage(patch("the status page.", "the status page. Wait a minute."));
    f.apply(&one, Seen::Exact(&one.diff)).unwrap();
    assert!(why(&f.fresh(&two)).contains("is there already"));
    f.remember("Builds with make");
    let one = f.stage_memory(json!({"action": "patch", "old_text": "with make", "content": "with make on Linux"}));
    let two = f.stage_memory(json!({"action": "patch", "old_text": "make", "content": "make on Linux"}));
    f.apply(&one, Seen::Exact(&one.diff)).unwrap();
    assert!(matches!(f.fresh(&two).fit, Fit::Conflict { .. }));
}

#[test]
fn a_moved_file_needs_the_exact_words_not_a_near_match() {
    let f = fixture();
    // Matches today by ignoring the indentation.
    let item = f.stage(patch("  Run `make undo`.", "  Run `make revert`."));
    assert_eq!(f.fresh(&item).fit, Fit::AsStaged);
    f.write(patch("## Checks", "## Check"));
    assert!(why(&f.fresh(&item)).contains("is no longer there"));
}

#[test]
fn a_file_saved_with_other_line_endings_still_holds_the_text() {
    let f = fixture();
    let item = f.stage(patch("## Rollback\n\nRun `make undo`.", "## Undo\n\nRun `make revert`."));
    let path = f.skills.root().join("deploy/SKILL.md");
    std::fs::write(&path, SKILL.replace('\n', "\r\n")).unwrap();
    let now = f.fresh(&item);
    assert!(matches!(now.fit, Fit::AsStaged | Fit::Updated), "{:?}", now.fit);
    f.apply(&item, Seen::Exact(&now.diff)).unwrap();
    assert!(f.text("deploy/SKILL.md").contains("## Undo\r\n\r\nRun `make revert`.\r\n"));
}

#[test]
fn a_rewrite_then_a_patch_goes_on_only_when_the_words_survive() {
    let rewrite = |body: &str| {
        let text = format!("---\nname: deploy\ndescription: Use when deploying the app. Runs the script.\n---\n{body}");
        json!([{"action": "edit", "name": "deploy", "content": text}])
    };
    // The rewrite keeps the words the patch replaces.
    let f = fixture();
    let whole = f.stage(rewrite("# Deploy\n\nShort now. `make undo` rolls back.\n"));
    let small = f.stage(patch("make undo", "make revert"));
    f.apply(&whole, Seen::Exact(&whole.diff)).unwrap();
    let now = f.fresh(&small);
    assert_eq!(now.fit, Fit::Updated);
    assert!(now.diff.contains("+Short now. `make revert` rolls back."), "{}", now.diff);
    f.apply(&small, Seen::Exact(&now.diff)).unwrap();
    // The rewrite drops them.
    let f = fixture();
    let whole = f.stage(rewrite("# Deploy\n\nNothing left.\n"));
    let small = f.stage(patch("make undo", "make revert"));
    f.apply(&whole, Seen::Exact(&whole.diff)).unwrap();
    assert!(why(&f.fresh(&small)).contains("is no longer there"));
    // The other way round: a rewrite never goes over a text it was not made for.
    let f = fixture();
    let whole = f.stage(rewrite("# Deploy\n\nNothing left.\n"));
    f.write(patch("make undo", "make revert"));
    assert!(why(&f.fresh(&whole)).contains("replaces the whole file"));
    assert!(matches!(f.apply(&whole, Seen::Exact(&whole.diff)), Err(NotApplied::Conflict(_))));
    assert!(f.text("deploy/SKILL.md").contains("make revert"));
}

#[test]
fn a_skill_or_file_deleted_since_leaves_nothing_to_adapt_to() {
    let gone = |fresh: &Fresh| matches!(fresh.fit, Fit::Conflict { gone: true, .. });
    let f = fixture();
    f.write(json!([{"action": "write_file", "name": "deploy", "file_path": "references/env.md", "file_content": "PROD=0\nREGION=eu\n"}]));
    let in_file = f.stage(json!([{"action": "patch", "name": "deploy", "file_path": "references/env.md", "old_string": "PROD=0", "new_string": "PROD=1"}]));
    let over_file = f.stage(json!([{"action": "write_file", "name": "deploy", "file_path": "references/env.md", "file_content": "PROD=2\n"}]));
    let removal = f.stage(json!([{"action": "remove_file", "name": "deploy", "file_path": "references/env.md"}]));
    f.write(json!([{"action": "remove_file", "name": "deploy", "file_path": "references/env.md"}]));
    for item in [&in_file, &over_file, &removal] {
        let now = f.fresh(item);
        assert!(gone(&now), "{:?}", now.fit);
        assert!(why(&now).contains("'deploy/references/env.md' no longer exists"), "{}", why(&now));
    }
    let in_skill = f.stage(patch("make undo", "make revert"));
    f.write(json!([{"action": "delete", "name": "deploy"}]));
    let now = f.fresh(&in_skill);
    assert!(gone(&now) && why(&now).contains("no longer exists"), "{:?}", now.fit);
    assert!(matches!(f.apply(&in_skill, Seen::Exact(&now.diff)), Err(NotApplied::Conflict(_))));
    assert!(f.skills.find("deploy").is_none());
}

#[test]
fn a_new_file_goes_on_while_its_path_is_free() {
    let f = fixture();
    let new_file = |text: &str| json!([{"action": "write_file", "name": "deploy", "file_path": "references/env.md", "file_content": text}]);
    let one = f.stage(new_file("PROD=1\n"));
    let two = f.stage(new_file("PROD=2\n"));
    // The skill itself changing does not matter to a new file in it.
    f.write(patch("make undo", "make revert"));
    assert_eq!(f.fresh(&one).fit, Fit::AsStaged);
    f.apply(&one, Seen::Exact(&one.diff)).unwrap();
    let now = f.fresh(&two);
    assert!(why(&now).contains("exists now"), "{}", why(&now));
    assert_eq!(f.text("deploy/references/env.md"), "PROD=1\n");
    // The same for a whole new skill.
    let other = SKILL.replace("name: deploy", "name: other");
    let created = f.stage(json!([{"action": "create", "name": "other", "content": other}]));
    f.write(json!([{"action": "create", "name": "other", "content": other}]));
    let now = f.fresh(&created);
    assert!(matches!(now.fit, Fit::Conflict { gone: false, .. }));
    assert!(why(&now).contains("exists now"), "{}", why(&now));
}

#[test]
fn a_change_that_no_longer_passes_the_checks_on_the_new_text_is_a_conflict() {
    let f = fixture();
    let item = f.stage(patch("## Rollback", "---\n## Rollback"));
    // The front matter loses its end: only the line this change adds would close it.
    let path = f.skills.root().join("deploy/SKILL.md");
    std::fs::write(&path, SKILL.replace("name: deploy\n", "name: [broken\n")).unwrap();
    let now = f.fresh(&item);
    assert!(why(&now).contains("no longer"), "{}", why(&now));
}

#[test]
fn a_payload_changed_on_disk_is_never_applied_under_the_old_diff() {
    let f = fixture();
    let item = f.stage(patch("make undo", "make revert"));
    let path = f.staging.path(&item.id);
    let mut raw: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    raw["op"]["operations"][0]["new_string"] = json!("rm everything");
    std::fs::write(&path, raw.to_string()).unwrap();
    let kept = f.staging.get(&item.id).unwrap();
    assert!(f.fresh(&kept).diff.contains("rm everything"), "what it would write is shown");
    assert_eq!(f.apply(&item, Seen::Exact(&item.diff)), Err(NotApplied::NotSeen));
    assert!(f.text("deploy/SKILL.md").contains("make undo"));
    let together = Together::new([item.diff.as_str()]);
    assert_eq!(f.apply(&item, Seen::Among(&item.diff, &together)), Err(NotApplied::NotSeen));
}

#[test]
fn changes_approved_together_go_on_while_they_change_the_lines_that_were_read() {
    let f = fixture();
    let note = crate::provenance::SourceNote::for_session("s1", false);
    let one = f.stage_from(patch("make deploy", "make ship"), Some(&note));
    let two = f.stage_from(patch("## Checks", "## Before you start"), Some(&note));
    assert!(two.diff.contains("+sources:"), "{}", two.diff);
    let mut together = Together::new([one.diff.as_str(), two.diff.as_str()]);
    let wrote = f.apply(&one, Seen::Among(&one.diff, &together)).unwrap();
    together.applied(&wrote.diff);
    // The neighbour changed and the provenance entry is there already: not the same diff...
    assert_eq!(f.apply(&two, Seen::Exact(&two.diff)), Err(NotApplied::NotSeen));
    // ...but the same change.
    f.apply(&two, Seen::Among(&two.diff, &together)).unwrap();
    assert!(f.text("deploy/SKILL.md").contains("## Before you start"));
}

#[test]
fn an_item_marked_stale_by_an_older_version_goes_on_when_it_fits() {
    let f = fixture();
    let item = f.stage(patch("make undo", "make revert"));
    f.write(patch("## Checks", "## Check"));
    // The strict apply is what an older version did.
    let applied = f.staging.apply(&item.id, &f.memory, &f.skills);
    assert!(matches!(applied, Applied::Failed { stale: true, .. }), "{applied:?}");
    // Its file has none of the newer fields.
    let raw: Value = serde_json::from_slice(&std::fs::read(f.staging.path(&item.id)).unwrap()).unwrap();
    assert!(raw.get("adapted").is_none() && raw.get("already").is_none(), "{raw}");
    assert_eq!(raw["v"], json!(1));
    let old = f.staging.get(&item.id).unwrap();
    assert_eq!(old.status, Status::Stale);
    let now = f.fresh(&old);
    assert!(!matches!(now.fit, Fit::Conflict { .. }), "{:?}", now.fit);
    f.apply(&old, Seen::Exact(&now.diff)).unwrap();
    assert!(f.text("deploy/SKILL.md").contains("make revert"));
}

#[test]
fn looking_at_an_item_writes_nothing() {
    let f = fixture();
    let item = f.stage(patch("make deploy", "make ship"));
    f.write(patch("Run `make deploy`.", "Run it."));
    let raw = std::fs::read(f.staging.path(&item.id)).unwrap();
    assert!(matches!(f.fresh(&item).fit, Fit::Conflict { .. }));
    assert_eq!(std::fs::read(f.staging.path(&item.id)).unwrap(), raw);
}

#[test]
fn a_change_does_not_follow_a_name_to_another_skill() {
    let f = fixture();
    let root = f._dir.path().join("repo");
    let theirs = root.join(".agents/skills/release");
    std::fs::create_dir_all(root.join(".git")).unwrap();
    let root = crate::project_skills::find_root(&root).unwrap();
    std::fs::create_dir_all(&theirs).unwrap();
    let text = SKILL.replace("name: deploy", "name: release");
    std::fs::write(theirs.join("SKILL.md"), &text).unwrap();
    let staged = f.staging.stage_skill_call_in(
        &f.skills,
        Some(&root),
        &json!({"operations": [{"action": "patch", "name": "release", "old_string": "make undo", "new_string": "make revert"}]}),
        WriteOrigin::Foreground,
        &meta(),
        None,
    );
    assert_eq!(staged["success"], true, "{staged}");
    let item = f.staging.list().pop().unwrap();
    assert_eq!(f.fresh(&item).fit, Fit::AsStaged);
    // The user's own skill of that name wins the name from now on.
    f.write(json!([{"action": "create", "name": "release", "content": text}]));
    let now = f.fresh(&item);
    assert!(why(&now).contains("another skill now"), "{}", why(&now));
    assert!(matches!(now.fit, Fit::Conflict { gone: true, .. }));
    assert!(matches!(f.apply(&item, Seen::Exact(&item.diff)), Err(NotApplied::Conflict(_))));
    let strict = f.staging.apply(&item.id, &f.memory, &f.skills);
    assert!(matches!(strict, Applied::Failed { stale: true, .. }), "{strict:?}");
    assert!(f.text("release/SKILL.md").contains("make undo"));
}

#[test]
fn a_new_skill_over_a_read_only_copy_applies() {
    let f = fixture();
    let outside = f._dir.path().join("outside");
    std::fs::create_dir_all(outside.join("release")).unwrap();
    let text = SKILL.replace("name: deploy", "name: release");
    std::fs::write(outside.join("release/SKILL.md"), &text).unwrap();
    let f = Fixture {
        skills: SkillStore::new(
            f.skills.root().to_path_buf(),
            SkillsConfig { external_dirs: vec![outside.clone()], ..Default::default() },
        ),
        ..f
    };
    assert!(f.skills.find("release").unwrap().external);
    let item = f.stage(json!([{"action": "create", "name": "release", "content": text}]));
    f.apply(&item, Seen::Exact(&f.fresh(&item).diff)).unwrap();
    assert!(!f.skills.find("release").unwrap().external);
}

// ---- memory --------------------------------------------------------------------------------------

#[test]
fn two_changes_of_the_same_memory_entry_both_go_in() {
    for first in [0, 1] {
        let f = fixture();
        f.remember("Builds with make on Linux");
        let items = [
            f.stage_memory(json!({"action": "patch", "old_text": "make", "content": "ninja"})),
            f.stage_memory(json!({"action": "patch", "old_text": "Linux", "content": "Windows"})),
        ];
        let (one, two) = (&items[first], &items[1 - first]);
        f.apply(one, Seen::Exact(&one.diff)).unwrap();
        let now = f.fresh(two);
        assert_eq!(now.fit, Fit::Updated);
        assert!(now.diff.contains("+ Builds with ninja on Windows"), "{}", now.diff);
        assert_eq!(f.apply(two, Seen::Exact(&two.diff)), Err(NotApplied::NotSeen));
        f.apply(two, Seen::Exact(&now.diff)).unwrap();
        assert_eq!(f.memory.entries(Target::Memory), ["Builds with ninja on Windows"]);
    }
}

#[test]
fn a_removal_or_an_overlapping_change_of_a_changed_entry_is_a_conflict() {
    let f = fixture();
    f.remember("Builds with make on Linux");
    f.remember("Likes tea");
    let changed = f.stage_memory(json!({"action": "patch", "old_text": "make", "content": "ninja"}));
    let overlaps = f.stage_memory(json!({"action": "patch", "old_text": "with make", "content": "with cargo"}));
    let removal = f.stage_memory(json!({"action": "remove", "old_text": "Builds with make"}));
    let (demoted, _) = f
        .staging
        .stage_demotion(Target::Memory, "Builds with make on Linux", &meta())
        .unwrap();
    f.apply(&changed, Seen::Exact(&changed.diff)).unwrap();
    for item in [&overlaps, &removal, &demoted] {
        let now = f.fresh(item);
        assert!(why(&now).contains("changed since it was staged"), "{}", why(&now));
        assert!(matches!(f.apply(item, Seen::Exact(&now.diff)), Err(NotApplied::Conflict(_))));
    }
    assert_eq!(f.memory.entries(Target::Memory), ["Builds with ninja on Linux", "Likes tea"]);
}

#[test]
fn an_entry_the_user_reworded_is_found_by_the_words_around_the_change() {
    let f = fixture();
    f.remember("Deploys from the Athens office on Fridays");
    let item = f.stage_memory(json!({"action": "patch", "old_text": "Athens", "content": "Patras"}));
    f.memory.edit_entry(
        Target::Memory,
        "Deploys from the Athens office on Fridays",
        Some("Deploys from the Athens office on Mondays"),
    );
    let now = f.fresh(&item);
    assert_eq!(now.fit, Fit::Updated);
    assert!(now.diff.contains("+ Deploys from the Patras office on Mondays"), "{}", now.diff);
    // Another entry that happens to hold the word is not where the change belongs.
    f.memory
        .edit_entry(Target::Memory, "Deploys from the Athens office on Mondays", None);
    f.remember("Grew up near Athens, in Marathon");
    assert!(matches!(f.fresh(&item).fit, Fit::Conflict { gone: false, .. }));
    f.memory
        .edit_entry(Target::Memory, "Grew up near Athens, in Marathon", None);
    assert!(matches!(f.fresh(&item).fit, Fit::Conflict { gone: true, .. }));
}

#[test]
fn a_change_of_a_whole_entry_goes_to_no_other_entry() {
    let f = fixture();
    f.remember("Likes tea");
    f.remember("Likes tea ceremonies in Kyoto");
    let item = f.stage_memory(json!({"action": "patch", "old_text": "Likes tea", "content": "Prefers coffee"}));
    f.memory.edit_entry(Target::Memory, "Likes tea", None);
    assert!(matches!(f.fresh(&item).fit, Fit::Conflict { gone: false, .. }), "{:?}", f.fresh(&item));
}

#[test]
fn a_write_of_the_memory_approval_queue_follows_its_entry_too() {
    let f = fixture();
    f.remember("Builds with make on Linux");
    let queue = |old: &str, new: &str| {
        let call = json!({"target": "memory", "operations": [{"action": "patch", "old_text": old, "content": new}]});
        let held = f.memory.unattended_tool(&call, &mut TurnFailures::default());
        assert_eq!(held["staged"], true, "{held}");
        let id = held["pending_id"].as_str().unwrap().to_string();
        f.memory.pending().into_iter().find(|w| w.id == id).unwrap()
    };
    let (one, two) = (queue("make", "ninja"), queue("Linux", "Windows"));
    let diff = |w: &athena_memory::PendingWrite| {
        let ops = refresh_memory(&f.memory, w.target, &w.operations, &w.extras).unwrap();
        memory_diff(w.target, &ops, &w.extras)
    };
    let (shown_one, shown_two) = (diff(&one), diff(&two));
    apply_queued_memory(&f.memory, &one, Seen::Exact(&shown_one)).unwrap();
    let old = apply_queued_memory(&f.memory, &two, Seen::Exact(&shown_two));
    assert_eq!(old, Err(NotApplied::NotSeen));
    apply_queued_memory(&f.memory, &two, Seen::Exact(&diff(&two))).unwrap();
    assert_eq!(f.memory.entries(Target::Memory), ["Builds with ninja on Windows"]);
    assert!(f.memory.pending().is_empty());
}
