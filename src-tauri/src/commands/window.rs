use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

/// Open the standalone packet inspector window, or focus it if it already
/// exists. Async so the webview is built off the main thread.
#[tauri::command]
pub async fn open_inspector_window(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("inspector") {
        if window.is_minimized().unwrap_or(false) {
            window.unminimize().map_err(|e| e.to_string())?;
        }
        window.set_focus().map_err(|e| e.to_string())?;
        return Ok(());
    }

    WebviewWindowBuilder::new(&app, "inspector", WebviewUrl::App("index.html".into()))
        .title("packet inspector")
        .inner_size(900.0, 640.0)
        .min_inner_size(600.0, 400.0)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}
