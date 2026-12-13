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
- **Subagent workspaces**: in Paseo, start each agent in a new
  workspace of this repo's existing project: pass `create_workspace`
  the `projectId` of your own workspace (`inspect_workspace`). Given
  only a `path`, Paseo registers that path as a new project.
- **Research findings**: issue comments only, no file in the repo, as
  described in `docs/agents/issue-tracker.md`.
