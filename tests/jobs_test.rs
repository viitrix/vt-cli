//! Unit tests for the shared job-poll helper (no network).

use std::time::Duration;
use vt_cli::cli::jobs::{terminal_status, wait_for_terminal};
use vt_cli::error::VtCliError;

fn box_fetch(
    states: Vec<&'static str>,
) -> impl FnMut() -> futures::future::BoxFuture<'static, vt_cli::error::Result<String>> {
    let mut it = states.into_iter().cycle();
    move || {
        let s: &'static str = it.next().unwrap();
        Box::pin(async move { Ok(s.to_string()) })
    }
}

#[tokio::test]
async fn wait_returns_on_success_terminal() {
    let job = wait_for_terminal(
        box_fetch(vec!["running", "running", "completed"]),
        |s| terminal_status(s),
        Duration::from_millis(5),
        0,
        |_| {},
    )
    .await
    .unwrap();
    assert_eq!(job, "completed");
}

#[tokio::test]
async fn wait_errors_on_failure_terminal() {
    let err = wait_for_terminal(
        box_fetch(vec!["running", "failed"]),
        |s| terminal_status(s),
        Duration::from_millis(5),
        0,
        |_| {},
    )
    .await
    .unwrap_err();
    assert!(matches!(err, VtCliError::Api(_)));
}

#[tokio::test]
async fn wait_times_out_when_never_terminal() {
    let err = wait_for_terminal(
        box_fetch(vec!["running"]),
        |s| terminal_status(s),
        Duration::from_millis(5),
        1,
        |_| {},
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("timed out"), "{err}");
}

#[test]
fn terminal_status_classification() {
    assert!(terminal_status("Completed").is_some());
    assert!(terminal_status("failed").is_some());
    assert!(terminal_status("canceled").is_some());
    assert!(terminal_status("running").is_none());
    assert!(terminal_status("pending").is_none());
}

#[tokio::test]
async fn wait_retries_transient_fetch_errors_until_success() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    let calls = Arc::new(AtomicUsize::new(0));
    let calls2 = calls.clone();
    let fetch = move || {
        let c = calls2.clone();
        Box::pin(async move {
            let n = c.fetch_add(1, Ordering::SeqCst);
            if n < 2 {
                // Network wraps reqwest::Error, so a string-carrying
                // network-class error (exit code 4) is used instead.
                Err(VtCliError::ConnectRpc("transient".to_string()))
            } else {
                Ok("completed".to_string())
            }
        }) as futures::future::BoxFuture<'static, vt_cli::error::Result<String>>
    };
    let job = wait_for_terminal(
        fetch,
        |s| terminal_status(s),
        Duration::from_millis(5),
        0,
        |_| {},
    )
    .await
    .unwrap();
    assert_eq!(job, "completed");
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn wait_returns_last_fetch_error_on_deadline() {
    let fetch = || {
        Box::pin(async { Err(VtCliError::ConnectRpc("down".to_string())) })
            as futures::future::BoxFuture<'static, vt_cli::error::Result<String>>
    };
    let err = wait_for_terminal(
        fetch,
        |s| terminal_status(s),
        Duration::from_millis(5),
        1,
        |_| {},
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("down"), "{err}");
}
