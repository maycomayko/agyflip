//! Shared application state and the snapshot pipeline to the frontend.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use chrono::{DateTime, Utc};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{OnceCell, OwnedMutexGuard, oneshot};

use crate::antigravity::install::Install;
use crate::antigravity::oauth_client::{self, OAuthClient};
use crate::antigravity::process;
use crate::error::{Error, Result};
use crate::google::oauth;
use crate::model::{AccountView, ClientStatus, Operation, QuotaState, SNAPSHOT_EVENT, Snapshot};
use crate::network::{Network, NetworkSettings};
use crate::registry::Registry;
use crate::tokens::TokenCache;
use crate::vault;

pub struct Orbit {
    pub app: AppHandle,
    network: Mutex<Network>,
    pub tokens: TokenCache,
    pub sync_lock: tokio::sync::Mutex<()>,
    inner: Mutex<Inner>,
    client: OnceCell<OAuthClient>,
    op_lock: Arc<tokio::sync::Mutex<()>>,
    pending_auth: Mutex<Option<PendingAuth>>,
}

struct PendingAuth {
    cancel: oneshot::Sender<()>,
    sign_in_url: Option<String>,
}

pub struct Inner {
    pub registry: Registry,
    pub quotas: HashMap<String, QuotaState>,
    pub active_id: Option<String>,
    pub identity_stale: bool,
    pub storage_conflict: bool,
    pub operation: Operation,
    pub refreshing: bool,
    pub refreshed_at: Option<DateTime<Utc>>,
    pub install: Option<Install>,
    pub running: bool,
    pub pending_update: Option<tauri_plugin_updater::Update>,
}

impl Inner {
    pub fn sign_in_error(&mut self, err: &Error) {
        self.identity_stale = self.active_id.is_some();
        self.storage_conflict = matches!(err, Error::CredentialConflict);
    }
}

/// Holds the single operation slot; dropping it returns AgyFlip to idle.
pub struct OpGuard {
    orbit: Arc<Orbit>,
    _lock: OwnedMutexGuard<()>,
}

impl Drop for OpGuard {
    fn drop(&mut self) {
        self.orbit.cancel_pending_auth();
        self.orbit.update(|state| state.operation = Operation::Idle);
    }
}

impl Orbit {
    pub fn new(app: AppHandle) -> Result<Orbit> {
        let data_dir = app
            .path()
            .app_data_dir()
            .map_err(|err| Error::Invalid(err.to_string()))?;
        let install = Install::locate();
        let running = process::is_app_running(install.as_ref());
        Ok(Orbit {
            app,
            network: Mutex::new(Network::load(&data_dir)),
            tokens: TokenCache::default(),
            sync_lock: tokio::sync::Mutex::new(()),
            inner: Mutex::new(Inner {
                registry: Registry::load(&data_dir)?,
                quotas: HashMap::new(),
                active_id: None,
                identity_stale: false,
                storage_conflict: false,
                operation: Operation::Idle,
                refreshing: false,
                refreshed_at: None,
                install,
                running,
                pending_update: None,
            }),
            client: OnceCell::new(),
            op_lock: Arc::new(tokio::sync::Mutex::new(())),
            pending_auth: Mutex::new(None),
        })
    }

    pub fn state(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().expect("state poisoned")
    }

    /// Mutates state and pushes a fresh snapshot to the frontend.
    pub fn update<R>(&self, f: impl FnOnce(&mut Inner) -> R) -> R {
        let result = f(&mut self.state());
        self.emit();
        result
    }

    pub fn snapshot(&self) -> Snapshot {
        let state = self.state();
        let usage_enabled = state.registry.usage_enabled();
        Snapshot {
            platform: std::env::consts::OS,
            version: env!("CARGO_PKG_VERSION"),
            accounts: state
                .registry
                .antigravity_accounts()
                .map(|account| AccountView {
                    id: account.id.clone(),
                    email: account.email.clone(),
                    name: account.name.clone(),
                    picture: account.picture.clone(),
                    plan: if usage_enabled {
                        account.plan.clone()
                    } else {
                        None
                    },
                    quota: match state.quotas.get(&account.id) {
                        Some(QuotaState::Reauth) => QuotaState::Reauth,
                        _ if !usage_enabled => QuotaState::Disabled,
                        Some(quota) => quota.clone(),
                        None => QuotaState::Loading,
                    },
                })
                .collect(),
            client: ClientStatus {
                active_id: state.active_id.clone(),
                identity_stale: state.identity_stale,
                storage_conflict: state.storage_conflict,
                installed: state.install.is_some(),
                running: state.running,
            },
            network: self.network.lock().expect("network poisoned").status(),
            usage_enabled,
            operation: state.operation.clone(),
            refreshing: state.refreshing,
            refreshed_at: state.refreshed_at,
        }
    }

    pub fn emit(&self) {
        if let Err(err) = self.app.emit(SNAPSHOT_EVENT, self.snapshot()) {
            log::warn!("failed to emit snapshot: {err}");
        }
    }

    /// Re-checks installed clients and running processes outside the snapshot lock.
    pub fn refresh_status(&self) {
        let install = self
            .state()
            .install
            .clone()
            .filter(|i| i.main_exe.is_file())
            .or_else(Install::locate);
        let running = process::is_app_running(install.as_ref());
        self.update(|state| {
            state.install = install;
            state.running = running;
        });
    }

    pub fn install(&self) -> Result<Install> {
        if let Some(install) = self
            .state()
            .install
            .clone()
            .filter(|i| i.main_exe.is_file())
        {
            return Ok(install);
        }
        let found = Install::locate();
        self.state().install = found.clone();
        found.ok_or(Error::AntigravityNotFound)
    }

    pub async fn oauth_client(&self) -> Result<OAuthClient> {
        self.client
            .get_or_try_init(|| async {
                oauth_client::discover(&self.http()?, &self.install()?).await
            })
            .await
            .cloned()
    }

    pub fn http(&self) -> Result<reqwest::Client> {
        self.network.lock().expect("network poisoned").client()
    }

    pub fn update_proxy(&self) -> Result<Option<url::Url>> {
        self.network.lock().expect("network poisoned").proxy_url()
    }

    pub fn save_network(&self, settings: NetworkSettings) -> Result<()> {
        self.network
            .lock()
            .expect("network poisoned")
            .save(settings)?;
        self.emit();
        Ok(())
    }

    /// A valid access token for the account, refreshed from the vault when
    /// the cached one is about to expire.
    pub async fn access_token(&self, account_id: &str) -> Result<String> {
        if let Some(token) = self.tokens.get(account_id) {
            return Ok(token);
        }
        let refresh_token = vault::get(account_id)?.ok_or(Error::AccountNotFound)?;
        let client = self.oauth_client().await?;
        let grant = oauth::refresh(&self.http()?, &client, &refresh_token).await?;
        self.tokens
            .put(account_id, grant.access_token.clone(), grant.expires_in);
        Ok(grant.access_token)
    }

    /// Claims the single operation slot, or fails with `Busy`.
    pub fn begin(self: &Arc<Self>, operation: Operation) -> Result<OpGuard> {
        let lock = self
            .op_lock
            .clone()
            .try_lock_owned()
            .map_err(|_| Error::Busy)?;
        self.update(|state| state.operation = operation);
        Ok(OpGuard {
            orbit: self.clone(),
            _lock: lock,
        })
    }

    pub fn set_operation(&self, operation: Operation) {
        self.update(|state| state.operation = operation);
    }

    pub fn is_idle(&self) -> bool {
        self.state().operation == Operation::Idle
    }

    pub fn set_pending_auth(&self, cancel: oneshot::Sender<()>, sign_in_url: Option<String>) {
        let available = sign_in_url.is_some();
        *self.pending_auth.lock().expect("pending auth poisoned") = Some(PendingAuth {
            cancel,
            sign_in_url,
        });
        self.update(|state| {
            if let Operation::Adding { can_copy_link, .. } = &mut state.operation {
                *can_copy_link = available;
            }
        });
    }

    /// The original authorization URL stays in Rust and exists only while awaiting Google.
    pub fn sign_in_url(&self) -> Result<String> {
        self.pending_auth
            .lock()
            .expect("pending auth poisoned")
            .as_ref()
            .and_then(|auth| auth.sign_in_url.clone())
            .ok_or(Error::SignInLinkUnavailable)
    }

    pub fn cancel_pending_auth(&self) {
        let pending = self
            .pending_auth
            .lock()
            .expect("pending auth poisoned")
            .take();
        if let Some(auth) = pending {
            let _ = auth.cancel.send(());
            self.update(|state| {
                if let Operation::Adding { can_copy_link, .. } = &mut state.operation {
                    *can_copy_link = false;
                }
            });
        }
    }
}
