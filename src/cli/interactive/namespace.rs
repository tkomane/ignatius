//! Observe name resolution after user SQL releases the query backend.

use super::{ConnectionScope, InstalledSession, send_connection_message};
use crate::app::Message;
use crate::postgres::session::{CatalogueDeferral, UserSqlActivity};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, watch};

const QUIET_PERIOD: Duration = Duration::from_millis(75);

pub(super) struct NamespaceObserver {
    activity: watch::Receiver<UserSqlActivity>,
    control: watch::Sender<ObserverMode>,
    published_epoch: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ObserverMode {
    Observing,
    Watching,
    Retired,
}

impl ObserverMode {
    fn from_watching(is_watching: bool) -> Self {
        if is_watching {
            Self::Watching
        } else {
            Self::Observing
        }
    }
}

/// Serialize publication with retirement. The send is synchronous and the
/// watch read guard never crosses an await.
fn publish_while_live(control: &watch::Receiver<ObserverMode>, publish: impl FnOnce()) {
    let mode = control.borrow();
    if *mode != ObserverMode::Retired {
        publish();
    }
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
        let mut activity = session.user_sql_activity();
        Self::spawn(activity.clone(), is_watching, |mut watching| async move {
            let mut attempted = None;
            while scope.is_current() && !session.is_closed() {
                let state = *activity.borrow_and_update();
                let mode = *watching.borrow_and_update();
                if mode == ObserverMode::Retired {
                    return;
                }
                if !state.active
                    && mode == ObserverMode::Observing
                    && attempted != Some(state.epoch)
                {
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
                    if !quiet || *watching.borrow() != ObserverMode::Observing {
                        continue;
                    }
                    match session.read_effective_namespace(&names).await {
                        Ok((epoch, result)) => {
                            attempted = Some(epoch);
                            if let Ok(namespace) = result
                                && scope.is_current()
                                && session.user_sql_epoch() == epoch
                            {
                                publish_while_live(&watching, || {
                                    send_connection_message(
                                        &tx,
                                        scope.request,
                                        Message::EffectiveNamespaceObserved {
                                            request,
                                            epoch,
                                            namespace: Box::new(namespace),
                                        },
                                    )
                                });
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
        })
    }

    fn spawn<F>(
        activity: watch::Receiver<UserSqlActivity>,
        is_watching: bool,
        run: impl FnOnce(watch::Receiver<ObserverMode>) -> F,
    ) -> Self
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let (control, receiver) = watch::channel(ObserverMode::from_watching(is_watching));
        tokio::spawn(run(receiver));
        Self {
            activity,
            control,
            published_epoch: None,
        }
    }

    pub(super) fn changed_epoch(&mut self) -> Option<u64> {
        let epoch = self.activity.borrow().epoch;
        (self.published_epoch.replace(epoch) != Some(epoch)).then_some(epoch)
    }

    pub(super) fn set_watching(&self, is_watching: bool) {
        let mode = ObserverMode::from_watching(is_watching);
        self.control.send_if_modified(|current| {
            if *current == mode {
                return false;
            }
            *current = mode;
            true
        });
    }
}

impl Drop for NamespaceObserver {
    fn drop(&mut self) {
        // The sender then closes. Idle workers wake; a worker already reading
        // keeps the query gate until PostgreSQL finishes the admitted request.
        self.control.send_replace(ObserverMode::Retired);
    }
}

#[cfg(test)]
mod tests;
