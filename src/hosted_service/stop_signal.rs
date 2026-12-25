use std::{future::pending, io};

/// Waits until the user or the system asks the process to stop, and returns the name of the request.
pub(super) async fn stop_signal() -> &'static str {
    tokio::select! {
        () = received(tokio::signal::ctrl_c()) => "Ctrl+C",
        name = system_signal() => name,
    }
}

/// A signal that cannot be observed never arrives.
async fn received(signal: impl Future<Output = io::Result<()>>) {
    if signal.await.is_err() {
        pending::<()>().await;
    }
}

#[cfg(unix)]
async fn system_signal() -> &'static str {
    use tokio::signal::unix::{SignalKind, signal};
    received(async {
        signal(SignalKind::terminate())?.recv().await;
        Ok(())
    })
    .await;
    "SIGTERM"
}

#[cfg(windows)]
async fn system_signal() -> &'static str {
    use tokio::signal::windows::{ctrl_break, ctrl_close, ctrl_shutdown};
    macro_rules! wait_for {
        ($signal:ident) => {
            received(async {
                $signal()?.recv().await;
                Ok(())
            })
        };
    }
    tokio::select! {
        () = wait_for!(ctrl_break) => "Ctrl+Break",
        () = wait_for!(ctrl_close) => "a closed console",
        () = wait_for!(ctrl_shutdown) => "a system shutdown",
    }
}

#[cfg(not(any(unix, windows)))]
async fn system_signal() -> &'static str {
    pending().await
}
