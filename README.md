# baseline

The whmade org standard: files, settings and shared workflows, kept in place by a drift check.

This repo holds:

- the baseline definition in `layers/<layer>/`: the `base` layer for every repo and the
  `rust` layer for Rust repos (synced files, starter files, callers, retired files,
  `settings.yml`, `ruleset.json`);
- the reusable workflows, `.github/workflows/reusable-<name>.yml`, which every repo calls
  through the callers the check syncs, pinned to a release of this repo;
- the `baseline` CLI with two subcommands: `check` compares every repo of whmade with the
  baseline and opens PRs and issues for the drift, `automerge` merges Dependabot PRs whose
  required checks passed;
- the workflows that run both on a schedule, as a GitHub App.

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

### The variable and the secret

Both live at org level, visible to all repos, since Rust repos prepare their releases
as the App (see [Release](#release)):

```sh
gh auth refresh -s admin:org
gh variable set BASELINE_APP_CLIENT_ID --org whmade --visibility all --body <client-id>
gh secret set BASELINE_APP_PRIVATE_KEY --org whmade --visibility all < <app>.private-key.pem
```

On the Free plan, private repos don't get org variables and secrets. A private Rust repo
sets both itself:

```sh
gh variable set BASELINE_APP_CLIENT_ID --repo whmade/<repo> --body <client-id>
gh secret set BASELINE_APP_PRIVATE_KEY --repo whmade/<repo> < <app>.private-key.pem
```

A repo's own value wins over the org's, so delete the ones a public repo still has, or a new
key at org level won't reach it. Delete the key file afterwards.

The workflows mint a short-lived installation token from the variable and the secret on
every run (`actions/create-github-app-token`).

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
CLI refuses every write in a dry run. Drop `--dry-run` to write. Runs that open PRs
need the `workflow` scope, since most PRs change `.github/workflows/`:

```sh
gh auth refresh -s workflow
```

Until whmade/baseline has its first release, `check` stops with "the org's repo baseline
has no release for the callers to pin" (see [Release](#release)). Until then, dry-run it
against a copy of the definition without the `caller/` directories and without the file
groups in `layers/base/groups.yml` and `layers/rust/groups.yml` that name them:

```sh
cargo run --release -- --definition <copy> check --dry-run
```

### Schedules

| Workflow | Runs | Does |
| --- | --- | --- |
| `check.yml` | weekly, Saturday 06:17 UTC | `baseline check`, plus the 60-day reminder |
| `automerge.yml` | weekly, Saturday 05:41 UTC | `baseline automerge` |

The merger runs the morning after Dependabot opens its weekly updates (Friday 18:00 Berlin
time), so their checks have finished; a PR that isn't ready yet waits for the next week.

Both build the CLI from the commit they run on, authenticate as the App, write the CLI's
output to the log and the job summary, and fail when the CLI fails (drift alone never fails
the check). Runs of one workflow never overlap.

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

Every repo with the rust layer's release callers, this one included, releases the same way,
without local tooling. These are the steps; the spec has the reasons, under
[Releases of Rust repos](docs/spec.md#releases-of-rust-repos).

1. **Prepare.** In the Actions tab, run "Prepare Release" on `main` for a minor or major
   version, or on `X.Y-maintenance` for a patch. Or with `gh`:

   ```sh
   gh workflow run prepare-release.yml --repo whmade/<repo> --ref main -f release-type=minor
   gh workflow run prepare-release.yml --repo whmade/<repo> --ref 0.1-maintenance -f release-type=patch
   ```

   It opens two PRs named "Version X.Y.Z" and creates `X.Y-maintenance` from `main` if it is
   missing. A repo without any `vX.Y.Z` tag or release, drafts included, releases the version
   in its `Cargo.toml` as is.
2. **Merge both PRs.**
   - The one into `X.Y-maintenance` sets the version and turns the news fragments into the
     version's `CHANGELOG.md` section. Merging it starts the release.
   - The one into `main` ports the release: it raises the version if it is lower, deletes the
     used-up news fragments and adds the changelog section. Merge it before preparing the next
     release from `main`. It carries no fixes: a fix made on a maintenance branch needs its own
     PR into `main`.
3. **Publish the draft.** `release.yml` builds six targets and drafts the release `vX.Y.Z`
   with an archive and its `.sha256` per target, and the changelog section as notes. Review it
   on the Releases page and publish it. For a patch of an older minor version, untick "Set as
   the latest release"; in baseline the check would otherwise pin callers to that patch.

Publishing creates the tag `vX.Y.Z`, and only then does Dependabot see the release. Never push
such a tag by hand: it starts no release, but Dependabot and "Prepare Release" take the
version as released.

To prepare a version again while neither of its PRs is merged, close both and delete the
branches `release-X.Y.Z` and `release-X.Y.Z-main` first. If one is merged, merge the other.
A minor or major version starts from `main` again, so its new PR also updates the
`X.Y-maintenance` of the first attempt to `main`.

A PR that changes `release.yml`, or a manual run of it, builds without releasing.

To verify a downloaded archive (only public repos have the attestation):

```sh
sha256sum -c <archive>.sha256
gh attestation verify <archive> --repo whmade/<repo> --signer-repo whmade/baseline
```

### What a release of baseline changes in the other repos

Callers pin an exact release. An older pin alone isn't drift: on its next weekly run after
a release, Dependabot opens one grouped PR per repo that moves the pins, and the merger
merges it the next morning once its checks pass. When a caller's content changes, the
check's PR pins the latest release with it.

If a release's workflow needs a new permission, a repo's caller must grant it before or
together with the new pin (the spec says why, under [Callers and
versions](docs/spec.md#callers-and-versions)). The check's PR does that; Dependabot's PR
moves only the pin. The synced `release.yml` grants `contents: write`, `id-token: write` and
`attestations: write` from `v0.1.0` on; a repo with its own `release.yml` that calls the
reusable workflow must grant them too.

## This repo's CI

This repo runs its own reusable workflows by local path
(`uses: ./.github/workflows/reusable-<name>.yml`), so its PRs exercise most workflow
changes before they are released. Its callers therefore differ from the ones the check syncs, and
`.github/baseline.yml` declares one ignore exception for each of them.

PRs don't cover these; a change to them is first tried after it is merged:

- preparing and drafting a release, by the next release: a PR that changes the release
  workflow only builds the archives;
- the sticky PR comment, by the next PR: `post-pr-comment.yml` always runs as it is on `main`;
- the label sync, by the next change to `.github/labels.yml` on `main` or a manual run.

Pre-submit CI runs the Rust checks and actionlint. The actionlint version in
`.github/workflows/pre-submit.yml` is pinned by hand: Dependabot can't bump it, so update it
when actionlint releases.

## Rollout

1. Set up the App, the variable and the secret (above).
2. Cut `v0.1.0` (see [Release](#release)): prepare a minor release from `main`, merge the two
   "Version 0.1.0" PRs and publish the draft. The check fails until the release is published.
3. Run the check by hand once, as a dry run first if you like.

On the first run every repo without `.github/baseline.yml` is new: it gets one bundle PR,
"Adopt the baseline", with every missing or differing file plus its baseline file, and one
bundle issue, "Adopt the baseline settings", if any setting differs. Diverge by editing the
bundle PR before merging it, mostly by adding exceptions to its `.github/baseline.yml`:

```yaml
layers: [base]
exceptions:
  - check: file:LICENSE
    reason: MIT, matching the Claude plugin ecosystem
```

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
  branches, move the Paseo section out of git-foo's `AGENTS.md`.
