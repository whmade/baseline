Added updates to a new release of the baseline: when one is published,
`baseline check` opens one PR per repo that raises `release` in its
`.github/baseline.yml` together with its callers, and `baseline automerge`
merges it once its checks pass. Dependabot no longer moves the callers' pins.
