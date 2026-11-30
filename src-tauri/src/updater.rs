//! Checks the fork's release feed on demand and installs signed app updates.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri_plugin_updater::UpdaterExt;

use crate::error::{Error, Result};
use crate::model::{Operation, UpdateInfo, UpdateStep};
use crate::state::Orbit;

pub async fn check(orbit: &Arc<Orbit>) -> Result<Option<UpdateInfo>> {
    let _guard = orbit.begin(Operation::CheckingUpdate)?;
    orbit.state().pending_update = None;

    let has_key = orbit
        .app
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|config| config["pubkey"].as_str())
        .is_some_and(|key| !key.trim().is_empty());
    if !has_key {
        return Err(Error::UpdateNotInstalled);
    }

    let mut builder = orbit.app.updater_builder().timeout(Duration::from_secs(20));
    if let Some(proxy) = orbit.update_proxy()? {
        builder = builder.proxy(proxy);
    }
    let update = builder.build()?.check().await?;
    if update
        .as_ref()
        .is_some_and(|update| update.download_url.scheme() != "https")
    {
        return Err(tauri_plugin_updater::Error::InsecureTransportProtocol.into());
    }
    let info = update.as_ref().map(|update| UpdateInfo {
        version: update.version.clone(),
        notes: update.body.clone(),
    });
    orbit.state().pending_update = update;
    Ok(info)
}

pub async fn install(orbit: &Arc<Orbit>, version: &str) -> Result<()> {
    ensure_installed()?;
    let _guard = orbit.begin(progress(UpdateStep::Downloading, 0, None))?;
    let _sync = orbit.sync_lock.lock().await;
    let mut update = orbit
        .state()
        .pending_update
        .as_ref()
        .filter(|update| update.version == version)
        .cloned()
        .ok_or(Error::UpdateUnavailable)?;
    update.proxy = orbit.update_proxy()?;
    update.timeout = Some(Duration::from_secs(300));

    let mut downloaded = 0;
    let mut last_emit = Instant::now();
    let bytes = update
        .download(
            |chunk, total| {
                downloaded += chunk as u64;
                if last_emit.elapsed() >= Duration::from_millis(100) || Some(downloaded) == total {
                    orbit.set_operation(progress(UpdateStep::Downloading, downloaded, total));
                    last_emit = Instant::now();
                }
            },
            || orbit.set_operation(progress(UpdateStep::Verifying, 0, None)),
        )
        .await?;
    // Tauri validates the signed bytes before writing the new bundle or launching NSIS.
    orbit.set_operation(progress(UpdateStep::Installing, 0, None));
    tokio::task::spawn_blocking(move || update.install(bytes))
        .await
        .map_err(|err| Error::Invalid(err.to_string()))??;

    #[cfg(target_os = "macos")]
    {
        orbit.set_operation(progress(UpdateStep::Restarting, 0, None));
        orbit.app.restart();
    }
    #[cfg(not(target_os = "macos"))]
    Ok(())
}

fn progress(step: UpdateStep, downloaded: u64, total: Option<u64>) -> Operation {
    Operation::Updating {
        step,
        downloaded,
        total,
    }
}

fn ensure_installed() -> Result<()> {
    #[cfg(target_os = "macos")]
    if is_macos_bundle(&tauri::utils::platform::current_exe()?) {
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    if tauri::utils::platform::bundle_type() == Some(tauri::utils::config::BundleType::Nsis) {
        return Ok(());
    }
    Err(Error::UpdateNotInstalled)
}

#[cfg(target_os = "macos")]
pub(crate) fn is_macos_bundle(executable: &std::path::Path) -> bool {
    use std::path::Path;

    executable
        .parent()
        .filter(|path| path.ends_with("Contents/MacOS"))
        .and_then(Path::parent)
        .and_then(Path::parent)
        .and_then(Path::extension)
        .is_some_and(|extension| extension == "app")
}
