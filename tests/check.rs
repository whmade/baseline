mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::DefinitionDir;

#[test]
fn archived_repos_are_skipped() {
    let definition = DefinitionDir::new();
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("live"))
        .with_repo(FakeRepo::new("old").archived());

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(out.contains("## whmade/live\n"), "{out}");
    assert!(!out.contains("old"), "{out}");
}
