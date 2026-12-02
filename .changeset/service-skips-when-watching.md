---
"homekeeper": patch
---

The background service no longer restarts over and over when the app is already watching: it notes that the app watches and stops until the next login. Run `homekeeper service install` again to update an installed service.
