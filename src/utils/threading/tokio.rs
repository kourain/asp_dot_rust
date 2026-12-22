/// await all until any error occurs, or all succeed
#[macro_export]
macro_rules! tokio_when_all {
    ($($futures:expr),+ $(,)?) => {
        $crate::third_party::tokio::try_join!($($futures),+)
    };
}