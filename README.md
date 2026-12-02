# Homekeeper

Catches the litterbugs dumping junk in your home folder.

Apps love leaving files and folders where they should not: `~/.something`
here, a cache folder there. Homekeeper watches the folders you pick and tells
you when something new appears in them. You then accept it, allow it by a
rule, or move it to the trash.

It runs on Linux, macOS and Windows, uses each system's own file events
(nothing is polled), and comes as a tray app with a window, or as a command
line tool with a background service for those who want neither.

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

## Install

Download the latest version from the
[releases](https://github.com/erayaydin/homekeeper/releases):

| System | App | Command line only |
|---|---|---|
| Linux | `.AppImage`, `.deb` or `.rpm` | `homekeeper-…-x86_64-linux.tar.gz` |
| macOS (Apple Silicon and Intel) | `.dmg` | `homekeeper-…-universal-macos.tar.gz` |
| Windows | `.msi` or `-setup.exe` | `homekeeper-…-x86_64-windows.zip` |

The builds are not signed yet, so the first start comes with a warning:

- **macOS** says Apple could not verify Homekeeper. Choose Done, then open
  System Settings → Privacy & Security and choose Open Anyway next to
  Homekeeper. If macOS blocks the command line tool, run
  `xattr -d com.apple.quarantine homekeeper` once.
- **Windows** shows "Windows protected your PC": choose More info → Run
  anyway.

## The app

On first start, the window opens and suggests folders to watch. After that,
Homekeeper lives in the tray. Its menu shows the current state, such as
"Watching 3 folders · 2 pending"; open the window from there.

| View | What it is for |
|---|---|
| Pending | New entries: accept, allow, reveal in the file manager, or trash |
| Folders | Add and remove watched folders, make one recursive, take a baseline again |
| Rules | Allow rules for every folder and per folder; browse each baseline |
| Activity | What happened since the app started |
| Settings | Theme, start at login, pausing alerts, timing |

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
| `daemon [--no-notifications] [--log-file FILE]` | Watch and report new entries as they appear, until stopped |
| `pending` | List entries reported and not yet decided on |
| `accept PATH…` / `accept --pending` | Accept entries on this machine |
| `allow RULE… --root PATH` / `--global` | Allow entries by rule, in the config |
| `watch add PATH [--recursive]` / `rm PATH` / `list` | Manage watched folders |
| `baseline [PATH]…` | Take the baseline again, accepting everything there now |
| `pause [DURATION]` / `resume` | Pause alerts, e.g. `pause 30m`; new entries are shown when the pause ends |
| `status` | Whether the daemon runs, and how many folders and pending entries there are |
| `service install` / `uninstall` / `start` / `stop` / `status` | Run the daemon as a user service (systemd, launchd or Task Scheduler) |

Only one of them watches at a time: when the daemon already runs, the app
shows the daemon's state instead of watching too, and a second daemon refuses
to start.

## Configuration

`config.toml` is meant to be edited, and to be shared between machines. The
baselines and the pending list are about one machine, so they live apart:

| System | `config.toml` | Baselines and pending list |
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

## Development

Tools come from [mise](https://mise.jdx.dev) (`mise install`) and Rust's
version from `rust-toolchain.toml`; tasks run with [just](https://just.systems):

| Recipe | What it does |
|---|---|
| `just build` / `just test` / `just lint` | Build, test and lint the core and the CLI |
| `just run ARGS` | Run the CLI |
| `just ui-install`, then `just app-dev` | Run the tray app, reloading the UI as it changes |
| `just app-lint` | Check the UI, and lint and test the app |
| `just app-build` | Build the app's installers |
| `just changeset` | Describe a change for the next release |

Building the app on Linux needs WebKitGTK 4.1, an AppIndicator library and
librsvg (on Debian and Ubuntu: `libwebkit2gtk-4.1-dev`,
`libayatana-appindicator3-dev`, `librsvg2-dev`).

### Releases

Changes that users notice come with a changeset (`just changeset`). On
`main`, CI collects them into a "version packages" pull request. Merging it
creates a draft GitHub release with the changelog and builds every installer
into it; publishing the draft releases the version.

## License

[MIT](LICENSE)
