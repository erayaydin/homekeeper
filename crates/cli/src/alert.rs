//! Desktop notifications from the daemon.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use homekeeper_core::batch::messages;
use homekeeper_core::pending::PendingItem;

/// Whether a failure to notify was reported already.
static FAILED: AtomicBool = AtomicBool::new(false);

/// Shows one notification per watched folder for `items`, each on its own
/// thread, so a slow notification service never holds up the daemon. The
/// first failure is reported; later ones are not, since they would only
/// repeat it.
pub fn show(items: &[PendingItem], home: Option<&Path>) {
    for (summary, body) in messages(items, home) {
        std::thread::spawn(move || {
            let shown = notify_rust::Notification::new()
                .appname(crate::TITLE)
                .summary(&summary)
                .body(&body)
                .show();
            if let Err(error) = shown
                && !FAILED.swap(true, Ordering::Relaxed)
            {
                eprintln!(
                    "warning: cannot show notifications: {error}; new entries are still printed"
                );
            }
        });
    }
}
