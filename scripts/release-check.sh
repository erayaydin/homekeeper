#!/usr/bin/env bash
# Decides whether this push to main releases a new version: it does when the
# version in package.json has neither a tag nor a release (draft or not) yet.
# Run after changesets found no changesets left. Writes `version` and, when a
# release is due, `release=true` to $GITHUB_OUTPUT.
#
# Needs GH_TOKEN and GITHUB_REPOSITORY.
set -euo pipefail

version=$(node -p 'require("./package.json").version')
echo "version=$version" >> "$GITHUB_OUTPUT"

# A failed lookup stops the script, so an error never counts as "not
# released" and makes a second draft.
if answer=$(gh api "repos/$GITHUB_REPOSITORY/git/ref/tags/v$version" --silent 2>&1); then
  echo "v$version is tagged already"
  exit 0
elif [[ $answer != *"HTTP 404"* ]]; then
  echo "$answer" >&2
  exit 1
fi
releases=$(gh release list --repo "$GITHUB_REPOSITORY" --limit 100 --json tagName --jq '.[].tagName')
if grep -qx "v$version" <<< "$releases"; then
  echo "v$version has a release already"
  exit 0
fi
echo "release=true" >> "$GITHUB_OUTPUT"
echo "Releasing v$version"
