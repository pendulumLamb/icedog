use super::MAINTENANCE_ACTIVE;
use std::{sync::atomic::Ordering, time::Duration};
use tauri::AppHandle;
use tauri_plugin_updater::{Update, UpdaterExt};

const CHECK_FAILED: &str = "Could not check for updates. Check your connection and try again.";
const CHANGED: &str = "The available version changed. Check for updates again.";
const INSTALL_FAILED: &str = "Update download, verification or installation failed. Try again or use the official installer.";

fn trusted_asset(os: &str, version: &str, url: &str) -> bool {
    let suffix = match os {
        "windows" => "x64-setup.exe",
        "macos" => "universal.app.tar.gz",
        _ => return false,
    };
    version.split('.').count() == 3
        && version
            .split('.')
            .all(|n| n.parse::<u32>().is_ok_and(|v| v.to_string() == n))
        && url
            == format!(
                "https://icydog-downloads.wylong.uno/download/v{version}/icydog_{version}_{suffix}"
            )
}

async fn latest(app: &AppHandle) -> Result<Option<Update>, String> {
    if cfg!(debug_assertions) || !cfg!(any(target_os = "windows", target_os = "macos")) {
        return Ok(None);
    }
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| CHECK_FAILED)?;
    let update = updater.check().await.map_err(|_| CHECK_FAILED)?;
    if let Some(candidate) = &update
        && (candidate.signature.trim().is_empty()
            || !trusted_asset(
                std::env::consts::OS,
                &candidate.version,
                candidate.download_url.as_str(),
            ))
    {
        return Err(CHECK_FAILED.into());
    }
    Ok(update)
}

#[tauri::command]
pub async fn check_desktop_update(app: AppHandle) -> Result<Option<String>, String> {
    Ok(latest(&app).await?.map(|update| update.version))
}

#[tauri::command]
pub async fn install_desktop_update(app: AppHandle, version: String) -> Result<(), String> {
    if MAINTENANCE_ACTIVE.swap(true, Ordering::AcqRel) {
        return Err("update or uninstall cleanup is already running".into());
    }
    let result = install(&app, &version).await;
    MAINTENANCE_ACTIVE.store(false, Ordering::Release);
    result?;
    // The Windows installer relaunches icydog. macOS needs an explicit restart.
    #[cfg(target_os = "macos")]
    app.restart();
    #[cfg(not(target_os = "macos"))]
    Ok(())
}

async fn install(app: &AppHandle, requested: &str) -> Result<(), String> {
    // Never accept a URL, signature, or update object from the webview.
    let mut update = latest(app)
        .await?
        .filter(|u| u.version == requested)
        .ok_or(CHANGED)?;
    update.timeout = Some(Duration::from_secs(180));
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|_| INSTALL_FAILED.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_assets_match_version_platform_and_origin() {
        let win = "https://icydog-downloads.wylong.uno/download/v1.2.3/icydog_1.2.3_x64-setup.exe";
        let mac = win.replace("x64-setup.exe", "universal.app.tar.gz");
        assert!(trusted_asset("windows", "1.2.3", win));
        assert!(trusted_asset("macos", "1.2.3", &mac));
        assert!(!trusted_asset("macos", "1.2.3", win));
        assert!(!trusted_asset("windows", "1.2.4", win));
        assert!(!trusted_asset(
            "windows",
            "1.2.3",
            &win.replace("https:", "http:")
        ));
        for invalid in ["1.2.3-rc", "1.2", "1.2.3.4", "1.02.3", "../other"] {
            assert!(!trusted_asset(
                "windows",
                invalid,
                &win.replace("1.2.3", invalid)
            ));
        }
    }

    #[test]
    fn updater_requires_a_version_bound_signature() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let updater = &config["plugins"]["updater"];
        assert_eq!(updater["requireSignedVersion"], true);
        assert_eq!(
            updater["endpoints"],
            serde_json::json!(["https://icydog-downloads.wylong.uno/latest.json"])
        );
    }
}
