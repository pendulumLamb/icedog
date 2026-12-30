mod updates;
#[cfg(windows)]
mod window_signal;

use icydog_core::adapters::AdapterEnv;
use icydog_core::error::CoreError;
use icydog_core::model::GraphSnapshot;
use icydog_core::ops::{self, ApplyReport, DoctorReport, ImportOutcome, RestoreReport, UpdateOutcome};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

/// Run a blocking core operation off the main thread so filesystem, git and
/// lock waits never freeze the webview.
async fn run_blocking<T>(
    task: impl FnOnce() -> Result<T, CoreError> + Send + 'static,
) -> Result<T, String>
where
    T: Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || {
        task().map_err(|err| {
            tracing::warn!("command failed: {err}");
            err.to_string()
        })
    })
    .await
    .map_err(|err| {
        tracing::warn!("command panicked: {err}");
        err.to_string()
    })?
}

#[tauri::command]
fn desktop_platform() -> &'static str {
    std::env::consts::OS
}

#[tauri::command]
fn get_state_info() -> icydog_core::StateDirInfo {
    icydog_core::state_info()
}

#[tauri::command]
fn get_state_dir() -> String {
    icydog_core::state_dir().to_string_lossy().into_owned()
}

#[tauri::command]
async fn open_state_dir(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri_plugin_opener::OpenerExt;
        let dir = icydog_core::state_dir();
        std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
        app.opener()
            .open_path(dir.to_string_lossy().into_owned(), None::<String>)
            .map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
async fn open_store_dir(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri_plugin_opener::OpenerExt;
        let dir = icydog_core::state_dir().join("store");
        std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
        app.opener()
            .open_path(dir.to_string_lossy().into_owned(), None::<String>)
            .map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
async fn open_agent_dir(app: tauri::AppHandle, agent_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri_plugin_opener::OpenerExt;
        let dir = ops::agent_write_dir(&AdapterEnv::current(), &agent_id)
            .map_err(|err| err.to_string())?;
        std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
        app.opener()
            .open_path(dir, None::<String>)
            .map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| err.to_string())?
}

// Setup and the first webview request race. Share one startup check, and
// never wait for a client file or another process's state lock on the UI thread.
fn initialize_desktop() {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| match std::env::current_exe() {
        Ok(exe) => ops::maintain_self_mcp(&AdapterEnv::current(), &exe),
        Err(err) => tracing::warn!("self mcp registration skipped: {err}"),
    });
}

#[tauri::command]
async fn get_graph() -> Result<GraphSnapshot, String> {
    run_blocking(|| {
        initialize_desktop();
        ops::get_graph(&AdapterEnv::current())
    })
    .await
}

#[tauri::command]
async fn agent_plugins(agent_id: String) -> Result<icydog_core::plugins::AgentPlugins, String> {
    run_blocking(move || ops::agent_plugins(&AdapterEnv::current(), &agent_id)).await
}

#[tauri::command]
async fn set_agent_plugin_enabled(
    agent_id: String,
    plugin_id: String,
    enabled: bool,
) -> Result<icydog_core::plugins::AgentPlugins, String> {
    run_blocking(move || {
        ops::set_agent_plugin_enabled(&AdapterEnv::current(), &agent_id, &plugin_id, enabled)
    })
    .await
}

#[tauri::command]
async fn import_package(
    source: String,
    name: Option<String>,
    path: Option<String>,
) -> Result<ImportOutcome, String> {
    run_blocking(move || ops::import_package(&AdapterEnv::current(), &source, name, path)).await
}

#[tauri::command]
async fn check_package_update(package_name: String) -> Result<UpdateOutcome, String> {
    run_blocking(move || ops::check_package_update(&AdapterEnv::current(), &package_name)).await
}

#[tauri::command]
async fn create_config(name: String, package: String) -> Result<GraphSnapshot, String> {
    run_blocking(move || ops::create_config(&AdapterEnv::current(), &name, &package)).await
}

#[tauri::command]
async fn set_config_enabled(name: String, enabled: bool) -> Result<GraphSnapshot, String> {
    run_blocking(move || ops::set_config_enabled(&AdapterEnv::current(), &name, enabled)).await
}

#[tauri::command]
async fn rename_config(name: String, new_name: String) -> Result<GraphSnapshot, String> {
    run_blocking(move || ops::rename_config(&AdapterEnv::current(), &name, &new_name)).await
}

#[tauri::command]
async fn set_config_skill_enabled(
    name: String,
    skill: String,
    enabled: bool,
) -> Result<GraphSnapshot, String> {
    run_blocking(move || {
        ops::set_config_skill_enabled(&AdapterEnv::current(), &name, &skill, enabled)
    })
    .await
}

#[tauri::command]
async fn delete_config(name: String) -> Result<GraphSnapshot, String> {
    run_blocking(move || ops::delete_config(&AdapterEnv::current(), &name)).await
}

#[tauri::command]
async fn delete_package(package: String) -> Result<GraphSnapshot, String> {
    run_blocking(move || ops::delete_package(&AdapterEnv::current(), &package)).await
}

#[tauri::command]
async fn delete_agent(agent_id: String) -> Result<GraphSnapshot, String> {
    run_blocking(move || ops::delete_agent(&AdapterEnv::current(), &agent_id)).await
}

#[tauri::command]
async fn bind_agent_config(agent_id: String, config: String) -> Result<GraphSnapshot, String> {
    run_blocking(move || ops::bind_agent_config(&AdapterEnv::current(), &agent_id, &config)).await
}

#[tauri::command]
async fn unbind_agent_config(agent_id: String, config: String) -> Result<GraphSnapshot, String> {
    run_blocking(move || ops::unbind_agent_config(&AdapterEnv::current(), &agent_id, &config)).await
}

#[tauri::command]
async fn add_project_agent(project: String) -> Result<GraphSnapshot, String> {
    run_blocking(move || ops::add_project_agent(&AdapterEnv::current(), &project)).await
}

#[tauri::command]
async fn connect_config_to_project(
    config: String,
    project: String,
) -> Result<GraphSnapshot, String> {
    run_blocking(move || {
        ops::connect_config_to_project(&AdapterEnv::current(), &config, &project)
    })
    .await
}

#[tauri::command]
async fn apply_all() -> Result<ApplyReport, String> {
    run_blocking(|| ops::apply_all(&AdapterEnv::current())).await
}

#[tauri::command]
async fn doctor(fix: bool) -> Result<DoctorReport, String> {
    run_blocking(move || ops::doctor(&AdapterEnv::current(), fix)).await
}

#[tauri::command]
async fn restore_all() -> Result<RestoreReport, String> {
    run_blocking(|| ops::restore_all(&AdapterEnv::current())).await
}

// Serialize updates and uninstall cleanup, and block Quit during either operation.
static MAINTENANCE_ACTIVE: AtomicBool = AtomicBool::new(false);

#[tauri::command]
async fn prepare_uninstall(app: tauri::AppHandle) -> Result<(), String> {
    if MAINTENANCE_ACTIVE.swap(true, Ordering::AcqRel) {
        return Err("update or uninstall cleanup is already running".to_string());
    }
    let result = run_blocking(|| ops::prepare_uninstall(&AdapterEnv::current())).await;
    MAINTENANCE_ACTIVE.store(false, Ordering::Release);
    result?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
async fn load_layout() -> Result<serde_json::Value, String> {
    run_blocking(|| ops::load_layout(&AdapterEnv::current())).await
}

#[tauri::command]
async fn save_layout(value: serde_json::Value) -> Result<(), String> {
    run_blocking(move || ops::save_layout(&AdapterEnv::current(), &value)).await
}

#[tauri::command]
async fn read_logs(max_lines: Option<usize>) -> Result<Vec<String>, String> {
    let max_lines = max_lines.unwrap_or(500).min(2000);
    run_blocking(move || {
        Ok(icydog_core::logging::read_recent(
            &AdapterEnv::current().paths,
            max_lines,
        ))
    })
    .await
}

#[tauri::command]
async fn self_mcp_status() -> Result<Vec<icydog_core::adapters::SelfMcpStatus>, String> {
    run_blocking(|| {
        let exe = std::env::current_exe()?;
        Ok(ops::self_mcp_status(&AdapterEnv::current(), &exe))
    })
    .await
}

#[tauri::command]
async fn register_self_mcp(client: String) -> Result<Vec<icydog_core::adapters::SelfMcpStatus>, String> {
    run_blocking(move || {
        let exe = std::env::current_exe()?;
        ops::bind_self_mcp(&AdapterEnv::current(), &exe, &client)
    })
    .await
}

/// 轮询 `state.toml` 的修改时间与大小；CLI 或 `icydog mcp` 等其他进程改动状态后
/// 通知前端重新拉取快照。
fn spawn_state_watcher(app: tauri::AppHandle) {
    use tauri::Emitter;
    let state_file = AdapterEnv::current().paths.state_file();
    std::thread::spawn(move || {
        let fingerprint = || {
            std::fs::metadata(&state_file)
                .map(|meta| (meta.modified().ok(), meta.len()))
                .ok()
        };
        let mut last = fingerprint();
        loop {
            std::thread::sleep(std::time::Duration::from_millis(800));
            let current = fingerprint();
            if current != last {
                last = current;
                let _ = app.emit("state-changed", ());
            }
        }
    });
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

const TRAY_WIDTH: f64 = 280.0;
const TRAY_RADIUS: f64 = 12.0;
const TRAY_GAP: f64 = 6.0;
const SCREEN_MARGIN: f64 = 8.0;
/// The panel is rendered then sized before the window is shown, so its rounded
/// region is in place on the first visible frame.
static TRAY_PENDING_REVEAL: AtomicBool = AtomicBool::new(false);
static TRAY_ICON_RECT: std::sync::Mutex<Option<(f64, f64, f64, f64)>> =
    std::sync::Mutex::new(None);
/// When the panel hides because it lost focus (e.g. clicking the tray icon to
/// close it), the matching right-button-up arrives right after; ignore that
/// click so right-click toggles instead of reopening.
static TRAY_LAST_BLUR_HIDE: std::sync::Mutex<Option<std::time::Instant>> =
    std::sync::Mutex::new(None);

fn place_tray_window(window: &tauri::WebviewWindow, height: f64) {
    let height = height.clamp(96.0, 720.0);
    let rect = TRAY_ICON_RECT.lock().ok().and_then(|guard| *guard);
    let Some((rx, ry, rw, rh)) = rect else {
        let _ = window.set_size(tauri::LogicalSize::new(TRAY_WIDTH, height));
        return;
    };
    let center_x = rx + rw / 2.0;
    let center_y = ry + rh / 2.0;
    let monitors = window.available_monitors().unwrap_or_default();
    let monitor = monitors
        .iter()
        .find(|monitor| {
            let pos = monitor.position();
            let size = monitor.size();
            center_x >= pos.x as f64
                && center_x < pos.x as f64 + size.width as f64
                && center_y >= pos.y as f64
                && center_y < pos.y as f64 + size.height as f64
        })
        .or_else(|| monitors.first());
    let scale = monitor
        .map(|monitor| monitor.scale_factor())
        .unwrap_or_else(|| window.scale_factor().unwrap_or(1.0));
    let width_px = TRAY_WIDTH * scale;
    let height_px = height * scale;
    let mut left = center_x - width_px / 2.0;
    let mut top = ry - height_px - TRAY_GAP * scale;
    if let Some(monitor) = monitor {
        let work = monitor.work_area();
        let work_left = work.position.x as f64;
        let work_top = work.position.y as f64;
        let work_right = work_left + work.size.width as f64;
        let work_bottom = work_top + work.size.height as f64;
        let margin = SCREEN_MARGIN * scale;
        let min_x = work_left + margin;
        let max_x = (work_right - margin - width_px).max(min_x);
        left = left.clamp(min_x, max_x);
        let min_y = work_top + margin;
        let max_y = (work_bottom - margin - height_px).max(min_y);
        top = top.clamp(min_y, max_y);
    }
    let _ = window.set_size(tauri::LogicalSize::new(TRAY_WIDTH, height));
    set_round_window_region(window, width_px, height_px, TRAY_RADIUS * scale);
    let _ = window.set_position(tauri::PhysicalPosition::new(
        left.round() as i32,
        top.round() as i32,
    ));
}

fn show_tray_panel(
    app: &tauri::AppHandle,
    rect: tauri::Rect,
    position: tauri::PhysicalPosition<f64>,
) {
    let Some(window) = app.get_webview_window("tray") else {
        return;
    };
    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        return;
    }
    if let Ok(mut guard) = TRAY_LAST_BLUR_HIDE.lock() {
        if guard
            .take()
            .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(350))
        {
            return;
        }
    }
    let scale = window.scale_factor().unwrap_or(1.0);
    let pos = rect.position.to_physical::<f64>(scale);
    let size = rect.size.to_physical::<f64>(scale);
    let (rx, ry, rw, rh) = if size.width > 0.0 && size.height > 0.0 {
        (pos.x, pos.y, size.width, size.height)
    } else {
        (
            position.x - 12.0 * scale,
            position.y - 12.0 * scale,
            24.0 * scale,
            24.0 * scale,
        )
    };
    if let Ok(mut guard) = TRAY_ICON_RECT.lock() {
        *guard = Some((rx, ry, rw, rh));
    }
    TRAY_PENDING_REVEAL.store(true, Ordering::Release);
    let _ = app.emit_to("tray", "tray-shown", ());
}

fn hide_tray_window(app: &tauri::AppHandle) {
    TRAY_PENDING_REVEAL.store(false, Ordering::Release);
    if let Some(tray) = app.get_webview_window("tray") {
        let _ = tray.hide();
    }
}

#[tauri::command]
fn tray_open_agent(app: tauri::AppHandle, node_id: String) {
    hide_tray_window(&app);
    show_main_window(&app);
    let _ = app.emit("open-agent", node_id);
}

#[tauri::command]
fn tray_show_main(app: tauri::AppHandle) {
    hide_tray_window(&app);
    show_main_window(&app);
}

#[tauri::command]
fn tray_close(app: tauri::AppHandle) {
    hide_tray_window(&app);
}

#[tauri::command]
fn tray_quit(app: tauri::AppHandle) {
    app.exit(0);
}

#[tauri::command]
fn tray_resize(app: tauri::AppHandle, height: f64) {
    if let Some(tray) = app.get_webview_window("tray") {
        place_tray_window(&tray, height);
        if TRAY_PENDING_REVEAL.swap(false, Ordering::AcqRel) {
            let _ = tray.show();
            let _ = tray.set_focus();
        }
    }
}

#[cfg(target_os = "windows")]
fn set_round_window_region(window: &tauri::WebviewWindow, width: f64, height: f64, radius: f64) {
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateRoundRectRgn(
            left: i32,
            top: i32,
            right: i32,
            bottom: i32,
            width: i32,
            height: i32,
        ) -> isize;
        fn DeleteObject(object: isize) -> i32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetWindowRgn(hwnd: isize, region: isize, redraw: i32) -> i32;
    }
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let width = width.round() as i32;
    let height = height.round() as i32;
    let diameter = (radius * 2.0).round() as i32;
    unsafe {
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter);
        if region != 0 && SetWindowRgn(hwnd.0 as isize, region, 1) == 0 {
            DeleteObject(region);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn set_round_window_region(_window: &tauri::WebviewWindow, _width: f64, _height: f64, _radius: f64) {}

/// macOS only: a minimal app menu so Cmd+C/V/X/A/Z and Cmd+Q work in the
/// webview (without an Edit menu WKWebView ignores the standard shortcuts).
#[cfg(target_os = "macos")]
fn setup_macos_menu(app: &mut tauri::App) -> tauri::Result<()> {
    use tauri::menu::{MenuBuilder, SubmenuBuilder};
    let app_menu = SubmenuBuilder::new(app, "icydog")
        .about(None)
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .quit()
        .build()?;
    let edit_menu = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    let window_menu = SubmenuBuilder::new(app, "Window")
        .minimize()
        .maximize()
        .fullscreen()
        .separator()
        .close_window()
        .build()?;
    let menu = MenuBuilder::new(app)
        .items(&[&app_menu, &edit_menu, &window_menu])
        .build()?;
    app.set_menu(menu)?;
    Ok(())
}

fn setup_tray(app: &mut tauri::App) -> tauri::Result<()> {
    let window = app.get_webview_window("main").expect("main window");
    let tray_window = WebviewWindowBuilder::new(
        // 托盘面板复用同一个前端入口，通过 query 参数挂载 TrayPanel。
        app,
        "tray",
        WebviewUrl::App("index.html?view=tray".into()),
    )
    .title("icydog")
    .inner_size(TRAY_WIDTH, 300.0)
    .decorations(false)
    .transparent(true)
    .resizable(false)
    .skip_taskbar(true)
    .always_on_top(true)
    .shadow(false)
    .visible(false)
    .focused(false)
    .build()?;
    let hide_on_blur = tray_window.clone();
    tray_window.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event && hide_on_blur.is_visible().unwrap_or(false) {
            if let Ok(mut guard) = TRAY_LAST_BLUR_HIDE.lock() {
                *guard = Some(std::time::Instant::now());
            }
            hide_tray_window(hide_on_blur.app_handle());
        }
    });

    let icon = app
        .default_window_icon()
        .cloned()
        .expect("default window icon");
    TrayIconBuilder::with_id("main")
        .icon(icon)
        .tooltip("icydog")
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button,
                button_state: MouseButtonState::Up,
                position,
                rect,
                ..
            } = event
            {
                match button {
                    MouseButton::Left => {
                        // macOS menu bar convention: click the icon for the panel.
                        #[cfg(target_os = "macos")]
                        show_tray_panel(tray.app_handle(), rect, position);
                        #[cfg(not(target_os = "macos"))]
                        show_main_window(tray.app_handle());
                    }
                    MouseButton::Right => show_tray_panel(tray.app_handle(), rect, position),
                    _ => {}
                }
            }
        })
        .build(app)?;

    // Only hide on close when a tray actually exists to reopen the window.
    let hide_on_close = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            if !MAINTENANCE_ACTIVE.load(Ordering::Acquire) {
                let _ = hide_on_close.hide();
            }
        }
    });
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let env = AdapterEnv::current();
    // This entry point is GUI-only. MCP workers and uninstall cleanup run
    // independently, even while the main window is hidden in the tray.
    #[cfg(windows)]
    let Some(signal) = window_signal::claim(&env.paths.root).transpose() else {
        return;
    };
    icydog_core::logging::clear(&env.paths);
    icydog_core::logging::init(&env.paths);
    tracing::info!("icydog desktop started");
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            setup_macos_menu(app)?;
            #[cfg(windows)]
            {
                show_main_window(app.handle());
                match signal {
                    Ok(signal) => signal.listen(app.handle().clone()),
                    Err(err) => tracing::warn!("window activation unavailable: {err}"),
                }
            }
            if let Err(err) = setup_tray(app) {
                tracing::warn!("tray unavailable: {err}");
                if let Some(tray) = app.get_webview_window("tray") {
                    let _ = tray.destroy();
                }
            }
            tauri::async_runtime::spawn_blocking(initialize_desktop);
            spawn_state_watcher(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            desktop_platform,
            get_state_dir,
            get_state_info,
            open_state_dir,
            open_store_dir,
            open_agent_dir,
            tray_open_agent,
            tray_show_main,
            tray_close,
            tray_quit,
            tray_resize,
            get_graph,
            agent_plugins,
            set_agent_plugin_enabled,
            import_package,
            check_package_update,
            create_config,
            set_config_enabled,
            rename_config,
            set_config_skill_enabled,
            delete_config,
            delete_package,
            delete_agent,
            bind_agent_config,
            unbind_agent_config,
            add_project_agent,
            connect_config_to_project,
            apply_all,
            doctor,
            restore_all,
            updates::check_desktop_update,
            updates::install_desktop_update,
            prepare_uninstall,
            load_layout,
            save_layout,
            read_logs,
            self_mcp_status,
            register_self_mcp,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, _event| {
            if let tauri::RunEvent::ExitRequested { api, .. } = &_event
                && MAINTENANCE_ACTIVE.load(Ordering::Acquire)
            {
                api.prevent_exit();
            }
            // Clicking the dock icon while the main window is hidden should
            // bring it back (closing the window only hides it).
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                show_main_window(_app);
            }
        });
}
