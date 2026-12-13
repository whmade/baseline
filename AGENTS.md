# baseline - Agent Instructions

## Agent skills

Configuration for the `mattpocock-skills` plugin, enabled in
`.claude/settings.json`.

### Issue tracker

GitHub issues on `whmade/baseline`. Every text a skill writes there
(issue, comment, body or title edit) is drafted under `.scratch/` and
published only once the user approves it. See
`docs/agents/issue-tracker.md`.

### Triage labels

The five default role labels, kept in `.github/labels.yml`. See
`docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the repo root. See
`docs/agents/domain.md`.

### Releases

An issue on `whmade/baseline` requests a release of this repo. Before
releasing, read `docs/agents/releases.md`.

### Repo overrides

These replace the matching step of any plugin skill:

- **Commit**: write every message with `/workflows:commit`, including
  the commit `/implement` makes.
- **PR body**: the commit message, via `/workflows:github-pr`, in place
  of the `pr` skill.
- **Review**: a skill's "code-review" step is
  `mattpocock-skills:code-review` against `origin/main`.
- **Implementer subagents**: run each as its own agent session whose
  first prompt starts with `/mattpocock-skills:implement` (a ticket or
  piece of work) or `/mattpocock-skills:implement-spec` (a whole spec).
  Both skills are user-invoked only: an Agent tool prompt keeps the
  command as plain text, and the Skill tool refuses them.
- **Research findings**: issue comments only, no file in the repo, as
  described in `docs/agents/issue-tracker.md`.

## Pull requests

PRs that build on each other form a **native GitHub PR stack**. Open each
on the branch of the PR below it, then link them, bottom first, with
`gh stack link <pr> <pr>...`; the base branches alone don't make a stack.
Done when `gh api repos/whmade/baseline/stacks` lists all of them, in
order, under one open stack.
