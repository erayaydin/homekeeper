#!/usr/bin/env bash
# Prints the release notes for VERSION: its section of CHANGELOG.md, then how
# to open the unsigned builds.
#
# Usage: release-notes.sh VERSION
set -euo pipefail

version=$1

# The lines under "## VERSION", up to the next "## " heading.
notes=""
if [ -f CHANGELOG.md ]; then
  notes=$(awk -v heading="## $version" '$0 == heading { found = 1; next } found && /^## / { exit } found' CHANGELOG.md)
fi
if [ -z "${notes//[[:space:]]/}" ]; then
  notes="The first release."
fi

printf '%s\n\n' "$notes"
cat <<'NOTES'
These builds are not signed yet. On macOS, when Apple could not verify
Homekeeper, choose Done, then System Settings → Privacy & Security → Open
Anyway (for the command line tool: `xattr -d com.apple.quarantine homekeeper`).
On Windows, choose More info → Run anyway.
NOTES
