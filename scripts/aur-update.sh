#!/usr/bin/env bash
# Updates the AUR packages in packaging/aur/ to VERSION (default: the version
# in package.json): sets pkgver, starts pkgrel at 1 for a new version, and
# refreshes the checksums and .SRCINFO. Needs the release on GitHub, since
# the checksums come from its files. Commit and push with aur-publish.sh.
#
# Usage: aur-update.sh [VERSION]
# SRCDEST, if set, is where the sources are downloaded to (or already are).
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
version=${1:-$(sed -n 's/^  "version": "\(.*\)",$/\1/p' "$root/package.json")}
if [ -z "$version" ]; then
  echo "no version given, and none found in package.json" >&2
  exit 1
fi

# Download outside the packages' repos, which would otherwise collect them.
if [ -z "${SRCDEST:-}" ]; then
  SRCDEST=$(mktemp -d)
  trap 'rm -rf "$SRCDEST"' EXIT
fi
export SRCDEST

for dir in "$root"/packaging/aur/*/; do
  name=$(basename "$dir")
  if [ ! -f "$dir/PKGBUILD" ]; then
    echo "$name: no PKGBUILD; run: git submodule update --init" >&2
    exit 1
  fi
  (
    cd "$dir"
    if [ "$(sed -n 's/^pkgver=//p' PKGBUILD)" != "$version" ]; then
      sed -i -e "s/^pkgver=.*/pkgver=$version/" -e "s/^pkgrel=.*/pkgrel=1/" PKGBUILD
    fi
    updpkgsums
    makepkg --printsrcinfo > .SRCINFO
  )
  echo "$name: $(sed -n 's/^pkgver=//p' "$dir/PKGBUILD")-$(sed -n 's/^pkgrel=//p' "$dir/PKGBUILD")"
  git -C "$dir" --no-pager diff --stat
done
