<p align="center">
  <img src="assets/app-logo.svg" width="100" alt="baseline icon">
</p>
<h1 align="center">baseline</h1>
<p align="center">
  The whmade org standard: files, settings and shared workflows, kept in place by a drift check.
</p>
<p align="center">
  <b>This repo</b><br>
  <a href="https://github.com/whmade/baseline/actions/workflows/post-submit.yml"><img src="https://github.com/whmade/baseline/actions/workflows/post-submit.yml/badge.svg" alt="Post-Submit CI"></a>
</p>
<p align="center">
  <b>Workflows for the org</b><br>
  <a href="https://github.com/whmade/baseline/actions/workflows/check.yml"><img src="https://github.com/whmade/baseline/actions/workflows/check.yml/badge.svg" alt="Drift Check"></a>
  <a href="https://github.com/whmade/baseline/actions/workflows/automerge.yml"><img src="https://github.com/whmade/baseline/actions/workflows/automerge.yml/badge.svg" alt="Dependabot Automerger"></a>
</p>

This repo holds:

- the baseline definition in `layers/<layer>/`: the `base` layer for every repo and the
  `rust` layer for Rust repos (synced files, starter files, callers, retired files,
  `settings.yml`, `ruleset.json`);
- the reusable workflows, `.github/workflows/reusable-<name>.yml`, which every repo calls
  through the callers the check syncs, pinned to a release of this repo;
- the `baseline` CLI with two subcommands: `check` compares every repo of whmade with the
  baseline and opens PRs and issues for the drift, `automerge` merges Dependabot PRs and
  updates to a release of the baseline whose required checks passed;
- the workflows that run both on a schedule, as a GitHub App;
- `prepare-release.yml`, which prepares a release of any Rust repo as the same App, and
  `release-on-issue.yml`, which runs it when an issue of the release form gets the label
  `start-release`;
- `release-progress.yml`, which comments on that issue how a release of this repo goes on.

`docs/spec.md` is the full specification.

## Setup

### The GitHub App

Create the App in whmade's settings (Settings, Developer settings, GitHub Apps, New GitHub
App), owned by whmade:

- no webhook (untick "Active"), no callback URL;
- repository permissions: Administration read, Contents write, Pull requests write, Issues
  write, Workflows write, Checks read, Commit statuses read, Metadata read;
- installable only on this account.

Install it on whmade with "All repositories", which also covers repos created later.

Generate a private key on the App's page and note its **Client ID** (not the App ID).

### The variable and the secrets

They live in whmade/baseline only, nowhere else:

```sh
gh variable set BASELINE_APP_CLIENT_ID --repo whmade/baseline --body <client-id>
gh secret set BASELINE_APP_PRIVATE_KEY --repo whmade/baseline < <app>.private-key.pem
gh secret set SENTRY_DSN --repo whmade/baseline  # optional, asks for the value
```

The workflows mint a short-lived installation token from the first two on every run
(`actions/create-github-app-token`). Delete the key file afterwards.

`SENTRY_DSN` is the DSN of a Sentry project. With it, the CLI sends Sentry an event for an
error that ends the check or the merger, a panic and each PR the merger failed to merge.
Without it nothing is sent. A workflow step that fails before the CLI starts, such as the
build or minting the token, isn't reported. The workflows set the Sentry environment
`github-actions`; a local run with `SENTRY_DSN` set reports as `production` unless you set
`SENTRY_ENVIRONMENT`.

### This repo's settings

whmade/baseline must be public: public repos can only call reusable workflows that live in
public repos, and the org has no private Actions minutes left.

Its settings and ruleset are the ones the check prescribes for every repo:
`layers/base/settings.yml` and `layers/base/ruleset.json`. The check reports each one that
differs in an issue in this repo, with where to change it in the UI and a `gh api` command
that sets it; apply those rather than copying values from here.

## Usage

### Locally

Run from the repo root (the definition is read from `--definition`, default `.`). Locally
the CLI uses your `gh` login; a non-empty `GH_TOKEN` wins over it.

```sh
gh auth login
cargo run --release -- check --dry-run                 # every repo, writes nothing
cargo run --release -- check --dry-run --repo cssh-rs  # one repo
cargo run --release -- automerge --dry-run             # what the merger would merge
```

A dry run prints the drift, the PRs and issues it would open and the run summary; the
CLI refuses every write in a dry run. The check above compares every repo with the
definition you have checked out, so it shows what releasing that would change.

With `--releases` the CLI goes by the release each repo follows, as the scheduled runs do
(see [What a release of baseline changes in the other
repos](#what-a-release-of-baseline-changes-in-the-other-repos)). Without `--dry-run`, to
write, it is required:

```sh
git fetch --tags
.github/export-releases.sh target/releases
cargo run --release -- check --releases target/releases
```

Runs that open PRs need the `workflow` scope, since most PRs change `.github/workflows/`:

```sh
gh auth refresh -s workflow
```

Until whmade/baseline has its first release, `check` stops with "the org's repo baseline
has no release for the callers to pin" (see [Release](#release)). Until then, dry-run it
against a copy of the definition without the `caller/` directories and without the file
group in `layers/base/groups.yml` that names them:

```sh
cargo run --release -- --definition <copy> check --dry-run
```

### Schedules

| Workflow | Runs | Does |
| --- | --- | --- |
| Drift Check (`check.yml`) | weekly, Saturday 06:17 UTC | `baseline check`, plus the 60-day reminder |
| | when a release of baseline is published | `baseline check --updates-only`, plus the 60-day reminder |
| Dependabot Automerger (`automerge.yml`) | weekly, Saturday 05:41 UTC | `baseline automerge` |

The merger runs the morning after Dependabot opens its weekly updates (Friday 18:00 Berlin
time), so their checks have finished; a PR that isn't ready yet waits for the next week.

Both build the CLI from the commit they run on and pass it the definition of every release
as `--releases`. They authenticate as the App, write the CLI's output to the log and the job
summary, and fail when the CLI fails (drift alone never fails the check). Runs of one
workflow never overlap.

The log and the job summary are public, so the workflows run the CLI with `--hide-private`:
a private repo shows only as a "private repo" row in the run summary, with its counts or a
PR's status. An error on one names it only to Sentry. For the details, dry-run the CLI
locally without the flag.

Trigger either by hand from the Actions tab or with `gh`:

```sh
gh workflow run check.yml --repo whmade/baseline                # every repo
gh workflow run check.yml --repo whmade/baseline -f repo=cssh-rs  # one repo
gh workflow run automerge.yml --repo whmade/baseline
```

### The 60-day reminder

GitHub disables the scheduled workflows of a public repo after 60 days without a commit;
workflow runs don't count. Once the default branch's last commit is 45 days old, the
check's workflow opens one issue here (unless it is open already), "Merge a commit before
GitHub disables the check and the merger". Merge any PR (a Dependabot update will do)
before the date it names. If the schedules were disabled already, merge a PR and re-enable
both:

```sh
gh workflow enable check.yml --repo whmade/baseline
gh workflow enable automerge.yml --repo whmade/baseline
```

## Release

Every repo with the rust layer's release caller, this one included, releases the same way,
without local tooling. Preparing a release runs in this repo for all of them, private ones
included, so that the App's key stays here. These are the steps; the spec has the reasons,
under [Releases of Rust repos](docs/spec.md#releases-of-rust-repos).

1. **Prepare.** Open an issue in whmade/baseline with the
   [release form](https://github.com/whmade/baseline/issues/new?template=release.yml): the repo
   to release, the branch and the release type, `main` for a minor or major version,
   `X.Y-maintenance` for a patch.

   The issue starts nothing until it has the label `start-release`, as a comment on it says:
   adding it, also while opening the issue, moves the issue to "In progress" and prepares the
   release. The issue then gets a link to the PR, or to the run that failed. The workflow removes
   the label either way; to try again, add it again. The issue stays open until the port is merged
   (step 4).
   Only open release issues of the maintainer (`whme`) count: the workflow ignores the label on
   anyone else's. Whoever adds it needs write access to whmade/baseline. The issue is public.

   The form offers only the repos listed in `.github/ISSUE_TEMPLATE/release.yml`, for now just
   baseline. Add a repo there by hand before releasing it with the form.

   Without an issue, run "Prepare Release" in the Actions tab of whmade/baseline, or with `gh`:

   ```sh
   gh workflow run prepare-release.yml --repo whmade/baseline \
     -f repo=<repo> -f branch=main -f release-type=minor
   gh workflow run prepare-release.yml --repo whmade/baseline \
     -f repo=<repo> -f branch=0.1-maintenance -f release-type=patch
   ```

   It opens the PR "Version X.Y.Z" into `X.Y-maintenance` in that repo, and creates that branch
   from `main` if it is missing. A repo without any `vX.Y.Z` tag or release, drafts included,
   releases the version in its `Cargo.toml` as is. The run's log is public, also for a
   private repo.
2. **Merge the PR.** It sets the version and turns the news fragments into the version's
   `CHANGELOG.md` section. Merging it starts the release. For a release of baseline, the issue
   gets a link to the run, and one to the draft once the run is done. For any other repo, look at
   its Actions tab.
3. **Publish the draft.** `release.yml` builds the repo's targets and drafts the release `vX.Y.Z`
   with an archive and its `.sha256` per target, and its [release notes](#release-notes). Review it
   on the Releases page and publish it. For a patch of an older minor version, untick "Set as
   the latest release"; in baseline the check would otherwise give new repos that patch.
4. **Merge the port.** Publishing starts `port-release.yml`, which opens a second PR "Version
   X.Y.Z", from the maintenance branch's release into `main`: it raises the version if it is
   lower, deletes the used-up news fragments and adds the changelog section. If its CI waits for an
   approval, as in every repo but baseline, select "Approve workflows to run" on it. Merge it
   before preparing the next release from `main`. It carries no fixes: a fix made on a maintenance
   branch needs its own PR into `main`.
   Merging it also closes the issue the version was prepared from. Close any other release issue,
   such as one you gave up on, by hand.

   A release whose tag has no `port-release.yml` yet, like a patch of an older maintenance
   branch, starts no port. Start it by hand:

   ```sh
   gh workflow run port-release.yml --repo whmade/<repo> -f tag=vX.Y.Z
   ```

Publishing creates the tag `vX.Y.Z`. Never push such a tag by hand: it starts no release, but
"Prepare Release" takes the version as released.

To prepare a version again while its PR isn't merged, add the label again, or close the issue and
open a new one. "Prepare Release" then deletes `release-X.Y.Z`, which closes the old PR, and opens
a new one. For a minor or major version it also recreates an `X.Y-maintenance` that is behind
`main`, which closes any other open PR into it. In a public repo the ruleset lets only the
maintainer delete that branch, so the run stops and shows the command for it; run it, then add the
label again.

A PR that changes `release.yml` or `.github/baseline.yml`, or a manual run of `release.yml`,
builds without releasing.

### Targets

A Rust repo builds for `x86_64-unknown-linux-musl` unless its `.github/baseline.yml` lists other
targets. The release builds an archive for each, and the Rust checks run clippy and the tests on
their runners (Ubuntu on x86_64 or ARM, macOS, Windows):

```yaml
release: v0.1.0
layers: [base, rust]
targets:
  - x86_64-unknown-linux-musl
  - aarch64-unknown-linux-musl
  - x86_64-apple-darwin
  - aarch64-apple-darwin
  - x86_64-pc-windows-msvc
  - aarch64-pc-windows-msvc
```

These six are the ones the workflows support.

### Cargo flags

The Rust checks run the same `cargo fmt`, `cargo clippy` and `cargo test` in every repo. A repo
adds flags to any of the three in its `.github/baseline.yml`:

```yaml
cargo-flags:
  fmt: [--, --config, max_width=120]
  clippy: [--all-features]
  test: [--all-features]
```

Each item is one argument, also with spaces in it. The flags go after the command's own. Flags for
rustfmt or the test binary instead of cargo need a `--` before them, as above. `clippy` takes flags
for cargo only: `-- -D warnings` follows them.

### Archives

An archive is named `<binary>-<target>` and holds only the binary, unless `.github/baseline.yml`
sets another name or adds files:

```yaml
archive:
  name: git-foo-v{{VERSION}}-{{TARGET}}  # without .zip or .tar.gz
  files: [README.md, docs/guide.md]
```

`{{VERSION}}` is the version in `Cargo.toml`. The name must have `{{TARGET}}`, and besides these
two only letters, digits, `.`, `_` and `-`. The files are paths from the repo root and lie next to
the binary in the archive, without their directories. Missing files and equal names fail the build.

### Release notes

The notes of a release are the version's `CHANGELOG.md` section, unless `.github/baseline.yml` names
a template for them by its path from the repo root:

```yaml
release-notes: templates/release_template.md
```

In the template, `{{VERSION}}` stands for the version without the `v` and `{{CHANGELOG}}` for that
section. A PR that changes `.github/baseline.yml` fails if the template doesn't exist, but none
fills it in. If a later PR moves or deletes the template, only the next release fails.

### Verify an archive

To verify a downloaded archive (only public repos have the attestation):

```sh
sha256sum -c <archive>.sha256
gh attestation verify <archive> --repo whmade/<repo> --signer-repo whmade/baseline
```

### What a release of baseline changes in the other repos

Each repo follows the release that `release` names in its `.github/baseline.yml`. Its callers
pin that release; the check renders the pins, and a caller calling any other release is drift.
A new release reaches a repo in this order:

1. Publishing it starts the Drift Check, which opens the PR "Update baseline to vX.Y.Z" in each
   adopted repo on an older release. The PR raises `release` and moves the callers along: one
   that is as its release has it becomes the new release's, one the repo changed only gets the
   new pin. This run does nothing else: drift and new repos wait for the next Saturday or a run
   by hand.
2. The merger merges the PR on the next Saturday, if its checks pass. To have it sooner, merge it
   by hand or run the merger.
3. The check then compares the repo with the new release and opens PRs and issues for the rest,
   such as synced files, settings and new callers. On Saturdays it runs right after the merger.
   Those are yours to merge or to diverge from.

Until step 2, a repo is offered nothing of the new release besides that PR. To stay on a release,
close the PR and add the exception it shows to the repo's `.github/baseline.yml`, such as
`release:v1.1.0`: without one, the next check opens the PR again. The release after that is
offered as usual. It also replaces a PR that is still open, unless someone else committed to it.
To take back a broken release, make the one before it the latest again: the merger merges no
update to any other. A new repo starts with the latest release. This repo is compared with its
own checked out definition.

The release callers grant `contents: write`, `id-token: write` and `attestations: write` from
`v0.1.0` on. If a repo has its own `release.yml` that calls the reusable workflow, it must grant
them too, and whatever a later release's workflow needs besides: GitHub refuses to start the
workflow otherwise (the spec says why, under [Callers and
versions](docs/spec.md#callers-and-versions)). Call baseline's workflows only through the synced
callers: the check moves no other file's pins.

## Labels

Every repo has the labels of the synced `.github/labels.yml`. A repo keeps labels of its own in
`.github/repo-labels.yml`, which has the same format and which the check never compares. When
either file changes on `main`, the label sync creates and updates their labels and **deletes
every other label**. That also takes it off every issue and PR for good.

- Name a label with its exact spelling, case included: if the file has `bug`, the sync deletes
  `Bug`, and the run can still pass.
- Name it in one of the files only, and give it a color, or the sync fails without changing a label.
- Don't re-run an old sync: it reads both files as they were then, and deletes the labels added
  since.
- The label sync of baseline v0.1.0 deletes nothing. A repo that follows it and has labels of its
  own needs the file before it merges the update to a later release.

## Additions to synced files

A repo adds to a synced file in its `.github/baseline.yml`. The baseline's part stays in sync:

```yaml
release: v1.2.0
layers: [base, rust]
additions:
  .github/dependabot.yml: |
    - package-ecosystem: pip
      directory: /automation
      schedule:
        interval: weekly
  .github/ISSUE_TEMPLATE/bug_report.md: |
    - Terminal Emulator: [e.g. CMD.exe]
```

These two files take additions, from v1.2.0 on: `dependabot.yml` after its last `updates` entry
and a blank line, the bug report at the end of its "Versions" list. The text goes in as is, in
`dependabot.yml` indented to match. For any other path the check reports the baseline file as
invalid.

An addition is in `.github/baseline.yml` and in the synced file. Change the two in one PR, or only
`.github/baseline.yml` and let the check's PR bring the synced file along. Every PR of the check
that changes one of these files has the entry ready to paste. If the text is elsewhere in the
synced file, the next check opens a PR that moves it. An exception for the whole file stays the
last resort: the repo then misses every later change to it.

## This repo's CI

This repo runs its own reusable workflows by local path
(`uses: ./.github/workflows/reusable-<name>.yml`), so its PRs exercise most workflow
changes before they are released. Its callers therefore differ from the ones the check
syncs, and `.github/baseline.yml` declares one ignore exception for each of the six.

PRs don't cover these; a change to them is first tried after it is merged:

- preparing, drafting and porting a release and the comments on its issue, by the next release: a
  PR that changes the release workflow only builds the archives;
- the sticky PR comment, by the next PR: `post-pr-comment.yml` always runs as it is on `main`;
- the label sync, by the next change to a [label file](#labels) on `main` or a manual run;
- an [archive](#archives) name, added files and a [release notes](#release-notes) template, by the
  repos that set them: this one sets none;
- the Rust checks and the release's builds on ARM, macOS and Windows runners, by the repos
  that list such [targets](#targets): this repo builds for x86_64 Linux only;
- the flags of the Rust checks, by the repos that add [cargo flags](#cargo-flags): this repo adds
  none.

Pre-submit CI runs the Rust checks and actionlint. The actionlint version in
`.github/workflows/pre-submit.yml` is pinned by hand: Dependabot can't bump it, so update it
when actionlint releases.

Post-submit CI runs the Rust checks again on every push to `main`: a PR can merge without
being up to date with `main`, so its own checks don't cover the merged result. The CI badge
at the top shows the latest of these runs.

## Rollout

1. Set up the App, the variable and the secrets (above).
2. Cut `v0.1.0` (see [Release](#release)): prepare a minor release of `baseline` from `main`,
   merge the "Version 0.1.0" PR, publish the draft and merge its port into `main`. The check
   fails until the release is published.
3. Run the check by hand once, as a dry run first if you like.

On the first run every repo without `.github/baseline.yml` is new: it gets one bundle PR,
"Adopt the baseline", with every missing or differing file plus its baseline file, and one
bundle issue, "Adopt the baseline settings", if any setting differs. Diverge by editing the
bundle PR before merging it, mostly by adding exceptions to its `.github/baseline.yml`:

```yaml
release: v0.1.0
layers: [base]
exceptions:
  - check: file:LICENSE
    reason: MIT, matching the Claude plugin ecosystem
```

A Rust repo that builds for more than x86_64 Linux also lists its [targets](#targets) there.
git-foo releases all six today, and the bundle PR replaces its `release.yml`.
If the bundle PR drops a repo's own part of a file that takes
[additions](#additions-to-synced-files), add it back there as an addition.

Before merging the bundle PR, move the repo's own [labels](#labels) to `.github/repo-labels.yml`
in it. The PR replaces `.github/labels.yml`, and the label sync it starts deletes every label
that neither file names.

Every report names the check id to use and carries an exception entry ready to paste.
Expected exceptions:

- claude-marketplace keeps its MIT `LICENSE`;
- cssh-rs keeps its own larger CI and release workflows;
- gerrit-pr is `layers: [base]` only and keeps its own release;
- `.github` opts out with `layers: []`.

After a repo merges its bundle PR it is adopted: later drift arrives as one PR per file
(file groups as a stack) and one issue per setting.

### Done by hand

The check never changes anything itself, and some things are outside it:

- org-level settings, set once: the default branch name, the org's Actions policy, the
  default code security configuration;
- one-time cleanups: remove the old `AUTOMERGE_TOKEN` secrets, delete gerrit-pr's leftover
  branches, move the Paseo section out of git-foo's `AGENTS.md`, copy the Releases section of this
  repo's `AGENTS.md` into those of cssh-rs, gerrit-pr and git-foo (the check never compares a
  starter file that exists).
