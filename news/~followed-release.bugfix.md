Fixed `baseline check` offering repos files, settings and callers that the
release they are on doesn't have. Each repo's `.github/baseline.yml` now names
that release as `release`, and `baseline check` and `baseline automerge` go by
its definition, given as `--releases`, which only a dry run can leave out.
