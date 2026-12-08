<div align="center">

<img src="crates/app/icons/128x128.png" alt="" width="96" height="96">

# Homekeeper

**Catches the litterbugs dumping junk in your home folder.**

[![CI](https://github.com/erayaydin/homekeeper/actions/workflows/ci.yml/badge.svg)](https://github.com/erayaydin/homekeeper/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/erayaydin/homekeeper)](https://github.com/erayaydin/homekeeper/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
<br>
[![Windows](https://img.shields.io/badge/Windows-0078D4)](#windows)
[![macOS](https://img.shields.io/badge/macOS-555555)](#macos)
[![Linux](https://img.shields.io/badge/Linux-FCC624)](#linux)
<br>
[![AUR](https://img.shields.io/aur/version/homekeeper-bin?label=AUR)](https://aur.archlinux.org/packages/homekeeper-bin)
[![Scoop](https://img.shields.io/scoop/v/homekeeper-app?bucket=https://github.com/erayaydin/bucket&label=Scoop)](https://github.com/erayaydin/bucket)
[![Homebrew](https://img.shields.io/badge/dynamic/regex?url=https%3A%2F%2Fraw.githubusercontent.com%2Ferayaydin%2Fhomebrew-tap%2Fmain%2FCasks%2Fhomekeeper-app.rb&search=version%20%22(%5B%5E%22%5D%2B)%22&replace=v%241&label=Homebrew)](https://github.com/erayaydin/homebrew-tap)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/pending-dark.png">
  <img src="docs/screenshots/pending-light.png" width="800" alt="Homekeeper's Pending view: new dotfiles in ~ and new folders in ~/.config, each with Allow, Reveal, Trash and Accept buttons">
</picture>

[Install](#install) · [How it works](#how-it-works) · [The app](#the-app) ·
[The command line](#the-command-line) · [Configuration](#configuration) ·
[Contributing](CONTRIBUTING.md)

</div>

Apps love leaving files and folders where they should not: `~/.something`
here, a cache folder there. Homekeeper watches the folders you pick and tells
you when something new appears in them. You then accept it, allow it by a
rule, or move it to the trash.

- **Cross-platform.** Runs on Linux, macOS and Windows, using each system's
  own file events: nothing is polled.
- **Two ways to run it.** A tray app with a window, or a command line tool
  with a background service for setups without a tray.
- **Rules you can share.** Allow rules use `.gitignore` syntax and live in
  one `config.toml` you can carry between machines.
- **Quiet.** Short-lived files are ignored, and entries that arrive together
  share one notification.

## How it works

- **Watched folders.** Only a folder's direct children are checked, unless
  the folder is recursive. `~` catches new dotfiles; `~/.config` catches new
  config folders.
- **Baseline.** When a folder is first watched, everything already in it is
  accepted. Only what appears later is reported.
- **New entries** are reported once they have existed for a moment (the
  settle delay), so files that appear and vanish at once are ignored. Entries
  that arrive together share one notification.
- **Accept** keeps an entry on this machine (it joins the baseline).
- **Allow** adds a rule to the config, in `.gitignore` syntax, so matching
  entries are fine on every machine that uses the config.
- **Allow lists** hold paths another tool manages on this machine, such as
  a dotfiles manager: what it puts in a watched folder is not reported. See
  [Allow lists](#allow-lists).

## Install

Homekeeper comes in two parts; install one or both:

- **The app** lives in the tray and has a window. It watches by itself
  while it runs.
- **The command line tool**, `homekeeper`, can run the same watcher as a
  background service, for setups without a tray.

### Windows

With [Scoop](https://scoop.sh):

```powershell
scoop bucket add erayaydin https://github.com/erayaydin/bucket
scoop install erayaydin/homekeeper-app   # the app
scoop install erayaydin/homekeeper       # the command line tool
```

The builds are not signed yet: when Windows says "Windows protected your PC",
choose More info → Run anyway.

### macOS

With [Homebrew](https://brew.sh):

```sh
brew install --cask erayaydin/tap/homekeeper-app   # the app
brew install erayaydin/tap/homekeeper              # the command line tool
```

Both run on Apple Silicon and Intel Macs.

> [!WARNING]
> The builds are not signed yet, so macOS says Apple could not verify
> Homekeeper. Homebrew takes care of that; for a download, choose Done, then
> System Settings → Privacy & Security → Open Anyway, or run:
> ```sh
> xattr -dr com.apple.quarantine /Applications/Homekeeper.app
> ```
> For the command line tool: `xattr -d com.apple.quarantine homekeeper`.

### Linux

On Arch Linux, from the AUR, with both parts in one package:

```sh
yay -S homekeeper-bin   # the release build
yay -S homekeeper       # or build it from source
```

Elsewhere, use the AppImage, `.deb` or `.rpm` from the downloads below. The
command line tool is also in the Homebrew formula above, which works on Linux
too.

### Downloads

Every [release](https://github.com/erayaydin/homekeeper/releases/latest) has:

| System | The app | The command line tool |
|---|---|---|
| Windows | `Homekeeper_…_x64-setup.exe` or `Homekeeper_…_x64_en-US.msi` | `homekeeper-…-x86_64-windows.zip` |
| macOS | `Homekeeper_…_universal.dmg` | `homekeeper-…-universal-macos.tar.gz` |
| Linux | `Homekeeper_…_amd64.AppImage`, `.deb` or `.rpm` | `homekeeper-…-x86_64-linux.tar.gz` |

The app keeps itself up to date, except the `.deb` and `.rpm`: install a
newer release's package over them. Copies from Scoop, Homebrew or the AUR are
updated by those.

### From source

You need Rust (the version in `rust-toolchain.toml`), and for the app also
Node.js, pnpm and just (`mise install` sets these up) and, on Linux, the
libraries listed in [CONTRIBUTING.md](CONTRIBUTING.md#set-up).

```sh
git clone https://github.com/erayaydin/homekeeper
cd homekeeper
cargo build --release -p homekeeper-cli   # target/release/homekeeper
just ui-install && just app-build         # the app's installers, in target/release/bundle
```

## The app

On first start, the window opens and suggests folders to watch. After that,
Homekeeper lives in the tray. Its menu shows the current state, such as
"Watching 3 folders · 2 pending"; open the window from there.

| View | What it is for |
|---|---|
| Pending | New entries: accept, allow, reveal in the file manager, or trash |
| Folders | Add and remove watched folders, make one recursive, take a baseline again |
| Rules | Allow rules for every folder and per folder; allow lists; browse each baseline |
| Activity | What happened since the app started |
| Settings | Theme, start at login, updates, pausing alerts, timing |

## The command line

```sh
homekeeper init               # create the config and take the baselines
homekeeper check              # list what is new right now
homekeeper service install    # watch in the background, from every login
```

| Command | What it does |
|---|---|
| `init [--watch PATH]…` | Create the config and take the baseline of every watched folder |
| `check` | List entries that neither the rules nor the baseline cover; exits 1 when there are any |
| `daemon [--no-notifications] [--log-file FILE] [--skip-if-running]` | Watch and report new entries as they appear, until stopped |
| `pending` | List entries reported and not yet decided on |
| `accept PATH…` / `accept --pending` | Accept entries on this machine |
| `allow RULE… --root PATH` / `--global` | Allow entries by rule, in the config |
| `watch add PATH [--recursive]` / `rm PATH` / `list` | Manage watched folders |
| `baseline [PATH]…` | Take the baseline again, accepting everything there now |
| `lists` / `lists set NAME` / `lists rm NAME` | Show allow lists, replace one with the paths on stdin, delete one |
| `pause [DURATION]` / `resume` | Pause alerts, e.g. `pause 30m`; new entries are shown when the pause ends |
| `status` | Whether the daemon runs, how many folders and pending entries there are, and the allow lists |
| `service install` / `uninstall` / `start` / `stop` / `status` | Run the daemon as a user service (systemd, launchd or Task Scheduler) |

Only one of them watches at a time: when the daemon already runs, the app
shows the daemon's state instead of watching too, and a second daemon refuses
to start. The service runs with `--skip-if-running`, so when the app started
first, the service exits quietly and the app keeps watching. When both are
set to start at login, the app's Settings and `service install` say so.

## Configuration

`config.toml` is meant to be edited, and to be shared between machines. The
baselines, the pending list and the allow lists are about one machine, so
they live apart:

| System | `config.toml` | Baselines, pending list, allow lists |
|---|---|---|
| Linux | `$XDG_CONFIG_HOME/homekeeper` (`~/.config/homekeeper`) | `$XDG_STATE_HOME/homekeeper` (`~/.local/state/homekeeper`) |
| macOS | `~/Library/Application Support/homekeeper` | the same |
| Windows | `%APPDATA%\homekeeper` | `%LOCALAPPDATA%\homekeeper` |

```toml
[global]
# How long a new entry must exist before it is reported, in milliseconds.
settle_ms = 3000
# How long new entries are gathered into one notification, in milliseconds.
batch_ms = 2000
# Allowed in every watched folder.
allow = [".DS_Store"]

[[watch]]
path = "~"
allow = [".cache", ".zcompdump*"]

[[watch]]
path = "${XDG_CONFIG_HOME:-~/.config}"

[[watch]]
path = "~/Documents"
recursive = true
```

Watch paths may start with `~` and use environment variables: `$NAME`,
`${NAME}`, or `${NAME:-fallback}` for when it is unset. Allow rules follow
`.gitignore`: `name` matches at any depth, a leading `/` anchors to the
watched folder, a trailing `/` matches folders only, `*`, `?`, `[abc]`,
`{a,b}` and `**` are wildcards, and `!rule` takes a rule back. An allowed
folder covers everything inside it.

### Allow lists

A dotfiles manager puts files in watched folders on purpose. Instead of
allowing them one by one, let it tell Homekeeper what it manages:

```sh
# chezmoi
chezmoi managed --path-style=absolute | homekeeper lists set chezmoi

# yadm
yadm list -a | sed "s|^|$HOME/|" | homekeeper lists set yadm

# a bare git repository
git -C "$HOME" --git-dir="$HOME/.dotfiles" --work-tree="$HOME" \
  -c core.quotePath=false ls-files | sed "s|^|$HOME/|" |
  homekeeper lists set dotfiles
```

A list is one absolute path per line. A listed path, and every folder above
it, is known like the baseline; what is inside a listed folder is not, so a
new file there is still reported in a recursive watched folder. Lists are
saved in the state folder as `lists/<name>.txt`. A running daemon or app
picks up a changed list by itself, so run the command again after the tool
changes what it manages, for example from a chezmoi hook.

`lists set` refuses input without paths, so a failed command before the
pipe keeps the old list; `homekeeper lists rm NAME` deletes one. Git
escapes names with non-ASCII letters unless `core.quotePath` is off: run
`yadm gitconfig core.quotePath false` once for yadm.

## Contributing

Bug reports, ideas and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md)
covers setting up, the checks to run, and how changes are released.

## License

[MIT](LICENSE)
