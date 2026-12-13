# Releases

An issue on `whmade/baseline`, not in this repo, requests the release.
Opening it starts nothing; assigning `whmade-baseline[bot]` to it does: that
opens the PR with the new version in this repo.

## Request a release

The issue is public, also for a private repo. It counts only if the
maintainer's account opens it, and whoever assigns the bot needs write access to
`whmade/baseline`. `gh api user --jq .login` shows the account you use; if it
isn't the maintainer's, stop and tell the user.

If the
[release form](https://github.com/whmade/baseline/issues/new?template=release.yml&title=Release%20baseline&repo-to-release=baseline)
lists `baseline`, the user can also open the issue there. Then continue with step 3.

1. Write the body to `.scratch/release/issue.md`, keeping the headings and
   their order, since the workflow reads the values below them:

   ```markdown
   ### Repo to release

   baseline

   ### Branch

   main

   ### Release type

   minor
   ```

   - **Branch** and **Release type**: `main` with `minor` or `major`, or
     `X.Y-maintenance` with `patch`.
   - A repo without any `vX.Y.Z` tag or release, drafts included, releases the
     version in its `Cargo.toml` as is, whichever type you give.
2. Show the user the draft and this command, and run it once they approve both:
   `gh issue create --repo whmade/baseline --title "Release baseline" --body-file .scratch/release/issue.md`.
3. Wait until `whmade-baseline[bot]` has commented on the issue: GitHub refuses
   to assign it before that. If no comment comes within five minutes, report
   the "Release on Issue" run in `whmade/baseline` and stop.
4. Ask the user whether to start; approving the issue didn't cover that. Once
   they say yes, assign the bot and check that the response lists it under
   `assignees`, since GitHub ignores an assignment without write access silently:
   `gh api --method POST repos/whmade/baseline/issues/<n>/assignees -f 'assignees[]=whmade-baseline[bot]'`.
5. Wait for the answer on the issue. Done when the workflow has closed it with
   a link to the PR "Version X.Y.Z" in this repo. If it comments that the
   release wasn't prepared, report the reason, from the comment or the run it
   links, and ask the user before trying again.

The rest is the user's to do or to ask for, step by step: merging that PR starts
the release, and the
[README of `whmade/baseline`](https://github.com/whmade/baseline#release)
has the steps after it.
