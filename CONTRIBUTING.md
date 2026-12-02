# Contributing to Homekeeper

Thanks for helping out. Bug reports, ideas and pull requests are all welcome.

- **Found a bug?** [Open an issue](https://github.com/erayaydin/homekeeper/issues/new)
  with your system, the Homekeeper version (`homekeeper --version`, or
  Settings in the app), how you installed it, and what you expected instead.
- **Planning a bigger change?** Open an issue first, so we can agree on the
  approach before you spend time on it.
- **Found a security problem?** Please report it
  [privately](https://github.com/erayaydin/homekeeper/security/advisories/new)
  instead of in an issue.

## Set up

Clone the repository without `--recursive`:

```sh
git clone https://github.com/erayaydin/homekeeper
cd homekeeper
```

> [!NOTE]
> `packaging/aur/homekeeper` and `packaging/aur/homekeeper-bin` are git
> submodules pointing at the AUR over SSH, which only works with an AUR
> account. Nothing else needs them, so leave them out; `--recursive` or
> `git submodule update --init` fail without AUR access.

The tools come from [mise](https://mise.jdx.dev), and Rust's version from
`rust-toolchain.toml`, which rustup picks up by itself:

```sh
mise install      # just, Node.js, pnpm, actionlint, shellcheck
just install      # the release tooling (changesets)
just ui-install   # the app's UI packages
```

Building the app on Linux also needs WebKitGTK 4.1, an AppIndicator library
and librsvg. On Debian and Ubuntu:

```sh
sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev
```

On Arch Linux: `webkit2gtk-4.1 libappindicator-gtk3 librsvg`.

## The code

| Path | What it is |
|---|---|
| `crates/core` | The engine: config, watching, baselines, allow rules, the pending list |
| `crates/cli` | The `homekeeper` command line tool, its daemon and the user services |
| `crates/app` | The tray app (Tauri): tray menu, commands for the UI, updates |
| `ui` | The app's window, in Svelte |
| `scripts` | Release and packaging scripts, run by CI and by `just` |
| `packaging` | Scoop, Homebrew and AUR packages |
| `.changeset` | Changes waiting for the next release |

The app and the CLI share `crates/core`, so a change to how entries are
found or decided on usually belongs there.

## Everyday tasks

Tasks run with [just](https://just.systems); `just` on its own lists them.

| Recipe | What it does |
|---|---|
| `just build` / `just test` / `just lint` | Build, test and lint the core and the CLI |
| `just run ARGS` | Run the CLI, e.g. `just run check` |
| `just app-dev` | Run the tray app, reloading the UI as it changes |
| `just app-lint` | Check the UI, and lint and test the app |
| `just app-build` | Build the app's installers |
| `just fmt` | Format the Rust code |
| `just changeset` | Describe a change for the next release |

The app and the CLI use your real config and state. To try things without
touching yours on Linux, point `XDG_CONFIG_HOME` and `XDG_STATE_HOME` at
scratch folders first.

## Before you open a pull request

Run the same checks as CI, which runs them on Linux, macOS and Windows:

```sh
just lint && just test   # always
just app-lint            # when you changed crates/app or ui
```

- **Keep pull requests focused:** one change, with tests for new behaviour
  or for the bug you fixed.
- **Write commit messages as [Conventional Commits](https://www.conventionalcommits.org).**
  Scope them to the part they change, e.g. `feat(core): …`, `fix(app): …`,
  `fix(cli): …`, `docs: …`, `ci: …` or `build: …`.
- **Add a changeset when users will notice the change:** a new feature, or a
  fix to something already released. Run `just changeset`, pick patch or
  minor, and write a sentence or two for the people using Homekeeper, not
  for developers. It goes in the same commit as the change. Docs, CI,
  refactors and fixes to unreleased work don't need one.

## Releases

Maintainers release from `main`; there is nothing to do by hand apart from
publishing:

1. On every push to `main`, CI turns the waiting changesets into a
   "chore(release): version packages" pull request, which bumps the version
   and writes `CHANGELOG.md`.
2. Merging it creates a draft GitHub release with the changelog, builds
   every installer and the command line tool into it, and signs the app's
   update files.
3. Publishing the draft releases the version. The app's updater then finds
   it through the release's `latest.json`.

After a release, the packages are updated:

- **AUR:** `just aur-update`, then `just aur-publish` (needs AUR access and
  the submodules), and commit the submodule changes here.
- **Scoop:** the [bucket](https://github.com/erayaydin/bucket) picks up the
  release by itself. `packaging/scoop` keeps a reference copy.
- **Homebrew:** update the [tap](https://github.com/erayaydin/homebrew-tap)
  and `packaging/homebrew` with the new version and checksums.

## License

By contributing, you agree that your contributions are licensed under the
[MIT License](LICENSE).
