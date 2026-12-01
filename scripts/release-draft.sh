#!/usr/bin/env bash
# Creates the draft GitHub release for VERSION at the current commit, with the
# notes from release-notes.sh, and writes its id as `id` to $GITHUB_OUTPUT for
# the build jobs to upload into. Publishing the draft later creates the tag.
#
# Usage: release-draft.sh VERSION
# Needs GH_TOKEN, GITHUB_REPOSITORY and GITHUB_SHA.
set -euo pipefail

version=$1
here=$(dirname "$0")

"$here/release-notes.sh" "$version" > notes.md
gh release create "v$version" --repo "$GITHUB_REPOSITORY" --draft --target "$GITHUB_SHA" \
  --title "Homekeeper $version" --notes-file notes.md

# A draft has no tag yet, so it is found by its tag name in the list.
id=$(gh api "repos/$GITHUB_REPOSITORY/releases" --jq ".[] | select(.tag_name == \"v$version\") | .id")
echo "id=$id" >> "$GITHUB_OUTPUT"
