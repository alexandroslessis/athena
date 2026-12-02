//! What kind of file a changed file is, for the details card's "Changes" tooltip (CP8.2.5): code,
//! tests, mocks, generated files and docs, with the lines added and removed in each. No GPUI here.
//!
//! The rule sorts a file **by its path alone**, by common naming conventions: lockfiles and build
//! output are generated, mocks, fixtures and snapshots are kept apart from the tests themselves,
//! prose (Markdown, plain text) is docs, and everything else is code. The order of the checks
//! matters (generated, then mocks, then tests, then docs, else code), as in t3code.
//!
//! t3code: `packages/shared/src/changedFileKind.ts` (`classifyChangedFile`, `summarizeChangedFiles`;
//! MIT, © T3 Tools Inc.) and `apps/web/src/components/pullRequest/ChangeBreakdownGrid.tsx` (which
//! kinds the tooltip lists: the ones with changes, in this order). The file names and directory
//! names below are the same lists, written as plain comparisons instead of t3code's regular
//! expressions, with the same cases (the tests name each rule). Reference:
//! `details-changes-hover.png`.

/// A changed file's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Code,
    Tests,
    Mocks,
    Generated,
    Docs,
}

impl Kind {
    /// The kinds in the order the tooltip lists them.
    pub const ALL: [Kind; 5] = [Kind::Code, Kind::Tests, Kind::Mocks, Kind::Generated, Kind::Docs];

    /// The row's label.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Code => "Code",
            Kind::Tests => "Tests",
            Kind::Mocks => "Mocks",
            Kind::Generated => "Generated",
            Kind::Docs => "Docs",
        }
    }

    fn index(self) -> usize {
        match self {
            Kind::Code => 0,
            Kind::Tests => 1,
            Kind::Mocks => 2,
            Kind::Generated => 3,
            Kind::Docs => 4,
        }
    }
}

const GENERATED_FILES: &[&str] = &[
    "bun.lock",
    "bun.lockb",
    "cargo.lock",
    "composer.lock",
    "deno.lock",
    "flake.lock",
    "gemfile.lock",
    "go.sum",
    "gradle.lockfile",
    "mix.lock",
    "npm-shrinkwrap.json",
    "package-lock.json",
    "packages.lock.json",
    "pipfile.lock",
    "pnpm-lock.yaml",
    "podfile.lock",
    "poetry.lock",
    "pubspec.lock",
    "uv.lock",
    "yarn.lock",
];
const GENERATED_DIRS: &[&str] = &["__generated__", "_generated", "generated"];
const MOCK_DIRS: &[&str] = &[
    "__fixtures__",
    "__mocks__",
    "__snapshots__",
    "fakes",
    "fixture",
    "fixtures",
    "mock",
    "mocks",
    "stubs",
    "testdata",
];
const TEST_DIRS: &[&str] = &[
    "__tests__",
    "__test__",
    "cypress",
    "e2e",
    "evals",
    "spec",
    "specs",
    "test",
    "tests",
];

/// `name` without its last extension, and that extension (`a.test.ts` is `a.test` and `ts`);
/// `None` without a dot or with the dot first (a dotfile has no extension).
fn split_ext(name: &str) -> Option<(&str, &str)> {
    let dot = name.rfind('.')?;
    (dot > 0).then(|| (&name[..dot], &name[dot + 1..]))
}

/// Whether `name` ends in `.<word>.<ext>` for a `word` of `words` (`a.mock.ts`).
fn dotted_word(name: &str, words: &[&str]) -> bool {
    split_ext(name)
        .and_then(|(stem, _)| split_ext(stem))
        .is_some_and(|(_, word)| words.contains(&word))
}

fn is_generated_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    GENERATED_FILES.contains(&lower.as_str())
        || name.contains(".generated.")
        || name.contains(".gen.")
        || name.ends_with(".g.dart")
        || name.ends_with(".pb.go")
        || name.ends_with(".pb.cc")
        || name.ends_with(".pb.h")
        || name.ends_with("_pb2.py")
        || name.ends_with("_pb2_grpc.py")
        || name.ends_with(".min.js")
        || name.ends_with(".min.css")
        || name.ends_with(".js.map")
        || name.ends_with(".css.map")
}

/// `mock-data.ts`, `fixtures.py`, `stub_user.rb`: starts with the word, then a separator, an
/// upper-case letter, a dot or the end.
fn starts_with_mock_word(name: &str) -> bool {
    ["mocks", "mock", "fixtures", "fixture", "stubs", "stub", "fakes", "fake"]
        .iter()
        .any(|word| {
            name.strip_prefix(word).is_some_and(|rest| match rest.chars().next() {
                None => true,
                Some(c) => matches!(c, '-' | '_' | '.') || c.is_ascii_uppercase(),
            })
        })
}

fn is_mock_name(name: &str) -> bool {
    name.ends_with(".snap")
        || dotted_word(
            name,
            &[
                "mock", "mocks", "fixture", "fixtures", "stub", "stubs", "fake", "fakes",
            ],
        )
        || starts_with_mock_word(name)
}

fn is_test_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    // `a.test.ts`, `a.spec.js`, `a.e2e.ts`, `a.eval.ts`, `a.stories.tsx`
    dotted_word(&lower, &["test", "spec", "e2e", "eval", "stories"])
        // `a_test.go`, `a_spec.rb`
        || split_ext(&lower).is_some_and(|(stem, _)| stem.ends_with("_test") || stem.ends_with("_spec"))
        // `test_a.py`, `conftest.py`
        || (lower.starts_with("test_") && lower.len() > "test_.py".len() && lower.ends_with(".py"))
        || lower == "conftest.py"
        // `vitest.setup.ts`, `jest.setup.js`
        || ["vitest.setup.", "jest.setup."].iter().any(|p| {
            lower.strip_prefix(p).is_some_and(|ext| !ext.is_empty() && !ext.contains('.'))
        })
        // Case-sensitive: `FooTest.java` is a test class, `Latest.java` is not.
        || split_ext(name).is_some_and(|(stem, ext)| {
            ["java", "kt", "kts", "scala", "groovy", "cs", "php", "swift", "m"].contains(&ext)
                && ["Test", "Tests", "Spec"].iter().any(|s| stem.ends_with(s))
        })
}

fn is_docs_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let docs = ["md", "mdx", "markdown", "rst", "adoc", "txt"]
        .iter()
        .any(|ext| lower.ends_with(&format!(".{ext}")));
    if !docs {
        return false;
    }
    // Plain-text files tools read as config or input, not prose.
    let stem = lower.strip_suffix(".txt");
    !stem.is_some_and(|stem| {
        stem.starts_with("requirements")
            || stem.starts_with("constraints")
            || ["cmakelists", "robots", "llms"].contains(&stem)
    })
}

/// The kind of the changed file at `path` (either slash).
pub fn classify(path: &str) -> Kind {
    let normal = path.replace('\\', "/");
    let mut segments: Vec<&str> = normal.split('/').collect();
    let name = segments.pop().unwrap_or("");
    let dirs: Vec<String> = segments.iter().map(|s| s.to_ascii_lowercase()).collect();
    let in_dir = |set: &[&str]| dirs.iter().any(|d| set.contains(&d.as_str()));
    if is_generated_name(name) || in_dir(GENERATED_DIRS) {
        Kind::Generated
    } else if is_mock_name(name) || in_dir(MOCK_DIRS) {
        Kind::Mocks
    } else if is_test_name(name) || in_dir(TEST_DIRS) {
        Kind::Tests
    } else if is_docs_name(name) {
        Kind::Docs
    } else {
        Kind::Code
    }
}

/// Lines added and removed, per kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Breakdown {
    lines: [(u64, u64); 5],
}

impl Breakdown {
    /// The kinds of `files` (`path`, added, removed), summed.
    pub fn of<'a>(files: impl IntoIterator<Item = (&'a str, u64, u64)>) -> Self {
        let mut out = Self::default();
        for (path, added, removed) in files {
            let slot = &mut out.lines[classify(path).index()];
            slot.0 += added;
            slot.1 += removed;
        }
        out
    }

    /// `(added, removed)` of `kind`.
    pub fn get(&self, kind: Kind) -> (u64, u64) {
        self.lines[kind.index()]
    }

    /// The kinds that have changes, in the tooltip's order, with their lines.
    pub fn rows(&self) -> Vec<(Kind, u64, u64)> {
        Kind::ALL
            .iter()
            .map(|&kind| {
                let (added, removed) = self.get(kind);
                (kind, added, removed)
            })
            .filter(|&(_, added, removed)| added > 0 || removed > 0)
            .collect()
    }

    /// Both sums over every kind.
    pub fn total(&self) -> (u64, u64) {
        self.lines
            .iter()
            .fold((0, 0), |(a, r), &(added, removed)| (a + added, r + removed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lockfiles_and_build_output_are_generated() {
        for path in [
            "Cargo.lock",
            "web/pnpm-lock.yaml",
            "go.sum",
            "src/api.generated.ts",
            "src/__generated__/types.ts",
            "assets/app.min.js",
            "dist/app.js.map",
            "proto/user.pb.go",
            "proto/user_pb2.py",
            "lib/model.g.dart",
        ] {
            assert_eq!(classify(path), Kind::Generated, "{path}");
        }
    }

    #[test]
    fn mocks_fixtures_and_snapshots_are_not_tests() {
        for path in [
            "src/__snapshots__/view.snap",
            "a/b.snap",
            "src/user.mock.ts",
            "test/fixtures/user.json",
            "mocks/server.ts",
            "src/fixtures.py",
            "src/mock-data.ts",
            "src/mockUser.ts",
            "src/testdata/a.txt",
        ] {
            assert_eq!(classify(path), Kind::Mocks, "{path}");
        }
        // The word must stand alone at the start of the name.
        assert_eq!(classify("src/mockingbird.ts"), Kind::Code);
        assert_eq!(classify("src/faker.ts"), Kind::Code);
    }

    #[test]
    fn tests_by_name_and_by_folder() {
        for path in [
            "src/a.test.ts",
            "src/a.spec.js",
            "src/a.e2e.ts",
            "src/a.stories.tsx",
            "pkg/a_test.go",
            "spec/a_spec.rb",
            "tests/test_a.py",
            "conftest.py",
            "vitest.setup.ts",
            "src/FooTest.java",
            "src/tests/helper.rs",
            "crates/x/tests/turns.rs",
            "cypress/support/commands.ts",
        ] {
            assert_eq!(classify(path), Kind::Tests, "{path}");
        }
        // `Latest.java` is not a test class; a plain file next to tests is code.
        assert_eq!(classify("src/Latest.java"), Kind::Code);
        assert_eq!(classify("src/testing.rs"), Kind::Code);
    }

    #[test]
    fn prose_is_docs_but_tool_input_is_not() {
        for path in ["README.md", "docs/a.mdx", "notes.txt", "docs/guide.rst", "a.ADOC"] {
            assert_eq!(classify(path), Kind::Docs, "{path}");
        }
        for path in ["requirements.txt", "requirements-dev.txt", "CMakeLists.txt", "robots.txt"] {
            assert_eq!(classify(path), Kind::Code, "{path}");
        }
    }

    #[test]
    fn everything_else_is_code_and_either_slash_works() {
        assert_eq!(classify("crates/native/src/main.rs"), Kind::Code);
        assert_eq!(classify(r"crates\native\src\main.rs"), Kind::Code);
        assert_eq!(classify(r"crates\core\tests\a.rs"), Kind::Tests);
        assert_eq!(classify("Makefile"), Kind::Code);
        assert_eq!(classify(".gitignore"), Kind::Code);
        // The order of the checks: a snapshot in a tests folder is a mock; a lockfile in one is
        // generated.
        assert_eq!(classify("tests/__snapshots__/a.snap"), Kind::Mocks);
        assert_eq!(classify("tests/Cargo.lock"), Kind::Generated);
    }

    #[test]
    fn a_breakdown_sums_per_kind_and_lists_only_the_kinds_with_changes() {
        let b = Breakdown::of([
            ("src/a.rs", 100, 10),
            ("src/b.rs", 50, 0),
            ("tests/a.rs", 20, 5),
            ("Cargo.lock", 7, 7),
            ("src/a.test.ts", 0, 0),
        ]);
        assert_eq!(b.get(Kind::Code), (150, 10));
        assert_eq!(b.get(Kind::Tests), (20, 5));
        assert_eq!(b.get(Kind::Docs), (0, 0));
        assert_eq!(
            b.rows(),
            vec![(Kind::Code, 150, 10), (Kind::Tests, 20, 5), (Kind::Generated, 7, 7)]
        );
        assert_eq!(b.total(), (177, 22));
        assert!(Breakdown::default().rows().is_empty());
    }
}
