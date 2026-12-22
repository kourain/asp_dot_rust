use asp_dot_rust::tokio_when_all;

async fn value(value: u32) -> Result<u32, &'static str> {
    tokio::task::yield_now().await;
    Ok(value)
}

async fn failure() -> Result<u32, &'static str> {
    Err("failed")
}

#[tokio::test]
async fn tokio_when_all_joins_results_and_stops_at_the_first_error() {
    assert_eq!(tokio_when_all!(value(1)), Ok((1,)));
    assert_eq!(tokio_when_all!(value(1), value(2), value(3),), Ok((1, 2, 3)));
    assert_eq!(tokio_when_all!(std::future::pending::<Result<(), _>>(), failure()), Err("failed"));
}
