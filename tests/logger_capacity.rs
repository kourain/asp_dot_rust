//! The log channel is created once per process, so this file must keep a single test.
use asp_dot_rust::logging::{LOGGER, LogCommand};

#[tokio::test]
async fn zero_logger_capacity_still_delivers_logs() {
    LOGGER::disable_default_logger();
    LOGGER::set_logger_capacity(0);
    let mut receiver = LOGGER::spawn_log_receiver();
    LOGGER::info("delivered");
    assert!(matches!(receiver.recv().await.unwrap(), LogCommand::Log(entry) if entry.message == "delivered"));
}
