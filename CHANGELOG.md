# Changelog

<!-- changelogging: start -->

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
