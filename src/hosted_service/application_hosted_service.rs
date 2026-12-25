use std::{collections::HashMap, pin::Pin};

use super::stop_signal::stop_signal;
use crate::{
    Application, ApplicationBuilder,
    configuration::HostBuilder,
    dependency_injection::{CfgRequire, DependencyInjectableService, Serv},
    hosted_service::{ApplicationLifetime, BackGroundService},
    logging::LOGGER,
    macros::DependencyInjectableService,
    services::service_provider::ServiceProviderScope,
};
use tokio::task::{Id, JoinSet};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub type HostedServiceFactory = Box<dyn FnOnce(&ServiceProviderScope) -> BoxFuture<'_, Box<dyn BackGroundService>> + Send + Sync>;

pub type ApplicationHostedService = Vec<(&'static str, HostedServiceFactory)>;

/// The services that are still running, with their names.
#[derive(Default)]
struct RunningServices {
    tasks: JoinSet<()>,
    names: HashMap<Id, &'static str>,
}

impl RunningServices {
    /// Waits until every service has returned. A panic of a service ends the others and continues here.
    async fn wait(&mut self) {
        while let Some(result) = self.tasks.join_next_with_id().await {
            match result {
                Ok((id, ())) => _ = self.names.remove(&id),
                Err(error) => {
                    self.tasks.shutdown().await;
                    match error.try_into_panic() {
                        Ok(payload) => std::panic::resume_unwind(payload),
                        Err(error) => panic!("Error occurred while running a hosted service: {error}"),
                    }
                }
            }
        }
    }
}

#[derive(DependencyInjectableService)]
struct Host {
    lifetime: Serv<ApplicationLifetime>,
    options: CfgRequire<HostBuilder>,
}

impl Application {
    pub(crate) async fn run_hosted_services(hosted_services: ApplicationHostedService, service_provider: &ServiceProviderScope) {
        let Host { lifetime, options } = Host::inject(service_provider).await;
        let shutdown_timeout = options.shutdown_timeout;
        let services = futures::future::join_all(hosted_services.into_iter().map(|(name, factory)| async move { (name, factory(service_provider).await) })).await;

        let mut running = RunningServices::default();
        for (name, mut service) in services {
            let stopping = lifetime.web_host_stopped.child_token();
            let task = running.tasks.spawn(async move {
                LOGGER::info(format!("Starting background service: {name}"));
                service.invoke_with_token_async(stopping).await;
            });
            running.names.insert(task.id(), name);
        }

        let stopping = lifetime.stopping();
        tokio::select! {
            () = running.wait() => return,
            signal = stop_signal() => {
                LOGGER::info(format!("Received {signal}"));
                lifetime.stop();
            }
            () = stopping.cancelled() => {}
        }
        LOGGER::info("Application is shutting down");
        let reason = tokio::select! {
            biased;
            () = running.wait() => return,
            signal = stop_signal() => format!("Received {signal} again"),
            () = tokio::time::sleep(shutdown_timeout) => format!("The shutdown timeout of {} seconds is over", shutdown_timeout.as_secs_f32()),
        };
        let names = running.names.values().copied().collect::<Vec<_>>().join(", ");
        LOGGER::warn(format!("{reason}, ending services that are still running: {names}"));
        running.tasks.shutdown().await;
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
