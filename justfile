set windows-shell := ["pwsh", "-NoLogo", "-NoProfile", "-Command"]

# Where the Tauri CLI
export TAURI_APP_PATH := justfile_directory() / "crates" / "app"

default:
    @just --list

# Build the core and the CLI
build:
    cargo build

# Run the CLI
run *args:
    cargo run --quiet --package homekeeper-cli -- {{args}}

# Run the core and CLI tests
test:
    cargo test

# Format the code
fmt:
    cargo fmt --all

# Check formatting, code, workflow and script lints
lint: lint-scripts
    cargo fmt --all --check
    cargo clippy --all-targets -- --deny warnings
    actionlint

# Check the shell scripts
[unix]
lint-scripts:
    shellcheck scripts/*.sh

# PowerShell does not expand scripts/*.sh; the scripts only run on Linux and macOS, which check them
[windows]
lint-scripts:
    @echo "Skipping shellcheck on Windows"

# Install the tooling
install:
    pnpm install --frozen-lockfile

# Describe a change for the next release's changelog
changeset: install
    pnpm changeset

# Bump the version and write the changelog from the changesets
version: install
    pnpm version-packages

# Update the AUR packages to a released version
[linux]
aur-update version="":
    scripts/aur-update.sh {{version}}

# Commit and push the updated AUR packages
[linux]
[confirm("Push the updated AUR packages to the AUR?")]
aur-publish:
    scripts/aur-publish.sh

# Install the UI's packages
ui-install:
    pnpm --dir ui install --frozen-lockfile

# Run the tray app, reloading the UI as it changes
app-dev:
    pnpm --dir ui tauri dev

# Build the tray app and its installers
app-build:
    pnpm --dir ui tauri build

# Check the UI, and lint and test the tray app
app-lint:
    pnpm --dir ui check
    pnpm --dir ui build
    cargo clippy --package homekeeper-app --all-targets -- --deny warnings
    cargo test --package homekeeper-app
