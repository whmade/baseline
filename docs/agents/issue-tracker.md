# Issue tracker: GitHub

Issues and specs for this repo live as GitHub issues on `whmade/baseline`.
Use the `gh` CLI for all operations.

## Draft gate

Every text a skill writes to GitHub (issue, comment, edit of a body or
title) passes through a draft first. Writes without text (labels,
assignees, closing) skip it.

1. Write the exact text to publish to `.scratch/<slug>/` in the current
   worktree: `spec.md` for a spec, `issues/<NN>-<slug>.md` per ticket
   (numbered blockers first), `comments/<NN>-<slug>.md` per comment,
   `edits/<NN>-<slug>.md` per body edit (the issue's full new body).
   Everything else goes in `.scratch/<slug>/index.md`, one entry per
   draft, so it is approved with the text: an issue's title, labels,
   parent, and blockers; the issue a comment or edit targets; a new
   title.
2. Show the index and the drafts and revise them for as many rounds as the
   user asks; only an explicit approval to publish ends the loop.
3. Publish each file as is (`--body-file <draft>`), then record the
   resulting issue number or comment URL in its `index.md` entry.

A subagent only writes its draft; the session talking to the user runs
steps 2 and 3.

When a skill says "publish to the issue tracker", run the draft gate, then
**Create** below. When a skill says "fetch the relevant ticket", **Read** it.

## Conventions

- **Title** of a new issue: `<scope>: <summary>` with a lowercase scope
  naming the area; reuse scopes from existing issues.
- **Labels**: the ones that fit from `.github/labels.yml` and, if it
  exists, `.github/repo-labels.yml`. A new label for this repo alone goes
  in `.github/repo-labels.yml`; one for every repo needs a PR to
  `whmade/baseline`, since `.github/labels.yml` is synced. A label in
  neither file, such as one created by hand, gets deleted. Wayfinder maps
  and tickets carry only their `wayfinder:*` label.

## Operations

The `--parent` and `--blocked-by` flags need `gh` 2.94 or newer. On older
`gh`, use the REST fallback named in **Sub-issue** and **Blocking**.

- **Create**: `gh issue create --title "..." --body-file <draft>`, plus
  `--label`, `--parent <n>`, and `--blocked-by <n>,<n>` as drafted.
- **Read**: `gh issue view <n> --json number,title,body,labels,comments,parent,subIssues,blockedBy`.
- **List**: `gh issue list --state open --json number,title,body,labels,comments`
  with `--label` and `--state` filters.
- **Comment**: `gh issue comment <n> --body-file <draft>`.
- **Edit**: `gh issue edit <n> --body-file <draft>` for a new body,
  `--title "..."` for a new title.
- **Apply / remove labels**: `gh issue edit <n> --add-label "..."` /
  `--remove-label "..."`.
- **Close**: comment first if there is something to say, then
  `gh issue close <n>`.
- **Sub-issue**: `gh issue edit <child> --parent <parent>`. REST fallback:
  `gh api --method POST repos/whmade/baseline/issues/<parent>/sub_issues -F sub_issue_id=<child-db-id>`.
- **Blocking**: GitHub's native issue dependencies,
  `gh issue edit <blocked> --add-blocked-by <n>,<n>`. REST fallback:
  `gh api --method POST repos/whmade/baseline/issues/<blocked>/dependencies/blocked_by -F issue_id=<blocker-db-id>`.
  An issue is unblocked once every issue in its `blockedBy` is closed.

A `<...-db-id>` is the issue's numeric database id
(`gh api repos/whmade/baseline/issues/<n> --jq .id`), not its `#number`.

## Research findings

`/research` and wayfinder `research` tickets publish one comment on the
related issue, through the draft gate, plus one on each other issue a
finding bears on. Those comments are the only artifacts of the research.
Each is:

- **Concise**: the answer and the facts the decision needs, in a few short
  paragraphs or bullets.
- **High-level**: conclusions, not the reading trail.
- **Self-contained**: readable without the session or any local file;
  each claim links its primary source.

When no related issue exists yet, report the findings in the session and
fold them into the spec or ticket draft.

The comment on the related issue links the comments on the other issues;
publish those first to get their URLs.

## Pull requests as a triage surface

**PRs as a request surface: no.** _(A repo that treats external PRs as
feature requests overrides this with `yes` in its `AGENTS.md`; `/triage`
reads this flag.)_

When set to `yes`, PRs run through the same labels and states as issues,
using the `gh pr` equivalents: `gh pr view <n> --comments`, `gh pr diff <n>`,
`gh pr comment`, `gh pr edit --add-label` / `--remove-label`, `gh pr close`.
Triage lists only external PRs, from anyone but an owner, member, or
collaborator:
`gh api --paginate 'repos/whmade/baseline/pulls?state=open' --jq '.[] | select(.author_association | IN("OWNER","MEMBER","COLLABORATOR") | not) | {number, title, author: .user.login, author_association, labels: [.labels[].name]}'`.
GitHub shares one number space across issues and PRs, so resolve a bare
`#42` with `gh pr view 42` and fall back to `gh issue view 42`.

## Wayfinding operations

Used by `/wayfinder`. The **map** is a single issue with **child** issues
as tickets. Charting publishes the map and its tickets as one batch
through the draft gate.

- **Map**: an issue labelled `wayfinder:map`.
- **Child ticket**: a sub-issue of the map, labelled `wayfinder:<type>`
  (`research`, `prototype`, `grilling`, or `task`), and assigned to the
  driving dev once claimed.
- **Blocking**: native issue dependencies, as in **Blocking** above.
- **Frontier query**: the map's open sub-issues
  (`gh issue view <map> --json subIssues`), minus any with an `OPEN` entry
  in `blockedBy` or an assignee (`gh issue view <n> --json blockedBy,assignees`);
  first in map order wins.
- **Claim**: `gh issue edit <n> --add-assignee @me`, the session's first
  write.
- **Resolve**: the resolution comment (a `research` ticket's is its
  research-findings comment), `gh issue close <n>`, then a context pointer
  (gist + link) appended to the map's Decisions-so-far; the comment and the
  map edit go through the draft gate together.
