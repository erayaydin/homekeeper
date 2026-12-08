---
"homekeeper": minor
---

Allow lists: a dotfiles manager can tell Homekeeper which paths it manages on this machine, such as `chezmoi managed --path-style=absolute | homekeeper lists set chezmoi`, and they are no longer reported. `homekeeper lists` shows the lists and `lists rm` deletes one; `status` and the app's Rules view show them too.
