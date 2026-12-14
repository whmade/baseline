The label sync now deletes every label that neither `.github/labels.yml` nor
the new, optional `.github/repo-labels.yml` names, which takes it off all
issues and PRs for good. A repo with labels of its own has to name them in
`.github/repo-labels.yml` before it takes this release.
