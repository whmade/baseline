#!/usr/bin/env bash
# Writes the baseline definition of every release to <dir>/<tag>, for the
# CLI's --releases. Needs the tags in the local clone.
set -euo pipefail
dir=$1
for tag in $(git tag --list 'v*'); do
  mkdir -p "$dir/$tag"
  git archive "$tag" layers | tar -x -C "$dir/$tag"
done
