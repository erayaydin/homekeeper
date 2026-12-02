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

# The response carries the new release's id; listing releases right after
# creating one can miss it.
id=$(gh api "repos/$GITHUB_REPOSITORY/releases" --method POST \
  -f tag_name="v$version" -f target_commitish="$GITHUB_SHA" \
  -f name="Homekeeper $version" -F draft=true -F body=@notes.md --jq .id)
if [ -z "$id" ]; then
  echo "creating the draft release returned no id" >&2
  exit 1
fi
echo "id=$id" >> "$GITHUB_OUTPUT"
