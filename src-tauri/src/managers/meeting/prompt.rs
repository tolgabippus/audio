//! The small window that asks whether to record a call Handy noticed. It
//! floats in the top-right corner and, on macOS, never takes the focus from
//! the call.

use log::{debug, error};
use tauri::{AppHandle, Manager, WebviewUrl};

pub const PROMPT_LABEL: &str = "meeting_prompt";
const PROMPT_URL: &str = "src/meeting-prompt/index.html";
const WIDTH: f64 = 360.0;
const HEIGHT: f64 = 124.0;
/// From the screen's right edge.
const MARGIN: f64 = 16.0;
/// Below the menu bar.
const TOP: f64 = 40.0;

#[cfg(target_os = "macos")]
use tauri_nspanel::{tauri_panel, CollectionBehavior, PanelBuilder, PanelLevel, StyleMask};

#[cfg(target_os = "macos")]
tauri_panel! {
    panel!(MeetingPromptPanel {
        config: {
            // Its buttons have to take a click.
            can_become_key_window: true,
            is_floating_panel: true
        }
    })
}

/// Top-right of the main screen, in logical points.
fn position(app: &AppHandle) -> (f64, f64) {
    match app.primary_monitor() {
        Ok(Some(monitor)) => {
            let scale = monitor.scale_factor();
            let origin = monitor.position().to_logical::<f64>(scale);
            let size = monitor.size().to_logical::<f64>(scale);
            (origin.x + size.width - WIDTH - MARGIN, origin.y + TOP)
        }
        _ => (MARGIN, TOP),
    }
}

/// Creates the window, hidden. Called once at startup.
#[cfg(target_os = "macos")]
pub fn create(app: &AppHandle) {
    let (x, y) = position(app);
    match PanelBuilder::<_, MeetingPromptPanel>::new(app, PROMPT_LABEL)
        .url(WebviewUrl::App(PROMPT_URL.into()))
        .title("Meeting")
        .position(tauri::Position::Logical(tauri::LogicalPosition { x, y }))
        .level(PanelLevel::Status)
        .size(tauri::Size::Logical(tauri::LogicalSize {
            width: WIDTH,
            height: HEIGHT,
        }))
        .has_shadow(false)
        .transparent(true)
        .no_activate(true)
        .corner_radius(0.0)
        .style_mask(StyleMask::empty().borderless().nonactivating_panel())
        .with_window(|w| w.decorations(false).transparent(true))
        .collection_behavior(
            CollectionBehavior::new()
                .can_join_all_spaces()
                .full_screen_auxiliary(),
        )
        .build()
    {
        Ok(panel) => panel.hide(),
        Err(e) => error!("Failed to create the meeting prompt: {e}"),
    }
}

/// Creates the window, hidden. Called once at startup.
#[cfg(not(target_os = "macos"))]
pub fn create(app: &AppHandle) {
    let (x, y) = position(app);
    if let Err(e) =
        tauri::WebviewWindowBuilder::new(app, PROMPT_LABEL, WebviewUrl::App(PROMPT_URL.into()))
            .title("Meeting")
            .position(x, y)
            .inner_size(WIDTH, HEIGHT)
            .resizable(false)
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false)
            .visible(false)
            .build()
    {
        error!("Failed to create the meeting prompt: {e}");
    }
}

pub fn show(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(window) = handle.get_webview_window(PROMPT_LABEL) else {
            debug!("No meeting prompt window to show");
            return;
        };
        let (x, y) = position(&handle);
        let _ = window.set_position(tauri::Position::Logical(tauri::LogicalPosition { x, y }));
        let _ = window.show();
    });
}

pub fn hide(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = handle.get_webview_window(PROMPT_LABEL) {
            let _ = window.hide();
        }
    });
}
