# homekeeper

## 0.3.0

### Minor Changes

- 9d90f2d: Allow lists: a dotfiles manager can tell Homekeeper which paths it manages on this machine, such as `chezmoi managed --path-style=absolute | homekeeper lists set chezmoi`, and they are no longer reported. `homekeeper lists` shows the lists and `lists rm` deletes one; `status` and the app's Rules view show them too.
- 54a4594: Clicking a notification opens the app at what it is about: new entries open Pending, and a new version opens Settings.

### Patch Changes

- f9d89fd: `homekeeper daemon` prints an error once, not twice, when it cannot start.
- e5e0c08: When both the app and the background service start at login, each now says so: Settings → Start at login mentions the installed service, and `homekeeper service install` mentions the app. You need just one of them.
- 09cf1eb: The background service no longer restarts over and over when the app is already watching: it notes that the app watches and stops until the next login. Run `homekeeper service install` again to update an installed service.

## 0.2.0

### Minor Changes

- 1c05dea: The app can update itself: it looks for new versions now and then, tells you when one is out, and installs it when you choose, from the tray menu or Settings. Turn the checks off in Settings. Copies from Scoop, Homebrew or a Linux package manager are left to those to update.

### Patch Changes

- a662b34: The app now appears under Utilities in Linux application menus, instead of an uncategorised entry.
- c629739: On macOS, turning Start at login on or off in the app no longer removes the background service that `homekeeper service install` sets up.

## 0.1.1

### Patch Changes

- 84d17a5: On macOS, the open window now shows in the Dock and Cmd+Tab, and leaves both again when closed.
