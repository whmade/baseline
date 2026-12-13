#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{run_check, summary_row};

/// The tracked text files of this repo, as the fake `whmade/baseline`, with
/// the LF line endings git stores and GitHub serves.
fn this_repo(root: &Path) -> FakeRepo {
    let output = Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(root)
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git ls-files fails");
    let paths = String::from_utf8(output.stdout).expect("utf-8 paths");
    paths
        .split_terminator('\0')
        .filter_map(|path| Some((path, fs::read_to_string(root.join(path)).ok()?)))
        .fold(FakeRepo::new("baseline"), |repo, (path, content)| {
            repo.with_file(path, &content.replace("\r\n", "\n"))
        })
}

#[test]
fn baseline_has_no_file_drift_against_its_own_baseline() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut org = FakeOrg::new("whmade")
        .with_release("baseline", "v1.0.0")
        .with_repo(this_repo(root));

    let (result, out) = run_check(root, &mut org, &["--dry-run", "--repo", "baseline"]);

    result.expect("check succeeds");
    let file_drift = out
        .lines()
        .filter(|line| line.starts_with("Would") && line.contains("file:"));
    assert_eq!(file_drift.count(), 0, "{out}");
    let row = summary_row(&out, "baseline").expect("a summary row");
    assert_eq!(row.layers, "base, rust", "{out}");
    assert_eq!(
        row.ignored_by_exception, 6,
        "every exception ignores drift\n{out}"
    );
    assert_eq!(row.warnings, 0, "{out}");
}
