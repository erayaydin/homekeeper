# homekeeper

## 0.2.0

### Minor Changes

- 1c05dea: The app can update itself: it looks for new versions now and then, tells you when one is out, and installs it when you choose, from the tray menu or Settings. Turn the checks off in Settings. Copies from Scoop, Homebrew or a Linux package manager are left to those to update.

### Patch Changes

- a662b34: The app now appears under Utilities in Linux application menus, instead of an uncategorised entry.
- c629739: On macOS, turning Start at login on or off in the app no longer removes the background service that `homekeeper service install` sets up.

## 0.1.1

### Patch Changes

- 84d17a5: On macOS, the open window now shows in the Dock and Cmd+Tab, and leaves both again when closed.
