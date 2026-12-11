use std::pin::Pin;

use crate::{Application, ApplicationBuilder, hosted_service::BackGroundService, logging::LOGGER, services::service_provider::ServiceProviderScope};
use tokio::task::JoinSet;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub type HostedServiceFactory = Box<dyn FnOnce(&ServiceProviderScope) -> BoxFuture<'_, Box<dyn BackGroundService>> + Send + Sync>;

pub type ApplicationHostedService = Vec<(&'static str, HostedServiceFactory)>;
impl Application {
    pub(crate) async fn run_hosted_services(hosted_services: ApplicationHostedService, service_provider: &ServiceProviderScope) {
        let services = futures::future::join_all(hosted_services.into_iter().map(|(name, factory)| async move { (name, factory(service_provider).await) })).await;

        let mut tasks = JoinSet::new();
        for (name, mut service) in services {
            tasks.spawn(async move {
                LOGGER::info(format!("Starting background service: {name}"));
                service.invoke_async().await;
            });
        }
        while let Some(result) = tasks.join_next().await {
            match result {
                Ok(_) => continue,
                Err(error) => {
                    tasks.shutdown().await;
                    match error.try_into_panic() {
                        Ok(payload) => std::panic::resume_unwind(payload),
                        Err(error) => panic!("Error occurred while running a hosted service: {error}"),
                    }
                }
            }
        }
    }
}

impl ApplicationBuilder {
    pub fn add_hosted_service<T>(&mut self) -> &mut Self
    where
        T: BackGroundService + 'static,
    {
        self.hosted_services.push((
            std::any::type_name::<T>(),
            Box::new(|container| {
                Box::pin(async move {
                    let service = T::inject(container).await;
                    Box::new(service) as Box<dyn BackGroundService>
                })
            }),
        ));
        self
    }
}
