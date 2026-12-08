//! Job polling shared by train/eval/tune --wait and train status --watch.

use std::time::Duration;

/// Fixed poll interval for --wait/--watch (no tuning knob; spec §G).
pub const POLL_INTERVAL_SECS: u64 = 5;

/// Lowercase `status` string -> terminal outcome. Ok(()) = success terminal;
/// Err(()) = failure terminal; None = keep polling.
pub fn terminal_status(status: &str) -> Option<std::result::Result<(), ()>> {
    match status.to_lowercase().as_str() {
        "completed" | "success" => Some(Ok(())),
        "failed" | "error" | "cancelled" | "canceled" | "stopped" => Some(Err(())),
        _ => None,
    }
}

/// Poll `fetch` every `interval` until `is_terminal` says stop or the timeout
/// (0 = forever) elapses. Timeout/failure terminal surface as Api errors.
/// A fetch error is treated as transient: it is retried after `interval`
/// until the deadline, and deadline expiry returns the last fetch error.
pub async fn wait_for_terminal<T>(
    mut fetch: impl FnMut() -> futures::future::BoxFuture<'static, crate::error::Result<T>>,
    is_terminal: impl Fn(&T) -> Option<std::result::Result<(), ()>>,
    interval: Duration,
    timeout_secs: u64,
    mut on_poll: impl FnMut(&T),
) -> crate::error::Result<T> {
    let deadline =
        (timeout_secs != 0).then(|| std::time::Instant::now() + Duration::from_secs(timeout_secs));
    loop {
        let state = match fetch().await {
            Ok(state) => state,
            Err(e) => {
                if let Some(d) = deadline {
                    if std::time::Instant::now() >= d {
                        return Err(e);
                    }
                }
                eprintln!("fetch failed, retrying: {e}");
                tokio::time::sleep(interval).await;
                continue;
            }
        };
        on_poll(&state);
        match is_terminal(&state) {
            Some(Ok(())) => return Ok(state),
            Some(Err(())) => {
                return Err(crate::error::VtCliError::Api(
                    "job reached a failed terminal state".to_string(),
                ))
            }
            None => {}
        }
        if let Some(d) = deadline {
            if std::time::Instant::now() >= d {
                return Err(crate::error::VtCliError::Api(
                    "timed out waiting for job".to_string(),
                ));
            }
        }
        tokio::time::sleep(interval).await;
    }
}
