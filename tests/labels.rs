#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::DefinitionDir;

/// The label the news fragment check accepts instead of a fragment.
const NO_NEWS_FRAGMENT: &str = "no-news-fragment-needed";

#[test]
fn the_bundle_pr_of_a_new_repo_needs_no_news_fragment() {
    let definition = DefinitionDir::new().file("layers/base/synced/LICENSE", "Apache License\n");
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("empty"));

    let out = definition.check(&mut org, &[]);

    let [bundle] = org.pull_requests("empty")[..] else {
        panic!("{out}")
    };
    assert_eq!(bundle.labels, [NO_NEWS_FRAGMENT], "{out}");
}

#[test]
fn every_pr_of_an_adopted_repo_needs_no_news_fragment_stacked_or_not() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file("layers/base/synced/changelogging.toml", "config\n")
        .file("layers/base/synced/news.yml", "check\n")
        .file(
            "layers/base/groups.yml",
            "- files: [changelogging.toml, news.yml]\n",
        );
    let mut org = FakeOrg::new("whmade").with_repo(
        FakeRepo::new("adopted")
            .with_file(".github/baseline.yml", "release: v1.0.0\nlayers: [base]\n"),
    );

    let out = definition.check(&mut org, &[]);

    let [license, config, check] = org.pull_requests("adopted")[..] else {
        panic!("{out}")
    };
    assert_eq!(org.stacks("adopted"), [[config.number, check.number]]);
    for pr in [license, config, check] {
        assert_eq!(pr.labels, [NO_NEWS_FRAGMENT], "{}", pr.title);
    }
}

#[test]
fn a_pr_left_unlabeled_fails_the_run_naming_it() {
    let definition = DefinitionDir::new().file("layers/base/synced/LICENSE", "Apache License\n");
    let empty = FakeRepo::new("empty").failing_labels("422 Validation Failed");
    let mut org = FakeOrg::new("whmade").with_repo(empty);

    let error = definition.check_error(&mut org, &[]);

    assert_eq!(
        error,
        "checking whmade/empty: opened #1, but labeling failed; \
         add `no-news-fragment-needed` by hand: 422 Validation Failed"
    );
    assert_eq!(org.pull_requests("empty").len(), 1);
}
