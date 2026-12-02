#!/usr/bin/env bash
# Commits each changed AUR package in packaging/aur/ as "Update to
# VERSION-REL", pushes it to the AUR, and stages the new submodule commits
# here for the next commit.
#
# Usage: aur-publish.sh
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)

for dir in "$root"/packaging/aur/*/; do
  name=$(basename "$dir")
  if git -C "$dir" diff --quiet -- PKGBUILD .SRCINFO; then
    echo "$name: nothing to publish"
    continue
  fi
  pkgver=$(sed -n 's/^pkgver=//p' "$dir/PKGBUILD")
  pkgrel=$(sed -n 's/^pkgrel=//p' "$dir/PKGBUILD")
  git -C "$dir" add PKGBUILD .SRCINFO
  git -C "$dir" commit --quiet -m "chore: update to $pkgver-$pkgrel"
  git -C "$dir" push --quiet origin HEAD:master
  echo "$name: published $pkgver-$pkgrel"
  git -C "$root" add "packaging/aur/$name"
done
