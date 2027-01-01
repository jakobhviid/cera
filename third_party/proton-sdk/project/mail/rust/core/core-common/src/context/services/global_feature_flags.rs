use crate::app_events::{OnEnterForegroundEvent, OnUserContextMapChanged};
use crate::datatypes::{UnixTimestamp, Variant};
use crate::models::{FeatureFlag, ModelExtension};
use crate::services::{DeviceInfoService, Service};
use crate::{Context, CoreContextError, CoreContextResult, Origin};
use anyhow::{Context as _, Result};
use mail_core_api::services::proton::{
    FeatureFlagsApi as _, GetUnleashFeaturesContext, UnleashToggleVariant,
};
use mail_core_api::session::Session;
use mail_stash::stash::WatcherHandle;
use mail_stash::watcher::TableWatcher;
use mail_core_api::services::proton::UserId;
use crate::background_work::Busy;
use crate::services::EventPollConfigService;
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use tracing::{Instrument, debug, error, info, warn};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeatureFlagsBackgroundTask {
    Enabled,
    Disabled,
}

#[derive(Clone)]
pub struct FeatureFlagsService {
    ctx: Weak<Context>,
    background_task_setting: FeatureFlagsBackgroundTask,
    /// (Cera, patch 0032.) Whether the background task runs, and the accounts opened whose flags it has not asked
    /// yet, each counted as background work until a round that saw the account has asked.
    task_running: Arc<AtomicBool>,
    due: Arc<parking_lot::Mutex<Vec<(UserId, Busy)>>>,
    /// (Cera, patch 0040.) The accounts closed whose map change the background task has not yet had a round for, each
    /// counted as background work until that round has asked (the flags of no account, when none is left open).
    woken: Arc<parking_lot::Mutex<Vec<Busy>>>,
}

impl FeatureFlagsService {
    #[must_use]
    pub fn new(ctx: Weak<Context>, background_task_setting: FeatureFlagsBackgroundTask) -> Self {
        Self {
            ctx,
            background_task_setting,
            task_running: Arc::default(),
            due: Arc::default(),
            woken: Arc::default(),
        }
    }

    /// An account is about to leave the map of open accounts, which wakes the background task for a round: `busy`
    /// until that round has asked. Given before the map's change is published, so the round that change starts
    /// finds it. Dropped at once when no task runs.
    ///
    /// (Cera, patch 0040.)
    pub fn account_closing(&self, busy: Busy) {
        if self.task_running.load(Ordering::SeqCst) {
            self.woken.lock().push(busy);
        }
    }

    /// The account `user_id` has opened: its flags are due, `busy` until a round of the background task that saw the
    /// account open has asked them. Dropped at once when no task runs.
    ///
    /// (Cera, patch 0032.)
    pub fn account_opened(&self, user_id: UserId, busy: Busy) {
        if self.task_running.load(Ordering::SeqCst) {
            self.due.lock().push((user_id, busy));
        }
    }

    pub async fn unleash_feature_flags_context(ctx: &Context) -> Option<GetUnleashFeaturesContext> {
        let device_info_service = ctx.get_service_opt::<DeviceInfoService>()?;
        let device_info = device_info_service.get_device_info().await?;

        let user_country = device_info.country;

        Some(GetUnleashFeaturesContext {
            properties: velcro::hash_map! {
                "userCountry".to_string(): user_country
            },
            ..Default::default()
        })
    }

    #[tracing::instrument(skip_all, name = "FeatureFlagsFetchAndUpdate")]
    async fn fetch_and_update(&self, api: &Session) -> CoreContextResult<()> {
        let ctx = self.ctx.upgrade().context("Could not upgrade context")?;

        let context = Self::unleash_feature_flags_context(&ctx).await;
        let response = api.get_unleash_feature_flags(context).await?;
        info!("Fetched {} featured flags from API", response.toggles.len());

        let mut tether = ctx.account_stash().connection();

        let mut flags = FeatureFlag::all(&tether)
            .await
            .inspect_err(|err| warn!("Failed to fetch feature flags: {}", err))
            .unwrap_or_default()
            .into_iter()
            .map(|flag| {
                (
                    flag.name.clone(),
                    FeatureFlag {
                        // If the flag is not fetched from API but exists in the database,
                        // we mark it as disabled and clear any stale variant data.
                        enabled: false,
                        variant_name: None,
                        variant_enabled: None,
                        variant_payload_type: None,
                        variant_payload_value: None,
                        ..flag
                    },
                )
            })
            .collect::<BTreeMap<String, FeatureFlag>>();

        let modify_time = UnixTimestamp::now();

        for toggle in response.toggles {
            let flag = flags
                .entry(toggle.name.clone())
                .or_insert_with(|| FeatureFlag {
                    name: toggle.name,
                    enabled: false,
                    modify_time,
                    variant_name: None,
                    variant_enabled: None,
                    variant_payload_type: None,
                    variant_payload_value: None,
                });

            let UnleashToggleVariant {
                name,
                enabled,
                feature_enabled,
                payload,
            } = toggle.variant;
            let (payload_type, payload_value) = match payload {
                Some(p) => (Some(p.ty.into()), Some(p.value)),
                None => (None, None),
            };
            flag.enabled = feature_enabled;
            flag.variant_name = Some(name);
            flag.variant_enabled = Some(enabled);
            flag.variant_payload_type = payload_type;
            flag.variant_payload_value = payload_value;
            flag.modify_time = modify_time;
        }

        let flags = flags.into_values().collect();

        tether
            .write_tx(async |tx| FeatureFlag::save_all(flags, tx).await)
            .await?;

        Ok(())
    }

    pub async fn get(&self, key: &str) -> CoreContextResult<Option<bool>> {
        let ctx = self.ctx.upgrade().context("Could not upgrade context")?;
        let feature_flag = {
            let tether = ctx.account_stash().connection();
            FeatureFlag::by_name(key, &tether).await?
        };
        Ok(feature_flag.map(|flag| flag.enabled))
    }

    pub async fn get_feature_flag_variant(&self, key: &str) -> CoreContextResult<Option<Variant>> {
        let ctx = self.ctx.upgrade().context("Could not upgrade context")?;
        let feature_flag = {
            let tether = ctx.account_stash().connection();
            FeatureFlag::by_name(key, &tether).await?
        };
        Ok(feature_flag.and_then(|flag| flag.variant()))
    }

    #[cfg(feature = "test-utils")]
    pub async fn test_override(&self, key: &str, value: bool) -> CoreContextResult<()> {
        use mail_stash::orm::Model;

        let ctx = self.ctx.upgrade().context("Could not upgrade context")?;
        let mut tether = ctx.account_stash().connection();
        let mut flag = FeatureFlag::by_name(key, &tether)
            .await?
            .unwrap_or(FeatureFlag {
                name: key.to_owned(),
                enabled: false,
                modify_time: UnixTimestamp::now(),
                variant_name: None,
                variant_enabled: None,
                variant_payload_type: None,
                variant_payload_value: None,
            });
        flag.enabled = value;
        tether.write_tx(async |tx| flag.save(tx).await).await?;

        Ok(())
    }

    pub async fn refresh(&self) -> CoreContextResult<()> {
        let ctx = self.ctx.upgrade().context("Could not upgrade context")?;
        let session = ctx.new_api_session(None).await?;
        self.fetch_and_update(&session).await
    }

    pub async fn list_all(&self) -> Vec<(String, bool)> {
        let Some(ctx) = self.ctx.upgrade() else {
            warn!("Failed to upgrade context");
            return vec![];
        };
        let tether = ctx.account_stash().connection();
        let flags = FeatureFlag::all(&tether)
            .await
            .inspect_err(|err| warn!("Failed to fetch feature flags: {}", err))
            .unwrap_or_default();

        info!("Retrieved {} feature flags", flags.len());

        flags
            .iter()
            .map(|flag| (flag.name.clone(), flag.enabled))
            .collect()
    }

    pub async fn watch(&self) -> CoreContextResult<WatcherHandle> {
        let ctx = self.ctx.upgrade().context("Could not upgrade context")?;

        let mail_stash = ctx.account_stash();
        TableWatcher::<FeatureFlag>::watch(mail_stash)
            .await
            .map_err(CoreContextError::from)
    }
}

/// (Cera, patch 0032.) The background task's end, however it ends: no account's flags are due from it any longer.
struct TaskEnding {
    running: Arc<AtomicBool>,
    due: Arc<parking_lot::Mutex<Vec<(UserId, Busy)>>>,
    woken: Arc<parking_lot::Mutex<Vec<Busy>>>,
}

impl Drop for TaskEnding {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        self.due.lock().clear();
        self.woken.lock().clear();
    }
}

const REFRESH_THROTTLE_SECS: u64 = 60; // 1 minute
const REFRESH_TIMEOUT_SECS: u64 = 600; // 10 minutes
/// (Cera, patch 0026.) How long the first round waits for an account to open before it asks for the flags of no
/// account: an app started with a kept account opens it at once, and its flags are the ones that count.
const FIRST_ACCOUNT_WAIT_SECS: u64 = 5;

#[async_trait::async_trait]
impl Service for FeatureFlagsService {
    type Error = CoreContextError;

    #[tracing::instrument(skip(self), name = "FeatureFlagsInit")]
    async fn init(&self) -> Result<(), Self::Error> {
        if self.background_task_setting == FeatureFlagsBackgroundTask::Disabled {
            warn!("Feature flags background task is disabled");
            return Ok(());
        }
        let ctx = self
            .ctx
            .upgrade()
            .context("Could not upgrade context")
            .map_err(CoreContextError::Other)?;

        if ctx.origin() != Origin::App {
            warn!("Feature flags background task is not allowed for non-app origins");
            return Ok(());
        }

        let task_service = ctx.task_service();
        let event_service = ctx.event_service();

        let self_clone = self.clone();
        // (Cera, patch 0032.) A held clock's tick ends the first round's wait for an account, as the wait's time would.
        let mut first_ticks = ctx.get_service::<EventPollConfigService>().subscribe_ticks();
        let Some(mut foreground_event_stream) = event_service.subscribe::<OnEnterForegroundEvent>()
        else {
            error!("Failed to subscribe to OnEnterForegroundEvent");
            return Ok(());
        };
        let Some(mut ctx_map_changed_stream) = event_service.subscribe::<OnUserContextMapChanged>()
        else {
            error!("Failed to subscribe to OnUserContextMapChangedEvent");
            return Ok(());
        };
        self.task_running.store(true, Ordering::SeqCst);
        let ending = TaskEnding {
            running: Arc::clone(&self.task_running),
            due: Arc::clone(&self.due),
            woken: Arc::clone(&self.woken),
        };
        task_service.spawn(
            async move {
                let _ending = ending;
                let Some(ctx) = self_clone.ctx.upgrade() else {
                    debug!("Could not upgrade context");
                    return;
                };
                let Ok(session) = ctx.new_api_session(None).await else {
                    error!("Failed to create API session");
                    return;
                };
                // (Cera, patch 0026.) An account about to open asks its own flags: the flags of no account are asked
                // only if none has opened after a moment. And each account is asked once a round: an account added
                // asks its own, not every open account's again.
                let none_open = ctx.active_user_contexts.lock().await.values().all(|user_ctx| user_ctx.upgrade().is_none());
                drop(ctx);
                let held = || {
                    self_clone
                        .ctx
                        .upgrade()
                        .is_some_and(|ctx| ctx.get_service::<EventPollConfigService>().is_held())
                };
                // (Cera, patch 0032.) The first round's due work, when a held clock's tick ends its wait.
                let mut ticked = None;
                if none_open {
                    let wait = tokio::time::sleep(Duration::from_secs(FIRST_ACCOUNT_WAIT_SECS));
                    tokio::pin!(wait);
                    let mut waited = false;
                    loop {
                        tokio::select! { biased;
                            _ = ctx_map_changed_stream.next() => {
                                debug!("An account opened before the first round");
                                break;
                            }
                            Some(tick) = first_ticks.recv() => {
                                ticked = Some(tick);
                                break;
                            }
                            () = &mut wait, if !waited => {
                                // A held clock waits for an account or a tick, never for the time.
                                waited = true;
                                if !held() {
                                    break;
                                }
                            }
                        }
                    }
                }
                drop(first_ticks);
                let mut refreshed: HashSet<UserId> = HashSet::new();
                loop {
                    // (Cera, patch 0040.) The closings this round sees, taken before it looks at the map; one after
                    // comes with a change the next round wakes to.
                    let woken = std::mem::take(&mut *self_clone.woken.lock());
                    let Some(ctx) = self_clone.ctx.upgrade() else {
                        debug!("Could not upgrade context");
                        return;
                    };
                    let user_contexts: Vec<_> = ctx
                        .active_user_contexts
                        .lock()
                        .await
                        .values()
                        .cloned()
                        // We clone and collect to release the lock ASAP.
                        .collect::<Vec<_>>()
                        .into_iter()
                        .filter_map(|ctx| if let Some(ctx) = ctx.upgrade() { Some(ctx) } else {
                            debug!("Could not upgrade user context");
                            None
                        })
                        .collect();

                    drop(ctx);

                    if user_contexts.is_empty() {
                        debug!("Refreshing global feature flags");
                        if let Err(error) = self_clone.fetch_and_update(&session).await {
                            error!(%error, "Failed to refresh global feature flags");
                        }
                    }
                    // (Cera, patch 0032.) The accounts this round saw open have their flags asked.
                    let open: HashSet<UserId> = user_contexts.iter().map(|user_ctx| user_ctx.user_id().clone()).collect();
                    if !user_contexts.is_empty() {
                        refreshed.retain(|user_id| open.contains(user_id));
                        for user_ctx in user_contexts {
                            if !refreshed.insert(user_ctx.user_id().clone()) {
                                continue;
                            }
                            debug!("Refreshing user feature flags for {:?}", user_ctx.user_id());
                            if let Err(error) = user_ctx.feature_flags().refresh().await {
                                error!(%error, "Failed to refresh user feature flags");
                            }
                        }
                    }
                    // (Cera, patch 0032.) An account opened after this round looked is asked in the next, which its
                    // opening's map change starts; one that has closed since is due no longer.
                    let waiting: Vec<UserId> = self_clone.due.lock().iter().map(|(user_id, _)| user_id.clone()).collect();
                    let alive: HashSet<UserId> = match self_clone.ctx.upgrade() {
                        Some(ctx) => {
                            let map = ctx.active_user_contexts.lock().await;
                            waiting
                                .into_iter()
                                .filter(|user_id| map.get(user_id).is_some_and(|user_ctx| user_ctx.strong_count() > 0))
                                .collect()
                        }
                        None => HashSet::new(),
                    };
                    self_clone.due.lock().retain(|(user_id, _)| !open.contains(user_id) && alive.contains(user_id));
                    drop(ticked.take());
                    drop(woken);
                    let last_updated = Instant::now();
                    let timeout = tokio::time::sleep(Duration::from_secs(REFRESH_TIMEOUT_SECS));
                    tokio::pin!(timeout);
                    loop {
                        debug!("Going to sleep");
                        tokio::select! { biased;
                            res = ctx_map_changed_stream.next() => match res {
                                Ok(_) => {
                                    debug!("User context map changed. Waking up");
                                    debug!(
                                        "Woke up after {}/{REFRESH_TIMEOUT_SECS} seconds",
                                        last_updated.elapsed().as_secs()
                                    );
                                    break;
                                },
                                Err(error) => {
                                    error!(?error, "Failed to receive event");
                                    return;
                                }
                            },
                            () = &mut timeout => {
                                debug!("Timeout of {REFRESH_TIMEOUT_SECS} seconds reached. Waking up");
                                refreshed.clear();
                                break;
                            }
                            res = foreground_event_stream.next() => match res {
                                Ok(_) => {
                                    debug!("onForeground event received. Waking up");

                                    debug!(
                                        "Woke up after {}/{REFRESH_TIMEOUT_SECS} seconds",
                                        last_updated.elapsed().as_secs()
                                    );

                                    if last_updated.elapsed() >= Duration::from_secs(REFRESH_THROTTLE_SECS) {
                                        refreshed.clear();
                                        break;
                                    }
                                    debug!("Woken up before {REFRESH_THROTTLE_SECS} seconds. Ignoring...");
                                }
                                Err(error) => {
                                    error!(?error, "Failed to receive event");
                                    return;
                                }
                            },
                        }
                    }
                }
            }
            .in_current_span(),
        );
        Ok(())
    }
}
