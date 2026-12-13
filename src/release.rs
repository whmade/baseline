//! The baseline releases and their definitions.

use std::path::PathBuf;

use anyhow::Context;

use crate::definition::Definition;
use crate::github::Repo;

/// The org's repo holding the reusable workflows; callers pin one of its
/// releases.
pub const BASELINE_REPO: &str = "baseline";

#[derive(Debug, clap::Args)]
pub struct Releases {
    /// Directory holding the baseline definition of each release in
    /// `<DIR>/<tag>`. Every repo but baseline is compared with that of the
    /// release it follows, a new one with that of the latest. Only a dry run
    /// works without it: it compares every repo with `--definition`, to show
    /// what a release of it would change.
    #[arg(
        long = "releases",
        value_name = "DIR",
        required_unless_present = "dry_run"
    )]
    dir: Option<PathBuf>,
}

impl Releases {
    /// Whether `tag` may be a release: without `--releases`, any may.
    pub fn may_have(&self, tag: &str) -> bool {
        self.dir.as_ref().is_none_or(|dir| dir.join(tag).is_dir())
    }

    /// The definition to compare `repo` with, which follows `release`.
    /// `None` for the checked out one.
    pub fn definition(
        &self,
        repo: &Repo,
        release: Option<&str>,
    ) -> anyhow::Result<Option<Definition>> {
        let (Some(dir), Some(release)) = (&self.dir, release) else {
            return Ok(None);
        };
        // Its own files change together with its checked out definition.
        if repo.name == BASELINE_REPO {
            return Ok(None);
        }
        let definition = Definition::load(&dir.join(release))
            .with_context(|| format!("loading the definition of the release {release}"))?;
        Ok(Some(definition))
    }
}

/// Splits a line calling a `baseline` workflow
/// (`uses: whmade/baseline/.github/workflows/<file>@<release>`) after the
/// `@` and returns the release too. `None` for any other line and for a call
/// of anything but a release, like `@main`.
pub fn split_pin(line: &str) -> Option<(&str, &str)> {
    const CALL: &str = "/baseline/.github/workflows/";
    let call = line.find(CALL)?;
    let pin = call + line[call..].find('@')? + 1;
    // YAML may quote the call.
    let end = |c: char| c.is_whitespace() || c == '"' || c == '\'';
    let release = line[pin..].split(end).next()?;
    version(release)?;
    Some((&line[..pin], release))
}

/// The numbers of a release tag like `v1.2.3`, `None` for anything else.
pub fn version(tag: &str) -> Option<[u64; 3]> {
    let numbers: Option<Vec<u64>> = tag
        .strip_prefix('v')?
        .split('.')
        .map(|number| {
            let digits = number.bytes().all(|byte| byte.is_ascii_digit());
            number.parse().ok().filter(|_| digits)
        })
        .collect();
    numbers?.try_into().ok()
}
