use icedog_core::adapters::AdapterEnv;
use icedog_core::error::CoreError;
use icedog_core::model::GraphSnapshot;
use icedog_core::ops::{self, ApplyReport, DoctorReport, ImportOutcome, UpdateOutcome};

/// Run a blocking core operation off the main thread so filesystem, git and
/// lock waits never freeze the webview.
async fn run_blocking<T>(
    task: impl FnOnce() -> Result<T, CoreError> + Send + 'static,
) -> Result<T, String>
where
    T: Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || task().map_err(|err| err.to_string()))
        .await
        .map_err(|err| err.to_string())?
}

#[tauri::command]
fn get_state_dir() -> String {
    icedog_core::state_dir().to_string_lossy().into_owned()
}

#[tauri::command]
async fn open_state_dir(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri_plugin_opener::OpenerExt;
        let dir = icedog_core::state_dir();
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
        let dir = icedog_core::state_dir().join("store");
        std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
        app.opener()
            .open_path(dir.to_string_lossy().into_owned(), None::<String>)
            .map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
async fn get_graph() -> Result<GraphSnapshot, String> {
    run_blocking(|| ops::get_graph(&AdapterEnv::current())).await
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
async fn add_project_agent(client: String, project: String) -> Result<GraphSnapshot, String> {
    run_blocking(move || ops::add_project_agent(&AdapterEnv::current(), &client, &project)).await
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
async fn load_layout() -> Result<serde_json::Value, String> {
    run_blocking(|| ops::load_layout(&AdapterEnv::current())).await
}

#[tauri::command]
async fn save_layout(value: serde_json::Value) -> Result<(), String> {
    run_blocking(move || ops::save_layout(&AdapterEnv::current(), &value)).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            get_state_dir,
            open_state_dir,
            open_store_dir,
            get_graph,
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
            apply_all,
            doctor,
            load_layout,
            save_layout,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
