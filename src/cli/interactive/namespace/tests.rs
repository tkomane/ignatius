use super::*;
use tokio::sync::{Mutex, oneshot};

#[tokio::test]
async fn retirement_drains_an_admitted_read_and_suppresses_its_publication() {
    let gate = Arc::new(Mutex::new(()));
    let worker_gate = Arc::clone(&gate);
    let (_activity, events) = watch::channel(UserSqlActivity::default());
    let (admitted, started) = oneshot::channel();
    let (finish_read, backend_finished) = oneshot::channel();
    let (publish, published) = oneshot::channel();
    let (drained, finished) = oneshot::channel();

    let observer = NamespaceObserver::spawn(events, false, |control| async move {
        let guard = worker_gate.lock().await;
        admitted.send(()).unwrap();
        backend_finished.await.unwrap();
        drop(guard);
        publish_while_live(&control, || publish.send(()).unwrap());
        drained.send(()).unwrap();
    });
    started.await.unwrap();
    drop(observer);
    assert!(gate.try_lock().is_err());
    finish_read.send(()).unwrap();
    finished
        .await
        .expect("retirement must let the admitted read drain");
    assert!(published.await.is_err());
    assert!(gate.try_lock().is_ok());
}

#[tokio::test]
async fn retirement_closes_the_channel_and_wakes_a_waiting_worker() {
    let (_activity, events) = watch::channel(UserSqlActivity::default());
    let (waiting, started) = oneshot::channel();
    let (stopped, finished) = oneshot::channel();
    let observer = NamespaceObserver::spawn(events, true, |mut control| async move {
        waiting.send(()).unwrap();
        while control.changed().await.is_ok() {}
        stopped.send(()).unwrap();
    });
    started.await.unwrap();
    drop(observer);
    tokio::time::timeout(Duration::from_secs(60), finished)
        .await
        .expect("an idle worker must wake when the sender closes")
        .expect("the idle worker must exit cooperatively");
}
