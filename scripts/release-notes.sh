#!/usr/bin/env bash
# Prints the release notes: the new features and fixes since the last release.
set -euo pipefail

last="$(git describe --tags --abbrev=0 --match 'v*')"
notes="$(git log --no-merges --format='%s' "$last"..HEAD |
  sed -nE 's/^(feat|fix)(\([^)]*\))?!?: /- /p')"
echo "${notes:-- Small improvements}"
