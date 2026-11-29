use crate::macros::inject;
use dashmap::DashMap;
use std::{
    any::{Any, TypeId},
    collections::VecDeque,
};
type BoxAny = Box<dyn Any + Send + Sync>;
#[derive(Default)]
pub struct AppQueueService {
    _queue: DashMap<(TypeId, TypeId), VecDeque<BoxAny>>,
}

#[inject]
impl AppQueueService {
    pub fn new() -> Self {
        AppQueueService::default()
    }
    pub async fn add_queue_async<S, V>(&self, value: V)
    where
        S: 'static,
        V: Any + Send + Sync,
    {
        let queue_key = (TypeId::of::<S>(), TypeId::of::<V>());
        self._queue.entry(queue_key).or_default().push_back(Box::new(value));
    }

    pub async fn de_queue_async<S, V>(&self, count: usize) -> Vec<V>
    where
        S: 'static,
        V: 'static,
    {
        let queue_key = (TypeId::of::<S>(), TypeId::of::<V>());
        let Some(mut queue) = self._queue.get_mut(&queue_key) else {
            return Vec::new();
        };
        let count = count.min(queue.len());
        queue.drain(..count).map(|value| *value.downcast::<V>().expect("queue value matches its TypeId")).collect()
    }
}
