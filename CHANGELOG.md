# Changelog

<!-- changelogging: start -->

## 1.2.0 (2026-12-14)

### Features

- Added `additions` to `.github/baseline.yml`: what a repo adds to
  `.github/dependabot.yml` and `.github/ISSUE_TEMPLATE/bug_report.md`, which stay
  in sync otherwise. An exception for the whole file is no longer needed for that.
  The check's PRs for these files say how to add to them.

- Added `archive` to `.github/baseline.yml`: the name of a release's archives,
  for example with the version in it, and files to pack next to the binary.

- Added `cargo-flags` to `.github/baseline.yml`: the flags a repo adds to
  `cargo fmt`, `cargo clippy` and `cargo test` in the Rust checks, none by default.
  On Windows, clippy and the tests now run in bash instead of PowerShell in every
  repo, so they find the tools of Git Bash first in `PATH`.

- Added `release-notes` to `.github/baseline.yml`: a template for the notes of a
  release, with placeholders for the version and its changelog section.

- Added a section to the check's PRs that lists the required checks they rename,
  with the rulesets that require them and the commands to run, or changes to make
  by hand, right before merging: GitHub blocks the merge until no ruleset requires
  the old names. PRs that are already open get it, too, and lose it once it no
  longer applies.

## 1.1.0 (2026-12-14)

### Features

- Added two comments to the issue that requested a release of baseline: a link to
  the release run once the version's PR is merged, and a link to the draft, to
  verify and publish, once the run has drafted it.

### Bug Fixes

- The CI of the PR that ports a release of baseline into `main` now starts without
  an approval. In other repos it still needs one, as only baseline has the App's
  key.

## 1.0.0 (2026-12-14)

### Security

- The check and the merger no longer show the names, PRs and drift of
  private repos in the public logs and job summaries of their workflows.
  Their new option `--hide-private` leaves only counts and statuses.

### Features

- Added the closing of obsolete drift PRs: once the baseline no longer has the
  file a PR is about, the check closes it with a comment, unless someone else
  committed to it.

- The label sync now deletes every label that neither `.github/labels.yml` nor
  the new, optional `.github/repo-labels.yml` names, which takes it off all
  issues and PRs for good. A repo with labels of its own has to name them in
  `.github/repo-labels.yml` before it takes this release.

- Added "Port Release": once a release is published, it opens the PR that ports
  the version into `main`, unless `main` has it already.

- Added replacing the branches of an earlier attempt to "Prepare Release", unless
  another open issue asked for it, so the new PR shows only the version's changes.
  Where the ruleset protects an outdated `X.Y-maintenance`, the run shows the
  command to delete it.

- Added `docs/agents/releases.md` to every repo, which says how to request its
  release in baseline.

- Added the status "In progress" to release issues: adding the label
  `start-release` sets it.

- Added a release form: open an issue with it in whmade/baseline and add the label
  `start-release` to prepare the release; the issue then links its PR and stays
  open until the published release is ported into `main`.

- Added updates to a new release of the baseline: when one is published,
  `baseline check` opens one PR per repo that raises `release` in its
  `.github/baseline.yml` together with its callers, and `baseline automerge`
  merges it once its checks pass. Dependabot no longer moves the callers' pins.

- Added Sentry reports to the CLI: with `SENTRY_DSN` set, failed runs,
  panics and PRs the merger failed to merge become Sentry events.

### Bug Fixes

- The body of the open bundle PR no longer lists files the baseline dropped, nor
  offers them as exceptions, unless someone edited it. The title and body of a PR
  for a renamed file also follow its drift.

- The check also closes the bundle PR of a new repo once nothing is left to
  change in it.

- A refresh of an open drift PR also undoes its changes to files the baseline
  dropped or retired since the check opened it.

- When the check creates a branch but fails to open its PR, the error names
  the branch, so you can delete it. For a stack, it names every branch it
  created.

- The title and body of an open drift PR follow when its drift changes kind,
  for example when the baseline retires a file the PR updates, unless someone
  edited them.

- Fixed `baseline check` offering repos files, settings and callers that the
  release they are on doesn't have. Each repo's `.github/baseline.yml` now names
  that release as `release`, and `baseline check` and `baseline automerge` go by
  its definition, given as `--releases`, which only a dry run can leave out.

- When a run fails while it refreshes a stack of drift PRs, the next run
  refreshes the PRs it left behind.

- A refresh of a stack of drift PRs no longer fails on a file that the baseline
  dropped again after a failed run.

- The check reports a ruleset whose required status checks differ from the
  baseline's in another parameter than their names, such as
  `do_not_enforce_on_create` or the app a check is pinned to.

- An open drift PR no longer keeps its change to a file that is no drift
  anymore, for example once the baseline takes over the repo's version. If
  nothing is left to change, the check closes the PR with a comment.

### Removals

- Removed the PR into `main` from "Prepare Release": "Port Release" opens it
  once the release is published.

- Removed zig from the Rust release: Linux targets build with `musl-tools`,
  which has no C++ compiler, and aarch64 Linux builds and runs its tests on an
  ARM runner.

## 0.1.0 (2026-12-13)

### Features

- Added `baseline automerge`: it merges Dependabot PRs whose required
  checks passed.

- Added `baseline check`: it compares every repo of whmade with the
  baseline and opens PRs and issues for the drift.

- Added "Prepare Release": it prepares a release of any Rust repo of
  whmade from baseline's Actions tab.

- Added reusable workflows for the news fragment check, the sticky PR
  comment, the label sync, the Rust checks and the Rust release.

- Added `targets` to `.github/baseline.yml`: the Rust targets a repo builds
  for, `x86_64-unknown-linux-musl` by default.
