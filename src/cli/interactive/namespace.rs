//! Observe name resolution after user SQL releases the query backend.

use super::{ConnectionScope, InstalledSession, send_connection_message};
use crate::app::Message;
use crate::postgres::session::CatalogueDeferral;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

const QUIET_PERIOD: Duration = Duration::from_millis(75);

pub(super) struct NamespaceObserver {
    session: Arc<InstalledSession>,
    paused: watch::Sender<bool>,
    published_epoch: Option<u64>,
    task: JoinHandle<()>,
}

impl NamespaceObserver {
    pub(super) fn start(
        tx: mpsc::UnboundedSender<Message>,
        scope: ConnectionScope,
        session: Arc<InstalledSession>,
        request: u64,
        names: Vec<String>,
        is_watching: bool,
    ) -> Self {
        let (paused, mut watching) = watch::channel(is_watching);
        let current = Arc::clone(&session);
        let mut activity = current.user_sql_activity();
        let task = tokio::spawn(async move {
            let mut attempted = None;
            while scope.is_current() && !current.is_closed() {
                let state = *activity.borrow_and_update();
                let suspended = *watching.borrow_and_update();
                if !state.active && !suspended && attempted != Some(state.epoch) {
                    // A burst of user SQL needs one observation after it ends.
                    // Foreground jobs already queued take precedence at the gate.
                    let quiet = tokio::select! {
                        biased;
                        changed = activity.changed() => {
                            if changed.is_err() { return; }
                            false
                        }
                        changed = watching.changed() => {
                            if changed.is_err() { return; }
                            false
                        }
                        () = tokio::time::sleep(QUIET_PERIOD) => true,
                    };
                    if !quiet {
                        continue;
                    }
                    match current.read_effective_namespace(&names).await {
                        Ok((epoch, result)) => {
                            attempted = Some(epoch);
                            if let Ok(namespace) = result
                                && scope.is_current()
                                && current.user_sql_epoch() == epoch
                            {
                                send_connection_message(
                                    &tx,
                                    scope.request,
                                    Message::EffectiveNamespaceObserved {
                                        request,
                                        epoch,
                                        namespace: Box::new(namespace),
                                    },
                                );
                            }
                        }
                        Err(CatalogueDeferral::Busy) => {}
                        Err(CatalogueDeferral::Transaction | CatalogueDeferral::StateUnknown) => {
                            attempted = Some(state.epoch);
                        }
                    }
                }
                let changed = tokio::select! {
                    changed = activity.changed() => changed,
                    changed = watching.changed() => changed,
                };
                if changed.is_err() {
                    return;
                }
            }
        });
        Self {
            session,
            paused,
            published_epoch: None,
            task,
        }
    }

    pub(super) fn changed_epoch(&mut self) -> Option<u64> {
        let epoch = self.session.user_sql_epoch();
        (self.published_epoch.replace(epoch) != Some(epoch)).then_some(epoch)
    }

    pub(super) fn set_watching(&self, is_watching: bool) {
        self.paused.send_if_modified(|paused| {
            if *paused == is_watching {
                return false;
            }
            *paused = is_watching;
            true
        });
    }
}

impl Drop for NamespaceObserver {
    fn drop(&mut self) {
        self.task.abort();
    }
}
