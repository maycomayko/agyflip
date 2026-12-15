//! Antigravity account sign-in, re-authorization, removal and live adoption.

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::oneshot;

use crate::antigravity::live;
use crate::error::{Error, Result};
use crate::google::loopback::Loopback;
use crate::google::oauth::{self, Pkce, Profile};
use crate::model::{Operation, QuotaState};
use crate::provider::Provider;
use crate::registry::{self, Account};
use crate::state::Orbit;
use crate::{quota, shell, vault};

const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Runs the browser sign-in and stores the account. Signing in to an account
/// that is already listed renews its authorization. Returns the account id.
pub async fn add(orbit: &Arc<Orbit>) -> Result<String> {
    let guard = orbit.begin(Operation::Adding {
        can_copy_link: false,
    })?;
    let sync = orbit.sync_lock.lock().await;
    let http = orbit.http()?;
    let client = orbit.oauth_client().await?;
    let loopback = Loopback::bind().await?;
    let redirect_uri = loopback.redirect_uri.clone();
    let pkce = Pkce::new()?;
    let state = oauth::random_token(24)?;
    let url = oauth::authorization_url(&client.id, &redirect_uri, &state, &pkce.challenge);
    let (cancel_tx, cancel_rx) = oneshot::channel();
    orbit.set_pending_auth(cancel_tx, Some(url.clone()));
    if orbit.app.opener().open_url(url, None::<&str>).is_err() {
        log::warn!("could not open the browser; use Copy sign-in link to continue");
        shell::show(&orbit.app);
    }
    let code = tokio::select! {
        code = loopback.wait_for_code(&state) => code,
        _ = cancel_rx => Err(Error::OAuthCancelled),
        _ = tokio::time::sleep(SIGN_IN_TIMEOUT) => Err(Error::OAuthTimeout),
    }?;
    // Retire the link before token exchange so it cannot be copied after use.
    orbit.cancel_pending_auth();

    let grant = oauth::exchange_code(&http, &client, &code, &pkce.verifier, &redirect_uri).await?;
    let refresh_token = grant
        .refresh_token
        .clone()
        .ok_or_else(|| Error::Invalid("Google returned no refresh token".into()))?;
    let profile = oauth::profile(&http, &grant.access_token, grant.id_token.as_deref()).await?;
    vault::set(&profile.id, &refresh_token)?;
    orbit
        .tokens
        .put(&profile.id, grant.access_token, grant.expires_in);
    orbit.update(|state| -> Result<()> {
        state.registry.upsert(account_from(&profile))?;
        if matches!(state.quotas.get(&profile.id), Some(QuotaState::Reauth)) {
            state.quotas.remove(&profile.id);
        }
        Ok(())
    })?;
    log::info!("account added");

    drop(guard);
    shell::show(&orbit.app);
    quota::refresh_one(orbit, &profile.id).await;
    drop(sync);
    Ok(profile.id)
}

pub fn cancel_add(orbit: &Orbit) {
    orbit.cancel_pending_auth();
}

pub fn copy_sign_in_link(orbit: &Orbit) -> Result<()> {
    orbit
        .app
        .clipboard()
        .write_text(orbit.sign_in_url()?)
        .map_err(|_| Error::Invalid("could not copy the sign-in link".into()))
}

/// Forgets the account. Antigravity stays signed in if it was the active one.
pub async fn remove(orbit: &Arc<Orbit>, account_id: &str) -> Result<()> {
    let _guard = orbit.begin(Operation::Removing)?;
    if orbit.state().registry.get(account_id).is_none() {
        return Err(Error::AccountNotFound);
    }
    let _sync = orbit.sync_lock.lock().await;
    vault::delete(account_id)?;
    orbit.tokens.forget(account_id);
    orbit.update(|state| {
        state.quotas.remove(account_id);
        state.registry.remove(account_id)
    })
}

/// Follows the account Antigravity is signed in with. A sign-in that AgyFlip
/// has not seen yet (for example one made inside the IDE) is adopted once.
pub async fn sync_live(orbit: &Arc<Orbit>) -> Result<()> {
    let Ok(_sync) = orbit.sync_lock.try_lock() else {
        return Ok(());
    };
    if !orbit.is_idle() {
        return Ok(());
    }
    let install = orbit.install()?;
    let session = tokio::task::spawn_blocking(move || live::read(&install))
        .await
        .map_err(|err| Error::Invalid(err.to_string()))?
        .inspect_err(|_| {
            orbit.update(|state| state.identity_stale = state.active_id.is_some());
        })?;
    let Some(bundle) = session.bundle else {
        orbit.update(|state| {
            state.active_id = None;
            state.identity_stale = false;
        });
        return Ok(());
    };
    let refresh_token = &bundle.token.refresh_token;
    let fingerprint = registry::fingerprint(refresh_token);
    let is_new_sign_in = !refresh_token.is_empty()
        && orbit.state().registry.live_fingerprint() != Some(fingerprint.as_str());
    let cached_id = (!is_new_sign_in && !refresh_token.is_empty())
        .then(|| orbit.state().active_id.clone())
        .flatten();
    if let Some(id) = cached_id.or_else(|| {
        (!is_new_sign_in)
            .then(|| bundle.claims().map(|claims| claims.sub))
            .flatten()
    }) {
        orbit.update(|state| {
            state.active_id = Some(id);
            state.identity_stale = false;
        });
        return Ok(());
    }
    let profile = match async { bundle.profile(&orbit.http()?).await }.await {
        Ok(profile) => profile,
        Err(error) => {
            orbit.update(|state| state.identity_stale = state.active_id.is_some());
            return Err(error);
        }
    };

    if is_new_sign_in {
        vault::set(&profile.id, refresh_token)?;
        orbit.tokens.forget(&profile.id);
        orbit.update(|state| -> Result<()> {
            state.registry.upsert(account_from(&profile))?;
            if matches!(state.quotas.get(&profile.id), Some(QuotaState::Reauth)) {
                state.quotas.remove(&profile.id);
            }
            state.registry.set_live_fingerprint(fingerprint)
        })?;
        log::info!("adopted the account signed in to Antigravity");
    }
    orbit.update(|state| {
        state.active_id = Some(profile.id);
        state.identity_stale = false;
    });
    Ok(())
}

fn account_from(profile: &Profile) -> Account {
    Account {
        provider: Provider::Antigravity,
        desktop_ready: true,
        id: profile.id.clone(),
        email: profile.email.clone(),
        name: profile.name.clone(),
        picture: profile.picture.clone(),
        plan: None,
        added_at: Utc::now(),
    }
}
