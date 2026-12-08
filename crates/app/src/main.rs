#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod activity;
mod autostart;
mod commands;
mod engine;
mod status;
mod updates;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tauri_plugin_notification::NotificationExt;

use crate::engine::Engine;
use crate::updates::Updates;

/// The app's name as people see it.
const TITLE: &str = homekeeper_core::TITLE;

/// The notification extra naming the view a click on it opens: `pending` or
/// `settings`, as the UI calls them.
const VIEW: &str = "view";

/// The label of the window tauri.conf.json defines.
const MAIN_WINDOW: &str = "main";

fn main() {
    let builder = tauri::Builder::default();
    #[cfg(not(target_os = "linux"))]
    let builder = builder.plugin(
        tauri_plugin_autostart::Builder::new()
            .app_name(TITLE)
            .build(),
    );
    builder
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_window(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let tray = tray(app.handle())?;
            // Before any notification: those shown earlier report no clicks.
            open_on_click(app.handle());
            Engine::start(app.handle(), tray.status);
            Updates::start(app.handle(), tray.menu, tray.update);
            if app.state::<Engine>().needs_setup() {
                show_window(app.handle());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::pending,
            commands::accept,
            commands::reveal,
            commands::trash,
            commands::allow,
            commands::remove_rule,
            commands::rules,
            commands::baseline,
            commands::lists,
            commands::folders,
            commands::add_folder,
            commands::remove_folder,
            commands::set_folder_recursive,
            commands::retake_baseline,
            commands::activity,
            commands::settings,
            commands::set_timing,
            commands::pause,
            commands::resume,
            commands::setup_state,
            commands::pick_folder,
            commands::set_up,
            commands::autostart,
            commands::set_autostart,
            commands::updates,
            commands::set_automatic_updates,
            commands::check_for_updates,
            commands::install_update,
            commands::open_release_notes,
        ])
        .on_window_event(|window, event| {
            // Closing the window keeps the app running in the tray.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
                // Back to the menu bar only, out of the Dock and Cmd+Tab.
                #[cfg(target_os = "macos")]
                let _ = window
                    .app_handle()
                    .set_activation_policy(tauri::ActivationPolicy::Accessory);
            }
        })
        .run(tauri::generate_context!())
        .unwrap_or_else(|error| panic!("{TITLE} could not start: {error}"));
}

/// The tray menu's parts that change while the app runs.
struct Tray {
    /// The status line at the top.
    status: MenuItem<tauri::Wry>,
    menu: Menu<tauri::Wry>,
    /// Installs a new version; in the menu only once there is one.
    update: MenuItem<tauri::Wry>,
}

/// Builds the tray icon and its menu.
fn tray(app: &AppHandle) -> tauri::Result<Tray> {
    let status = MenuItem::with_id(app, "status", "Starting…", false, None::<&str>)?;
    let update = MenuItem::with_id(app, "update", "Install the update", true, None::<&str>)?;
    let open = MenuItem::with_id(app, "open", format!("Open {TITLE}"), true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &status,
            &PredefinedMenuItem::separator(app)?,
            &open,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    let mut tray = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip(TITLE)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_window(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_window(app),
            "update" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = app.state::<Updates>().install().await {
                        eprintln!("warning: {error}");
                    }
                });
            }
            "quit" => {
                if let Some(engine) = app.try_state::<Engine>() {
                    engine.stop();
                }
                app.exit(0);
            }
            _ => {}
        });
    // macOS tints a black template image to suit light and dark menu bars;
    // elsewhere the tray shows the app's own icon.
    #[cfg(target_os = "macos")]
    {
        let template =
            tauri::image::Image::from_bytes(include_bytes!("../icons/tray-template.png"))?;
        tray = tray.icon_templated(template);
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(Tray {
        status,
        menu,
        update,
    })
}

/// Opens the window at a notification's view when the notification is
/// clicked.
fn open_on_click(app: &AppHandle) {
    let handle = app.clone();
    let registered = app.notification().on_action(move |action| {
        if action.action_id() != "tap" {
            return;
        }
        let view = action
            .notification()
            .and_then(|notification| notification.extra().get(VIEW))
            .and_then(|view| view.as_str())
            .unwrap_or("pending")
            .to_owned();
        let app = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            show_window(&app);
            let _ = app.emit_to(MAIN_WINDOW, "open-view", view);
        });
    });
    if let Err(error) = registered {
        eprintln!("warning: clicking a notification will not open {TITLE}: {error}");
    }
}

/// Shows the window and brings it to the front.
fn show_window(app: &AppHandle) {
    // A menu bar app is left out of the Dock and Cmd+Tab; while its window
    // is open it belongs in both.
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}
