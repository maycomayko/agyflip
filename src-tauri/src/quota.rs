//! Keeping each account's quota and plan current.

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use tokio::task::JoinSet;

use crate::error::{Error, Result};
use crate::google::cloudcode::{self, Plan, PlanKind, QuotaGroup};
use crate::model::QuotaState;
use crate::state::{Inner, Orbit};

/// Refreshes every account concurrently. A refresh already in flight wins.
pub async fn refresh_all(orbit: &Arc<Orbit>) {
    let Ok(_sync) = orbit.sync_lock.try_lock() else {
        return;
    };
    if !orbit.is_idle() {
        return;
    }
    let ids = {
        let mut state = orbit.state();
        if !state.registry.usage_enabled() || state.refreshing {
            return;
        }
        let ids = state
            .registry
            .antigravity_accounts()
            .map(|a| a.id.clone())
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return;
        }
        state.refreshing = true;
        ids
    };
    orbit.emit();
    let mut tasks = JoinSet::new();
    for id in ids {
        let orbit = orbit.clone();
        tasks.spawn(async move { refresh_one(&orbit, &id).await });
    }
    while tasks.join_next().await.is_some() {}
    orbit.update(|state| {
        state.refreshing = false;
        state.refreshed_at = Some(Utc::now());
    });
}

/// Refreshes when the last full refresh is older than `max_age`.
pub async fn refresh_if_stale(orbit: &Arc<Orbit>, max_age: Duration) {
    let stale = orbit
        .state()
        .refreshed_at
        .is_none_or(|at| (Utc::now() - at).to_std().unwrap_or_default() > max_age);
    if stale {
        crate::scheduler::tick(orbit).await;
    }
}

struct Refresh {
    groups: Result<Option<Vec<QuotaGroup>>>,
    plan: Result<Plan>,
}

/// Call with `sync_lock` held so a settings change cannot race these requests.
pub async fn refresh_one(orbit: &Arc<Orbit>, account_id: &str) {
    let saved_plan = {
        let state = orbit.state();
        if !state.registry.usage_enabled() {
            return;
        }
        let Some(account) = state.registry.get(account_id) else {
            return;
        };
        account.plan.as_ref().map(|plan| plan.kind)
    };
    let result = async {
        let token = orbit.access_token(account_id).await?;
        let http = orbit.http()?;
        let cloudcode = cloudcode::Client::new(&http, &orbit.install()?)?;
        let plan = cloudcode.plan(&token).await;
        let plan_kind = plan.as_ref().ok().map(|plan| plan.kind).or(saved_plan);
        let groups = if plan_kind == Some(PlanKind::Free) {
            Ok(None)
        } else {
            cloudcode.quota(&token).await.map(Some)
        };
        Ok(Refresh { groups, plan })
    }
    .await;
    orbit.update(|state| apply_refresh(state, account_id, result));
}

fn apply_refresh(state: &mut Inner, account_id: &str, result: Result<Refresh>) {
    // A quota failure must not discard a successful subscription lookup.
    let groups = match result {
        Ok(Refresh { groups, plan }) => {
            match plan {
                Ok(plan) => {
                    let is_known = plan.kind != PlanKind::Unknown;
                    let has_saved = state
                        .registry
                        .get(account_id)
                        .is_some_and(|a| a.plan.is_some());
                    if (is_known || !has_saved)
                        && let Err(err) = state.registry.set_plan(account_id, plan)
                    {
                        log::warn!("could not save plan: {err}");
                    }
                }
                Err(err) => log::warn!("plan lookup failed: {err}"),
            }
            groups
        }
        Err(err) => Err(err),
    };
    let quota = match groups {
        Ok(None) => QuotaState::Free,
        Ok(Some(groups)) => QuotaState::Ready {
            groups,
            fetched_at: Utc::now(),
            stale: false,
        },
        Err(Error::TokenRevoked) => QuotaState::Reauth,
        Err(err) => {
            log::warn!("quota refresh failed: {err}");
            QuotaState::Failed {
                code: err.code().into(),
                message: err.to_string(),
            }
        }
    };
    // Keep the account's last good numbers visible through a transient error.
    let keep_previous = matches!(quota, QuotaState::Failed { .. })
        && matches!(state.quotas.get(account_id), Some(QuotaState::Ready { .. }));
    if keep_previous && let Some(QuotaState::Ready { stale, .. }) = state.quotas.get_mut(account_id)
    {
        *stale = true;
    }
    if !keep_previous && state.registry.get(account_id).is_some() {
        state.quotas.insert(account_id.to_owned(), quota);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Operation;
    use crate::registry::{Account, Registry};

    fn state() -> (tempfile::TempDir, Inner) {
        let dir = tempfile::tempdir().unwrap();
        let mut registry = Registry::load(dir.path()).unwrap();
        registry
            .upsert(Account {
                provider: crate::provider::Provider::Antigravity,
                desktop_ready: true,
                id: "sample".into(),
                email: "sample@example.com".into(),
                name: None,
                picture: None,
                plan: Some(Plan {
                    kind: PlanKind::Pro,
                    name: "Google AI Pro".into(),
                }),
                added_at: Utc::now(),
            })
            .unwrap();
        (
            dir,
            Inner {
                registry,
                quotas: Default::default(),
                active_id: None,
                identity_stale: false,
                storage_conflict: false,
                operation: Operation::Idle,
                refreshing: false,
                refreshed_at: None,
                install: None,
                running: false,
                pending_update: None,
            },
        )
    }

    fn free_plan() -> Result<Plan> {
        Ok(Plan {
            kind: PlanKind::Free,
            name: "Free".into(),
        })
    }

    #[test]
    fn free_plan_replaces_old_paid_quota_without_showing_an_error() {
        for has_previous_quota in [false, true] {
            let (dir, mut state) = state();
            if has_previous_quota {
                state.quotas.insert(
                    "sample".into(),
                    QuotaState::Ready {
                        groups: Vec::new(),
                        fetched_at: Utc::now() - chrono::Duration::minutes(5),
                        stale: false,
                    },
                );
            }
            apply_refresh(
                &mut state,
                "sample",
                Ok(Refresh {
                    groups: Ok(None),
                    plan: free_plan(),
                }),
            );
            assert_eq!(state.registry.get("sample").unwrap().plan, free_plan().ok());
            let saved = Registry::load(dir.path()).unwrap();
            assert_eq!(saved.get("sample").unwrap().plan, free_plan().ok());
            assert!(matches!(state.quotas["sample"], QuotaState::Free));
        }
    }

    #[test]
    fn plan_failure_keeps_saved_plan_and_updates_quota() {
        let (_dir, mut state) = state();
        let previous_plan = state.registry.get("sample").unwrap().plan.clone();
        apply_refresh(
            &mut state,
            "sample",
            Ok(Refresh {
                groups: Ok(Some(Vec::new())),
                plan: Err(Error::Http {
                    endpoint: "loadCodeAssist",
                    status: 503,
                }),
            }),
        );
        assert_eq!(state.registry.get("sample").unwrap().plan, previous_plan);
        assert!(matches!(state.quotas["sample"], QuotaState::Ready { .. }));
    }

    #[test]
    fn revoked_token_replaces_cached_quota_with_reauth() {
        let (_dir, mut state) = state();
        state.quotas.insert(
            "sample".into(),
            QuotaState::Ready {
                groups: Vec::new(),
                fetched_at: Utc::now(),
                stale: false,
            },
        );
        apply_refresh(&mut state, "sample", Err(Error::TokenRevoked));
        assert!(matches!(state.quotas["sample"], QuotaState::Reauth));
    }

    #[test]
    fn completed_refresh_does_not_restore_removed_account() {
        let (dir, mut state) = state();
        state.registry.remove("sample").unwrap();
        apply_refresh(
            &mut state,
            "sample",
            Ok(Refresh {
                groups: Ok(None),
                plan: free_plan(),
            }),
        );
        assert!(!state.quotas.contains_key("sample"));
        assert!(Registry::load(dir.path()).unwrap().accounts().is_empty());
    }
}
