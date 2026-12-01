#!/usr/bin/env bash
# Builds the CLI for this OS in release mode, packs it as ARCHIVE (a .tar.gz,
# or a .zip on Windows) and uploads it to the release of VERSION. On macOS the
# binary covers Apple Silicon and Intel.
#
# Usage: release-cli.sh VERSION ARCHIVE
# Needs GH_TOKEN, GITHUB_REPOSITORY and RUNNER_OS.
set -euo pipefail

version=$1
archive=$2
mkdir -p cli

case "$RUNNER_OS" in
  Linux)
    cargo build --release --package homekeeper-cli
    cp target/release/homekeeper cli/
    tar -czf "$archive" -C cli homekeeper
    ;;
  macOS)
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
      cargo build --release --package homekeeper-cli --target "$target"
    done
    lipo -create -output cli/homekeeper \
      target/aarch64-apple-darwin/release/homekeeper \
      target/x86_64-apple-darwin/release/homekeeper
    tar -czf "$archive" -C cli homekeeper
    ;;
  Windows)
    cargo build --release --package homekeeper-cli
    cp target/release/homekeeper.exe cli/
    7z a "$archive" ./cli/homekeeper.exe
    ;;
  *)
    echo "unknown OS: $RUNNER_OS" >&2
    exit 1
    ;;
esac

gh release upload "v$version" "$archive" --repo "$GITHUB_REPOSITORY"
