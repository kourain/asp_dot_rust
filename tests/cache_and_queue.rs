use std::{sync::Arc, time::Duration};

use asp_dot_rust::{ApplicationBuilder, prelude::AppQueueService, services::memory_cache::MemoryCacheService};

#[tokio::test]
async fn expired_cache_entries_miss_before_cleanup_and_can_be_refreshed() {
    let cache = MemoryCacheService::default();
    cache.set("sync", 1_u32, Some(0));
    cache.set("async", 2_u32, Some(0));
    assert_eq!(cache.get::<u32>("sync"), None);
    assert_eq!(cache.get_or_update("sync", || 3_u32, Some(60)), 3);
    assert_eq!(cache.get_or_update_async("async", async || 4_u32, None).await, Some(4));

    cache.release_expired_cache();
    assert_eq!(cache.get_or_update::<u32, _>("sync", || panic!("unexpired entry should be reused"), None), 3);
    assert_eq!(cache.get::<u32>("async"), Some(4));
}

#[tokio::test]
async fn unrepresentable_expiration_never_expires() {
    let cache = MemoryCacheService::default();
    cache.set("set", 1_u32, Some(u64::MAX));
    assert_eq!(cache.get::<u32>("set"), Some(1));
    assert_eq!(cache.get_or_update("sync", || 2_u32, Some(u64::MAX)), 2);
    assert_eq!(cache.get_or_update_async("async", async || 3_u32, Some(u64::MAX)).await, Some(3));
    cache.release_expired_cache();
    assert_eq!((cache.get::<u32>("set"), cache.get::<u32>("sync"), cache.get::<u32>("async")), (Some(1), Some(2), Some(3)));
}

#[test]
fn sync_factory_can_update_the_same_key() {
    let cache = MemoryCacheService::default();
    let result = cache.get_or_update("value", || {
        cache.set("value", 7_u32, None);
        5_u32
    }, None);
    assert_eq!(result, 7);
}

#[tokio::test]
async fn expired_write_during_async_factory_does_not_replace_its_result() {
    let cache = MemoryCacheService::default();
    let result = cache
        .get_or_update_async(
            "value",
            async || {
                cache.set("value", 1_u32, Some(0));
                2_u32
            },
            None,
        )
        .await;
    assert_eq!(result, Some(2));
    assert_eq!(cache.get::<u32>("value"), Some(2));
}

#[tokio::test]
async fn cache_factory_can_read_the_same_type_and_preserves_a_competing_write() {
    let cache = Arc::new(MemoryCacheService::default());
    assert_eq!(cache.get_or_update_async("source", async || 5_u32, None).await, Some(5));
    let reader = cache.clone();
    let result = cache.get_or_update_async(
        "result",
        async || {
            // A separate thread lets the timeout fire even if a synchronous cache lock blocks the read.
            tokio::task::spawn_blocking(move || {
                let source = reader.get::<u32>("source").unwrap();
                reader.set("result", source + 1, None);
                source
            })
            .await
            .unwrap()
        },
        None,
    );

    assert_eq!(tokio::time::timeout(Duration::from_secs(5), result).await.expect("factory blocked on the cache"), Some(6));
    let hit = cache.get_or_update_async::<u32, _>("result", async || panic!("factory ran on a cache hit"), None).await;
    assert_eq!(hit, Some(6));
}

#[tokio::test]
async fn shared_queue_retains_the_first_item_and_dequeues_in_fifo_order() {
    struct Jobs;
    struct OtherJobs;

    let mut builder = ApplicationBuilder::new("AppQueueTest");
    builder.add_app_queue();
    let producer = builder.service.get_required_service::<AppQueueService>().await;
    let consumer = builder.service.get_required_service::<AppQueueService>().await;
    producer.add_queue_async::<Jobs, _>(10_u32).await;
    producer.add_queue_async::<OtherJobs, _>(99_u32).await;
    producer.add_queue_async::<Jobs, _>("message").await;
    producer.add_queue_async::<Jobs, _>(20_u32).await;

    assert!(consumer.de_queue_async::<Jobs, u32>(0).await.is_empty());
    assert_eq!(consumer.de_queue_async::<Jobs, u32>(1).await, [10]);
    assert_eq!(consumer.de_queue_async::<Jobs, u32>(5).await, [20]);
    assert!(consumer.de_queue_async::<Jobs, u32>(1).await.is_empty());
    assert_eq!(consumer.de_queue_async::<OtherJobs, u32>(1).await, [99]);
    assert_eq!(consumer.de_queue_async::<Jobs, &str>(1).await, ["message"]);
}
