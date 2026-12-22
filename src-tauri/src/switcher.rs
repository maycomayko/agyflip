//! Switching Antigravity to another account, plus plain stop and restart.
//!
//! Switch order: mint a fresh token for the target first (nothing is touched
//! if Google refuses), save the current sign-in back to its account, stop
//! every Antigravity process, write the credential, verify it, relaunch. If
//! writing or verifying fails, the previous credential is restored; once the
//! new one is verified the switch stands even if the relaunch fails.

use std::sync::Arc;

use crate::antigravity::credential::Bundle;
use crate::antigravity::install::Install;
use crate::antigravity::{live, process};
use crate::error::{Error, Result};
use crate::google::oauth;
use crate::model::{Operation, QuotaState, SwitchStep};
use crate::registry;
use crate::state::Orbit;
use crate::{scheduler, vault};

pub async fn switch(orbit: &Arc<Orbit>, target_id: &str) -> Result<()> {
    let step = |step| Operation::Switching {
        target_id: target_id.to_owned(),
        step,
    };
    let guard = orbit.begin(step(SwitchStep::Preparing))?;
    let sync = orbit.sync_lock.lock().await;
    let install = orbit.install()?;
    if orbit.state().registry.get(target_id).is_none() {
        return Err(Error::AccountNotFound);
    }
    let sign_in_error = |err: &Error| orbit.update(|state| state.sign_in_error(err));
    let session = live::read(&install).inspect_err(sign_in_error)?;
    let writer = session.writer_id()?;
    let refresh_token = vault::get(target_id)?.ok_or(Error::AccountNotFound)?;
    let http = orbit.http()?;
    let client = orbit.oauth_client().await?;
    let grant = match oauth::refresh(&http, &client, &refresh_token).await {
        Err(Error::TokenRevoked) => {
            orbit.update(|state| {
                state
                    .quotas
                    .insert(target_id.to_owned(), QuotaState::Reauth)
            });
            return Err(Error::TokenRevoked);
        }
        other => other?,
    };

    let target = oauth::profile(&http, &grant.access_token, grant.id_token.as_deref()).await?;
    if target.id != target_id {
        return Err(Error::VerifyFailed);
    }

    let current_grant = grant.refresh_token.as_deref().unwrap_or(&refresh_token);
    let mut bundle = Bundle::from_grant(&grant, current_grant, &target)?;
    if bundle
        .claims()
        .is_some_and(|claims| claims.sub != target_id)
    {
        return Err(Error::VerifyFailed);
    }
    if let Some(writer) = writer {
        bundle.set_unified_writer(writer);
    }
    save_back(orbit, &http, session.bundle.as_ref()).await?;
    if current_grant != refresh_token {
        vault::set(target_id, current_grant)?;
    }

    // 授权和身份查询可能需要一段时间。关闭应用前再次确认其他客户端没有切号。
    if session.is_unified() {
        let latest = live::read(&install).inspect_err(sign_in_error)?;
        if !session.same_sign_in(&latest).inspect_err(sign_in_error)? {
            sign_in_error(&Error::CredentialConflict);
            return Err(Error::CredentialConflict);
        }
    }
    orbit.set_operation(step(SwitchStep::Closing));
    process::stop_all(Some(&install)).await?;

    orbit.set_operation(step(SwitchStep::Writing));
    if let Err(err) = session.replace(&install, &bundle) {
        sign_in_error(&err);
        if !matches!(err, Error::RollbackFailed) {
            let _ = process::launch(&install).await;
        }
        return Err(err);
    }
    orbit.set_operation(step(SwitchStep::Launching));
    if let Err(err) = process::launch(&install).await {
        log::warn!("could not confirm Antigravity startup after writing the credential: {err}");
        orbit.refresh_status();
        orbit.update(|state| state.identity_stale = state.active_id.is_some());
        return Err(err.after_switch());
    }
    let fingerprint = verify_reopened_session(&install, &session, &http, &bundle, target_id)
        .await
        .inspect_err(sign_in_error)
        .map_err(|_| Error::SignInUnconfirmed)?;
    orbit
        .tokens
        .put(target_id, grant.access_token, grant.expires_in);
    orbit.update(|state| {
        state.storage_conflict = false;
        state.active_id = Some(target_id.to_owned());
        state.identity_stale = false;
        if let Err(err) = state.registry.set_live_fingerprint(fingerprint) {
            log::warn!("Antigravity reopened; could not save local account bookkeeping: {err}");
        }
    });
    log::info!("Antigravity reopened and its saved sign-in matched the target");
    drop(sync);
    drop(guard);
    let orbit = orbit.clone();
    tauri::async_runtime::spawn(async move { scheduler::tick(&orbit).await });
    Ok(())
}

async fn verify_reopened_session(
    install: &Install,
    previous: &live::Session,
    http: &reqwest::Client,
    target: &Bundle,
    target_id: &str,
) -> Result<String> {
    if previous.is_unified() && !process::wait_for_language_server(install).await {
        return Err(Error::SignInUnconfirmed);
    }
    let read = || {
        let install = install.clone();
        tokio::task::spawn_blocking(move || live::read(&install))
    };
    let mut reopened = read().await.map_err(|_| Error::SignInUnconfirmed)??;
    if !previous.same_layout(&reopened) {
        return Err(Error::CredentialConflict);
    }
    if previous.is_unified() {
        // 后台进程刚出现时读到的可能仍是我们写入的值。再读一次，检查启动期间的回写。
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let settled = read().await.map_err(|_| Error::SignInUnconfirmed)??;
        if !reopened.same_sign_in(&settled)? {
            return Err(Error::CredentialConflict);
        }
        reopened = settled;
    }
    verify_saved_accounts(http, reopened.credentials(), target, target_id)
        .await
        .ok_or(Error::SignInUnconfirmed)
}

async fn verify_saved_accounts<'a>(
    http: &reqwest::Client,
    credentials: impl Iterator<Item = &'a Bundle>,
    target: &Bundle,
    target_id: &str,
) -> Option<String> {
    // 客户端启动后可能刷新了某一份凭据。逐份核对身份，不能只确认刚写过的钥匙串。
    let mut fingerprint = None;
    for saved in credentials {
        fingerprint = Some(verify_identity(http, saved, target, target_id).await?);
    }
    fingerprint
}

async fn verify_identity(
    http: &reqwest::Client,
    live: &Bundle,
    target: &Bundle,
    target_id: &str,
) -> Option<String> {
    let claims = live.claims();
    let emails = [
        live.id_token_email.as_deref(),
        claims.as_ref().and_then(|c| c.email.as_deref()),
    ];
    if target.id_token_email.as_deref().is_some_and(|expected| {
        emails
            .into_iter()
            .flatten()
            .any(|actual| !actual.eq_ignore_ascii_case(expected))
    }) || claims.is_some_and(|claims| claims.sub != target_id)
    {
        return None;
    }
    let token = live.token.refresh_token.as_str();
    if token.is_empty() {
        return None;
    }
    let same_grant =
        token == target.token.refresh_token && live.token.access_token == target.token.access_token;
    if same_grant || live.profile(http).await.ok()?.id == target_id {
        Some(registry::fingerprint(token))
    } else {
        None
    }
}

/// Antigravity may hold a newer refresh token for the account it is signed
/// in with (for example after signing in again inside the IDE). Keep it.
async fn save_back(orbit: &Orbit, http: &reqwest::Client, previous: Option<&Bundle>) -> Result<()> {
    let Some(bundle) = previous.filter(|bundle| !bundle.token.refresh_token.is_empty()) else {
        return Ok(());
    };
    let profile = match bundle.profile(http).await {
        Ok(profile) => profile,
        Err(error) => {
            log::warn!("could not identify the outgoing Antigravity sign-in: {error}");
            return Ok(());
        }
    };
    if orbit.state().registry.get(&profile.id).is_none() {
        return Ok(());
    }
    vault::set(&profile.id, &bundle.token.refresh_token)
}

pub async fn stop(orbit: &Arc<Orbit>) -> Result<()> {
    let _guard = orbit.begin(Operation::Stopping)?;
    let install = orbit.install().ok();
    let result = process::stop_all(install.as_ref()).await;
    orbit.refresh_status();
    result
}

pub async fn restart(orbit: &Arc<Orbit>) -> Result<()> {
    let _guard = orbit.begin(Operation::Restarting)?;
    let install = orbit.install()?;
    process::stop_all(Some(&install)).await?;
    let result = process::launch(&install).await;
    orbit.refresh_status();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn matching_refresh_token_cannot_override_conflicting_identity() {
        let target = Bundle::decode(r#"{"token":{"access_token":"","refresh_token":"test"},"id_token_email":"target@example.invalid"}"#).unwrap();
        let http = reqwest::Client::new();
        let mut stored = target.clone();
        assert!(
            verify_identity(&http, &stored, &target, "target")
                .await
                .is_some()
        );
        stored.id_token_email = Some("other@example.invalid".into());
        assert!(
            verify_identity(&http, &stored, &target, "target")
                .await
                .is_none()
        );
    }

    #[tokio::test]
    async fn every_copy_must_match_the_reopened_account() {
        use base64::Engine;
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let http = reqwest::Client::new();
        let target = Bundle::decode(r#"{"token":{"access_token":"access","refresh_token":"refresh"},"id_token_email":"target@example.invalid"}"#).unwrap();
        assert!(
            verify_saved_accounts(&http, [&target, &target].into_iter(), &target, "target")
                .await
                .is_some()
        );
        for claims in [
            r#"{"sub":"other"}"#,
            r#"{"sub":"target","email":"other@example.invalid"}"#,
        ] {
            let mut stale = target.clone();
            stale.id_token = Some(format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims)));
            assert!(
                verify_saved_accounts(&http, [&target, &stale].into_iter(), &target, "target")
                    .await
                    .is_none()
            );
        }
    }
}
