use crate::{
    dependency_injection::{CfgOption, CfgReload, CfgRequire, Serv, Servs},
    services::{configuration::ConfigurationService, service_provider::ServiceProviderScope},
};
use std::future::Future;

/// A value a middleware can receive from the request scope, see `ApplicationBuilder::inject_invoke`.
/// Resolution follows the core container: a missing service or required configuration panics.
pub trait FromServices: Sized {
    fn from_services(scope: &ServiceProviderScope) -> impl Future<Output = Self>;
}

impl<T: ?Sized + Send + Sync + 'static> FromServices for Serv<T> {
    async fn from_services(scope: &ServiceProviderScope) -> Self {
        scope.get_service::<T>().await
    }
}

impl<T: ?Sized + Send + Sync + 'static> FromServices for Servs<T> {
    async fn from_services(scope: &ServiceProviderScope) -> Self {
        scope.get_services::<T>().await
    }
}

impl<T: Send + Sync + 'static> FromServices for CfgReload<T> {
    async fn from_services(scope: &ServiceProviderScope) -> Self {
        scope.get_service::<ConfigurationService>().await.get::<T>()
    }
}

impl<T: Send + Sync + 'static> FromServices for CfgOption<T> {
    async fn from_services(scope: &ServiceProviderScope) -> Self {
        CfgReload::<T>::from_services(scope).await.capture()
    }
}

impl<T: Send + Sync + 'static> FromServices for CfgRequire<T> {
    async fn from_services(scope: &ServiceProviderScope) -> Self {
        CfgOption::<T>::from_services(scope).await.unwrap()
    }
}

impl FromServices for () {
    async fn from_services(_: &ServiceProviderScope) -> Self {}
}

macro_rules! tuple_from_services {
    ($($name:ident),+) => {
        impl<$($name: FromServices),+> FromServices for ($($name,)+) {
            async fn from_services(scope: &ServiceProviderScope) -> Self {
                ($($name::from_services(scope).await,)+)
            }
        }
    };
}
tuple_from_services!(A);
tuple_from_services!(A, B);
tuple_from_services!(A, B, C);
tuple_from_services!(A, B, C, D);
