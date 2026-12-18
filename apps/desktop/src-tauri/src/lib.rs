use icedog_core::adapters::AdapterEnv;
use icedog_core::error::CoreError;
use icedog_core::model::GraphSnapshot;
use icedog_core::ops::{self, ApplyReport, DoctorReport, ImportOutcome, UpdateOutcome};

fn map_err<T>(result: Result<T, CoreError>) -> Result<T, String> {
    result.map_err(|err| err.to_string())
}

#[tauri::command]
fn get_state_dir() -> String {
    icedog_core::state_dir().to_string_lossy().into_owned()
}

#[tauri::command]
fn open_state_dir(app: tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_path(icedog_core::state_dir().to_string_lossy().into_owned(), None::<String>)
        .map_err(|err| err.to_string())
}

#[tauri::command]
fn open_store_dir(app: tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let dir = icedog_core::state_dir().join("store");
    std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    app.opener()
        .open_path(dir.to_string_lossy().into_owned(), None::<String>)
        .map_err(|err| err.to_string())
}

#[tauri::command]
fn get_graph() -> Result<GraphSnapshot, String> {
    map_err(ops::get_graph(&AdapterEnv::current()))
}

#[tauri::command]
async fn import_package(
    source: String,
    name: Option<String>,
    path: Option<String>,
) -> Result<ImportOutcome, String> {
    tauri::async_runtime::spawn_blocking(move || {
        map_err(ops::import_package(
            &AdapterEnv::current(),
            &source,
            name,
            path,
        ))
    })
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
async fn check_package_update(package_name: String) -> Result<UpdateOutcome, String> {
    tauri::async_runtime::spawn_blocking(move || {
        map_err(ops::check_package_update(
            &AdapterEnv::current(),
            &package_name,
        ))
    })
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
fn create_config(name: String, package: String) -> Result<GraphSnapshot, String> {
    map_err(ops::create_config(&AdapterEnv::current(), &name, &package))
}

#[tauri::command]
fn set_config_enabled(name: String, enabled: bool) -> Result<GraphSnapshot, String> {
    map_err(ops::set_config_enabled(&AdapterEnv::current(), &name, enabled))
}

#[tauri::command]
fn rename_config(name: String, new_name: String) -> Result<GraphSnapshot, String> {
    map_err(ops::rename_config(&AdapterEnv::current(), &name, &new_name))
}

#[tauri::command]
fn set_config_skill_enabled(
    name: String,
    skill: String,
    enabled: bool,
) -> Result<GraphSnapshot, String> {
    map_err(ops::set_config_skill_enabled(
        &AdapterEnv::current(),
        &name,
        &skill,
        enabled,
    ))
}

#[tauri::command]
fn delete_config(name: String) -> Result<GraphSnapshot, String> {
    map_err(ops::delete_config(&AdapterEnv::current(), &name))
}

#[tauri::command]
fn delete_package(package: String) -> Result<GraphSnapshot, String> {
    map_err(ops::delete_package(&AdapterEnv::current(), &package))
}

#[tauri::command]
fn delete_agent(agent_id: String) -> Result<GraphSnapshot, String> {
    map_err(ops::delete_agent(&AdapterEnv::current(), &agent_id))
}

#[tauri::command]
fn bind_agent_config(agent_id: String, config: String) -> Result<GraphSnapshot, String> {
    map_err(ops::bind_agent_config(&AdapterEnv::current(), &agent_id, &config))
}

#[tauri::command]
fn unbind_agent_config(agent_id: String, config: String) -> Result<GraphSnapshot, String> {
    map_err(ops::unbind_agent_config(&AdapterEnv::current(), &agent_id, &config))
}

#[tauri::command]
fn add_project_agent(client: String, project: String) -> Result<GraphSnapshot, String> {
    map_err(ops::add_project_agent(&AdapterEnv::current(), &client, &project))
}

#[tauri::command]
fn apply_all() -> Result<ApplyReport, String> {
    map_err(ops::apply_all(&AdapterEnv::current()))
}

#[tauri::command]
fn doctor(fix: bool) -> Result<DoctorReport, String> {
    map_err(ops::doctor(&AdapterEnv::current(), fix))
}

#[tauri::command]
fn load_layout() -> Result<serde_json::Value, String> {
    map_err(ops::load_layout(&AdapterEnv::current()))
}

#[tauri::command]
fn save_layout(value: serde_json::Value) -> Result<(), String> {
    map_err(ops::save_layout(&AdapterEnv::current(), &value))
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
