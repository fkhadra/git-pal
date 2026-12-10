use std::{fmt::Debug, str::FromStr, sync::atomic::Ordering};
#[cfg(target_os = "macos")]
use std::{sync::Mutex, time::Duration};

use git_pal_settings::Theme;
use tauri::{
    AppHandle, Manager, WebviewUrl, WebviewWindow, WindowEvent, Wry,
    menu::{Menu, MenuBuilder},
    window::Color,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use git_pal_code_review::models::GetSavedReviewRequest;

use crate::core::{AppState, Event, emit_event};

#[cfg(target_os = "macos")]
pub use macos::*;

const MAIN_WINDOW_LABEL: &str = "Main";
const SETTINGS_WINDOW_LABEL: &str = "Settings";
const SETUP_WINDOW_LABEL: &str = "Setup";
const REVIEW_WINDOW_LABEL: &str = "Review";
pub const TRAY_ID: &str = "main";
pub const RUNNING_MENU_ID: &str = "running";
pub const WAITING_MENU_ID: &str = "waiting";
pub const PAUSE_MENU_ID: &str = "pause";
const PAUSE_SIGN: &str = "⏸";

#[cfg(not(target_os = "macos"))]
pub const TRAY_ICON: &str = "icons/tray.png";

#[cfg(target_os = "macos")]
mod macos {
    use super::*;

    pub const TRAY_ICON: &str = "icons/tray-template.png";
    pub const SPINNER_FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    pub const SPINNER_INTERVAL: Duration = Duration::from_millis(80);
    pub static TRAY_SPINNER: Mutex<Option<tauri::async_runtime::JoinHandle<()>>> = Mutex::new(None);
    pub static TRAY_COUNT: Mutex<Option<String>> = Mutex::new(None);
    pub const DOCK_WINDOWS: [&str; 2] = [REVIEW_WINDOW_LABEL, SETTINGS_WINDOW_LABEL];
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("unable to focus window '{label:}'. {err:}")]
    UnableToFocus { label: String, err: String },
    #[error("window not found '{label:}'. {err:}")]
    WindowNotFound { label: String, err: String },
    #[error("unable to check window '{label:}' visibility. {err:}")]
    UnableToCheckVisibility { label: String, err: String },
    #[error("unable to show window '{label:}'. {err:}")]
    UnableToShowWindow { label: String, err: String },
    #[error("unable to create window '{label:}'. {err:}")]
    UnableToCreateWindow { label: String, err: String },
    #[error("unable to hide window '{label:}'. {err:}")]
    UnableToHideWindow { label: String, err: String },
    #[error("unable to register global shortcut: {0}")]
    UnableToRegisterGlobalShortcut(String),
    #[error("unable to parse settings: {0}")]
    UnableToParse(#[from] serde_json::Error),
}

impl serde::Serialize for Error {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

type Result<T = ()> = std::result::Result<T, Error>;

pub fn show_app(app: &AppHandle) -> Result {
    // bro still doing setup
    if let Some(setup_window) = app.get_webview_window(SETUP_WINDOW_LABEL) {
        if !app.state::<AppState>().github_client.is_token_set() {
            return show_window(&setup_window);
        }

        // setup is done, the palette takes over
        if let Err(err) = setup_window.close() {
            log::error!("Failed to close setup window: {}", err);
        }
    }

    match app.get_webview_window(MAIN_WINDOW_LABEL) {
        Some(window) => show_window(&window),
        None => create_main_window(app),
    }
}

pub fn show_settings(app: &AppHandle) -> Result {
    match app.get_webview_window(SETTINGS_WINDOW_LABEL) {
        Some(window) => show_window(&window),
        None => create_window(
            app,
            WindowConfig {
                title: "Settings",
                current_view: "settings",
                url: "settings",
                label: SETTINGS_WINDOW_LABEL,
                width: 715.0,
                height: 720.0,
                resizable: false,
            },
        ),
    }
}

#[derive(Default)]
pub struct ReviewActivity {
    pub running: usize,
    /// In progress without a running agent
    pub waiting: usize,
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

/// Status lines on top while reviews run or wait, they open the reviews.
pub fn tray_menu(app: &AppHandle, activity: &ReviewActivity) -> tauri::Result<Menu<Wry>> {
    let mut builder = MenuBuilder::new(app);

    if activity.running > 0 {
        let label = format!(
            "{} agent review{} running",
            activity.running,
            plural(activity.running)
        );
        builder = builder.text(RUNNING_MENU_ID, label);
    }

    if activity.waiting > 0 {
        let label = format!(
            "{} review{} waiting on you",
            activity.waiting,
            plural(activity.waiting)
        );
        builder = builder.text(WAITING_MENU_ID, label);
    }

    if activity.running > 0 || activity.waiting > 0 {
        builder = builder.separator();
    }

    let pause_label = if is_auto_review_paused(app) {
        "Resume auto-review"
    } else {
        "Pause auto-review"
    };

    builder
        .text("show", "Show Git Pal")
        .separator()
        .text("reviews", "Reviews")
        .text(PAUSE_MENU_ID, pause_label)
        .text("settings", "Settings")
        .text("quit", "Quit Git Pal")
        .build()
}

fn is_auto_review_paused(app: &AppHandle) -> bool {
    app.state::<AppState>()
        .auto_review_paused
        .load(Ordering::Relaxed)
}

pub fn toggle_auto_review(app: &AppHandle) {
    let was_paused = app
        .state::<AppState>()
        .auto_review_paused
        .fetch_not(Ordering::Relaxed);

    if was_paused {
        log::info!("Auto review resumed");
    } else {
        log::info!("Auto review paused");
    }

    crate::commands::review::refresh_review_badge(app);
}

/// Waiting reviews as the tray title and the Dock badge, a running agent marks the tray icon.
pub fn show_review_activity(app: &AppHandle, activity: &ReviewActivity) {
    let label = (activity.waiting > 0).then(|| activity.waiting.to_string());

    // the pause sign takes the count's place in the tray only
    let title = if is_auto_review_paused(app) {
        Some(PAUSE_SIGN.to_string())
    } else {
        label.clone()
    };

    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        if let Err(err) = tray_menu(app, activity).and_then(|menu| tray.set_menu(Some(menu))) {
            log::warn!("Unable to set the tray menu: {}", err);
        }

        #[cfg(target_os = "macos")]
        spin_tray(tray, activity.running > 0, title);

        // Windows has no tray title
        #[cfg(not(target_os = "macos"))]
        if let Err(err) = tray.set_title(title.as_deref()) {
            log::warn!("Unable to set the tray title: {}", err);
        }
    }

    // app wide, any window sets it. Windows has no badge
    #[cfg(target_os = "macos")]
    if let Some(window) = app.get_webview_window(REVIEW_WINDOW_LABEL)
        && let Err(err) = window.set_badge_count(label.map(|_| activity.waiting as i64))
    {
        log::warn!("Unable to set the Dock badge: {}", err);
    }
}

#[cfg(target_os = "macos")]
fn spin_tray(tray: tauri::tray::TrayIcon, is_running: bool, count: Option<String>) {
    *TRAY_COUNT.lock().unwrap() = count.clone();
    let mut spinner = TRAY_SPINNER.lock().unwrap();

    if !is_running {
        if let Some(handle) = spinner.take() {
            handle.abort();
        }

        if let Err(err) = tray.set_title(count.as_deref()) {
            log::warn!("Unable to set the tray title: {}", err);
        }
        return;
    }

    if spinner.is_some() {
        return;
    }

    *spinner = Some(tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(SPINNER_INTERVAL);

        for frame in SPINNER_FRAMES.iter().cycle() {
            interval.tick().await;

            let title = match TRAY_COUNT.lock().unwrap().as_deref() {
                Some(count) => format!("{frame} {count}"),
                None => frame.to_string(),
            };

            if let Err(err) = tray.set_title(Some(title)) {
                log::warn!("Unable to spin the tray title: {}", err);
                return;
            }
        }
    }));
}

pub fn is_review_focused(app: &AppHandle) -> bool {
    app.get_webview_window(REVIEW_WINDOW_LABEL)
        .is_some_and(|window| window.is_focused().unwrap_or(false))
}

pub fn show_review(app: &AppHandle, target: Option<GetSavedReviewRequest>) -> Result {
    let Some(window) = app.get_webview_window(REVIEW_WINDOW_LABEL) else {
        // a new window misses the event, it takes the target once loaded
        *app.state::<AppState>().requested_review.lock().unwrap() = target;

        return create_window(
            app,
            WindowConfig {
                title: "Git Pal - Reviews",
                current_view: "review",
                url: "review",
                label: REVIEW_WINDOW_LABEL,
                width: 1400.0,
                height: 900.0,
                resizable: true,
            },
        );
    };

    if let Some(target) = target {
        emit_event(app, Event::ReviewSelected(target));
    }

    show_window(&window)
}

pub fn on_app_start(handle: &AppHandle) -> Result {
    let state = handle.state::<AppState>();

    match state.github_client.is_token_set() {
        true => {
            log::debug!("No need to do setup");
            create_main_window(handle)?
        }
        false => {
            log::debug!("should do setup");

            create_window(
                handle,
                WindowConfig {
                    title: "Welcome to Git Pal",
                    current_view: "setup",
                    url: "setup",
                    label: SETUP_WINDOW_LABEL,
                    width: 960.0,
                    height: 780.0,
                    resizable: false,
                },
            )?
        }
    };

    Ok(())
}

pub fn handle_setup_completed(app_handle: &AppHandle) {
    if let None = app_handle.get_webview_window(MAIN_WINDOW_LABEL) {
        if let Err(err) = create_main_window(app_handle) {
            log::error!("Failed to create main window after auth: {}", err)
        }
    }

    if let Some(setup_window) = app_handle.get_webview_window(SETUP_WINDOW_LABEL) {
        if let Err(err) = show_window(&setup_window) {
            log::error!("Failed to display setup window after auth: {}", err)
        }
        return;
    }

    if let Some(setting_window) = app_handle.get_webview_window(SETTINGS_WINDOW_LABEL) {
        if let Err(err) = show_window(&setting_window) {
            log::error!("Failed to display setting window after auth: {}", err)
        }
    }
}

pub fn show_window(w: &WebviewWindow) -> Result {
    if !w
        .is_visible()
        .map_err(|err| Error::UnableToCheckVisibility {
            label: w.label().to_string(),
            err: err.to_string(),
        })?
    {
        w.show().map_err(|err| Error::UnableToShowWindow {
            label: w.label().to_string(),
            err: err.to_string(),
        })?
    }

    w.set_focus().map_err(|err| Error::UnableToFocus {
        label: w.label().to_string(),
        err: err.to_string(),
    })?;

    Ok(())
}

pub fn create_main_window(handle: &AppHandle) -> Result {
    let window = tauri::WebviewWindowBuilder::new(
        handle,
        MAIN_WINDOW_LABEL,
        WebviewUrl::App("palette".into()),
    )
    .initialization_script(hydrate_global(handle, "palette")?)
    .title("Git Pal")
    .inner_size(800.0, 600.0)
    .transparent(true)
    .decorations(false)
    .resizable(false)
    .shadow(false)
    .visible(false)
    .always_on_top(true)
    .center()
    .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Throttle)
    .build()
    .map_err(|e| Error::UnableToCreateWindow {
        label: MAIN_WINDOW_LABEL.to_string(),
        err: e.to_string(),
    })?;

    #[cfg(target_os = "macos")]
    sync_activation_policy(handle, None);

    register_global_shortcut(handle)?;
    handle_window_events(window);

    Ok(())
}

fn handle_window_events(window: WebviewWindow) {
    let cw = window.clone();
    window.on_window_event(move |e| match e {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            if let Err(err) = cw.hide() {
                log::error!(
                    "On window close, {}",
                    Error::UnableToHideWindow {
                        label: MAIN_WINDOW_LABEL.to_string(),
                        err: err.to_string()
                    }
                )
            }
        }
        WindowEvent::Focused(focused) => {
            if !focused {
                if let Err(err) = cw.hide() {
                    log::error!(
                        "On window focus, {}",
                        Error::UnableToHideWindow {
                            label: MAIN_WINDOW_LABEL.to_string(),
                            err: err.to_string()
                        }
                    )
                }
            }
        }
        _ => {}
    });
}

struct WindowConfig<'a> {
    title: &'a str,
    current_view: &'a str,
    url: &'a str,
    label: &'a str,
    width: f64,
    height: f64,
    resizable: bool,
}

/// Mirrors `--body-bg` in style.css
const LIGHT_BG: Color = Color(0xfb, 0xfc, 0xfd, 0xff);
const DARK_BG: Color = Color(0x19, 0x19, 0x1c, 0xff);
const DRACULA_BG: Color = Color(0x28, 0x2a, 0x36, 0xff);
const CATPPUCCIN_MOCHA_BG: Color = Color(0x1e, 0x1e, 0x2e, 0xff);
const CATPPUCCIN_LATTE_BG: Color = Color(0xef, 0xf1, 0xf5, 0xff);
const ANDROMEDA_BG: Color = Color(0x23, 0x26, 0x2e, 0xff);

fn background_color(theme: &Theme, appearance: tauri::Theme) -> Color {
    match theme {
        Theme::System if appearance == tauri::Theme::Dark => DARK_BG,
        Theme::System | Theme::Light => LIGHT_BG,
        Theme::Dark | Theme::DeepPurple => DARK_BG,
        Theme::Dracula => DRACULA_BG,
        Theme::CatppuccinMocha => CATPPUCCIN_MOCHA_BG,
        Theme::CatppuccinLatte => CATPPUCCIN_LATTE_BG,
        Theme::Andromeda => ANDROMEDA_BG,
    }
}

fn create_window(handle: &AppHandle, config: WindowConfig) -> Result {
    let theme = handle.state::<AppState>().get_settings().theme;

    // themed before showing to prevent white flash
    // The title bar follows the OS whatever the theme
    let window =
        tauri::WebviewWindowBuilder::new(handle, config.label, WebviewUrl::App(config.url.into()))
            .title(config.title)
            .initialization_script(hydrate_global(handle, config.current_view)?)
            .inner_size(config.width, config.height)
            .resizable(config.resizable)
            .minimizable(false)
            .visible(false)
            .center()
            .build()
            .map_err(|e| Error::UnableToCreateWindow {
                label: config.label.to_string(),
                err: e.to_string(),
            })?;

    #[cfg(target_os = "macos")]
    if DOCK_WINDOWS.contains(&config.label) {
        sync_activation_policy(handle, None);

        let app = handle.clone();
        let label = config.label.to_string();
        window.on_window_event(move |e| {
            if let WindowEvent::Destroyed = e {
                sync_activation_policy(&app, Some(&label));
            }
        });
    }

    let appearance = window.theme().unwrap_or(tauri::Theme::Dark);

    if let Err(err) = window.set_background_color(Some(background_color(&theme, appearance))) {
        log::warn!(
            "Unable to set the {} window background: {}",
            config.label,
            err
        );
    }

    Ok(())
}

#[cfg(target_os = "macos")]
fn sync_activation_policy(app: &AppHandle, closing: Option<&str>) {
    let is_open = DOCK_WINDOWS
        .iter()
        .any(|label| Some(*label) != closing && app.get_webview_window(label).is_some());

    let policy = if is_open {
        tauri::ActivationPolicy::Regular
    } else {
        tauri::ActivationPolicy::Accessory
    };

    if let Err(err) = app.set_activation_policy(policy) {
        log::warn!("Unable to set the activation policy: {}", err);
    }

    // the Dock icon appears without the badge set while hidden
    if is_open {
        use crate::commands;

        commands::review::refresh_review_badge(app);
    }
}

fn register_global_shortcut(app_handle: &AppHandle) -> Result {
    let state = app_handle.state::<AppState>();
    let hotkey = match Shortcut::from_str(
        &state
            .setting_manager
            .lock()
            .unwrap()
            .settings
            .keybind
            .show_palette,
    ) {
        Ok(shortcut) => shortcut,
        Err(err) => {
            log::error!("failed to parse shortcut, using default one: {}", err);
            Shortcut::new(Some(Modifiers::SUPER), Code::KeyG)
        }
    };

    let shortcut_manager = app_handle.global_shortcut();
    let _ = shortcut_manager.unregister_all();

    shortcut_manager
        .on_shortcut(hotkey, move |app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                if let Err(err) = show_app(app) {
                    log::error!("Hotkey -> failed to show app. {}", err);
                }
            }
        })
        .map_err(|err| Error::UnableToRegisterGlobalShortcut(err.to_string()))?;

    Ok(())
}

fn hydrate_global(app_handle: &AppHandle, current_view: &str) -> Result<String> {
    let version = app_handle.package_info().version.to_string();
    let state = app_handle.state::<AppState>();
    let settings = serde_json::to_string(&state.get_settings())?;

    Ok(format!(
        r#"
        globalThis.currentView = "{}";
        globalThis.appVersion = "{}";
        globalThis.settings = {};
        "#,
        current_view, version, settings
    ))
}
