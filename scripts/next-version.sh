#!/usr/bin/env bash
# Prints the version of the next release: the highest released one, counted up
# by one (v1.50 -> v1.51). Prints nothing when this commit is released already.
set -euo pipefail

released='^v[0-9]+\.[0-9]+(\.[0-9]+)?$'
if git tag --points-at HEAD | grep -qE "$released"; then
  exit 0
fi
last="$(git tag --list 'v*' --sort=-v:refname | grep -E "$released" | head -n 1)"
IFS=. read -r major minor _ <<< "${last#v}"
echo "v$major.$((minor + 1))"
