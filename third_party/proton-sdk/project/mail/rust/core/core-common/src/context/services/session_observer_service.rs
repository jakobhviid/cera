use crate::app_events::{UserSessionCreatedEvent, UserSessionDeletedEvent};
use crate::db::account::{CoreSessionObserver, CoreSessionObserverNotification};
use crate::{Context, CoreContextError, OnSessionDeletedResponse};
use crate::background_work::Busy;
use mail_core_api::services::proton::UserId;
use mail_event_service::{EventService, EventStream};
use std::sync::{Arc, Weak};

/// (Cera, patch 0040.) The sign-outs told and not yet cleaned up after: each account's logout, which the deleted
/// session's event starts, counted as background work from the event until the logout is done, with what it causes
/// (the feature flags' round its map change wakes).
type Logouts = Arc<parking_lot::Mutex<Vec<(UserId, Busy)>>>;

pub struct SessionObserverService {
    context: Weak<Context>,
    capacity: usize,
    logouts: Logouts,
}

impl SessionObserverService {
    #[must_use]
    pub fn new(context: Weak<Context>, capacity: usize) -> Self {
        Self {
            context,
            capacity,
            logouts: Logouts::default(),
        }
    }

    pub fn subscribe_to_session_deleted(
        &self,
        event_service: &EventService,
    ) -> Option<EventStream<UserSessionDeletedEvent>> {
        event_service.subscribe::<UserSessionDeletedEvent>()
    }

    pub fn register_session_events(&self, event_service: &EventService, capacity: usize) {
        event_service.register_with_capacity::<UserSessionDeletedEvent>(capacity);
        event_service.register_with_capacity::<UserSessionCreatedEvent>(capacity);
    }

    #[tracing::instrument(skip_all)]
    async fn on_session_notification(
        mut observer: CoreSessionObserver,
        ctx: Weak<Context>,
        logouts: Logouts,
    ) {
        tracing::debug!("Starting task");
        while let Ok(notifications) = observer.next().await {
            let Some(ctx) = ctx.upgrade() else {
                tracing::debug!("Context no longer alive, terminating");
                return;
            };
            tracing::debug!("Task received: {:?}", notifications);
            let event_service = ctx.event_service();
            for notification in notifications {
                match notification {
                    CoreSessionObserverNotification::Created(session_id, user_id) => {
                        event_service.publish(UserSessionCreatedEvent {
                            session_id,
                            user_id,
                        });
                    }
                    CoreSessionObserverNotification::Deleted(session_id, user_id) => {
                        // An account keeps one session (`v005_unique_session_per_user`), so signing in again to it
                        // replaces the session it had. That is no sign-out: the account still has a session, and
                        // its data must stay.
                        if ctx
                            .get_account_sessions(user_id.clone())
                            .await
                            .is_ok_and(|sessions| !sessions.is_empty())
                        {
                            tracing::info!("User {user_id}'s session {session_id} has been replaced");
                            continue;
                        }
                        tracing::info!("User {user_id}'s session {session_id} has been deleted");
                        // (Cera, patch 0040.) The logout this event starts is due from before it is told.
                        logouts
                            .lock()
                            .push((user_id.clone(), ctx.background_work().busy()));
                        event_service.publish(UserSessionDeletedEvent {
                            session_id,
                            user_id,
                        });
                    }
                }
            }
        }
        tracing::debug!("Stopping task");
    }

    pub async fn start(
        &self,
        event_service: &EventService,
        capacity: usize,
    ) -> Result<(), CoreContextError> {
        let Some(ctx) = self.context.upgrade() else {
            return Err(CoreContextError::Other(anyhow::anyhow!(
                "Context not available"
            )));
        };

        let session_observer = CoreSessionObserver::new(ctx.account_stash().clone())
            .await
            .inspect_err(|e| tracing::error!("Failed to create session observer: {e:?}"))?;

        self.register_session_events(event_service, capacity);

        let ctx_weak = self.context.clone();
        let logouts = Arc::clone(&self.logouts);
        ctx.task_service().spawn(async move {
            Self::on_session_notification(session_observer, ctx_weak, logouts).await;
        });

        Ok(())
    }

    pub fn on_session_deleted(
        &self,
        event_service: &EventService,
        hook: impl crate::OnSessionDeleted,
    ) {
        let Some(mut receiver) = self.subscribe_to_session_deleted(event_service) else {
            tracing::error!("User session deleted event not registered");
            return;
        };

        if let Some(ctx) = self.context.upgrade() {
            ctx.task_service().spawn(async move {
                while let Ok(event) = receiver.next().await {
                    if hook
                        .on_session_deleted(event.session_id, event.user_id)
                        .await
                        == OnSessionDeletedResponse::Terminate
                    {
                        break;
                    }
                }
            });
        }
    }
}

/// (Cera, patch 0040.) Lets go of an account's due logouts when its logout has ended.
struct LogoutDone(Logouts, UserId);

impl Drop for LogoutDone {
    fn drop(&mut self) {
        self.0.lock().retain(|(user_id, _)| *user_id != self.1);
    }
}

use super::Service;
use async_trait::async_trait;

#[async_trait]
impl Service for SessionObserverService {
    type Error = CoreContextError;

    async fn init(&self) -> Result<(), Self::Error> {
        let ctx = self
            .context
            .upgrade()
            .ok_or(CoreContextError::Other(anyhow::anyhow!("Context is dead")))?;
        let event_service = ctx.event_service();
        self.start(event_service, self.capacity).await?;

        let ctx_weak = self.context.clone();
        let logouts = Arc::clone(&self.logouts);
        self.on_session_deleted(event_service, move |_, user_id: UserId| {
            let ctx_weak = ctx_weak.clone();
            let logouts = Arc::clone(&logouts);

            async move {
                // (Cera, patch 0040.) However this ends, the account's logout is due no longer.
                let _done = LogoutDone(logouts, user_id.clone());
                let Some(ctx) = ctx_weak.upgrade() else {
                    return OnSessionDeletedResponse::Terminate;
                };

                // When a session is remotely terminated (e.g., "log out from all devices"),
                // we must immediately clear all user data to prevent access to cached/decrypted content.
                // In other cases like local log-out or token refresh failure it will either run this code from here
                // or try to run logout algorithm again which is safe because all the code
                // takes into account double invocation
                tracing::warn!(
                    "Session deleted for user {user_id}, performing full logout and data cleanup"
                );

                if let Err(e) = ctx.logout_and_delete_user_data(user_id, vec![]).await {
                    tracing::error!("Failed to logout and delete user data: {e:?}");
                }

                OnSessionDeletedResponse::Continue
            }
        });
        Ok(())
    }
}
