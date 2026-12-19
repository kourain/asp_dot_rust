use std::time::Duration;

use asp_dot_rust::{Application, ApplicationBuilder, configuration::HostBuilder};

use crate::dependency_injection_tests::services::*;

mod controller {
    use super::Notifier;
    use asp_dot_rust::{
        AspResult,
        api_controller,
        controller::{ActionResult, get, results::ok},
        dependency_injection::Serv,
        http_context::HttpContext,
        macros::{controller_inject, controller_route},
    };

    api_controller!(NotifierController {});

    #[controller_route]
    #[controller_inject]
    impl NotifierController {
        fn new(http_context: HttpContext, #[di(key = "email")] _: Serv<dyn Notifier>) -> Self {
            Self { http_context }
        }

        #[get("/notifier")]
        async fn get(&self) -> AspResult<impl ActionResult> {
            ok("ok")
        }
    }
}

#[tokio::test]
async fn controller_startup_requires_the_requested_trait_key() {
    let mut builder = ApplicationBuilder::new("StartupControllerTrait");
    builder.add_controllers();
    builder.service.add_singleton_as::<dyn Notifier, EmailNotifier>(|service| service);
    builder.service.add_keyed_singleton_as::<dyn Notifier, SmsNotifier>("sms", |service| service);
    let error = startup_error(builder.build()).await;
    assert!(error.contains("NotifierController -> trait") && error.contains("Notifier with key \"email\" is not bound"), "{error}");
}

async fn startup_error(app: Application) -> String {
    let error = tokio::time::timeout(Duration::from_secs(5), tokio::spawn(app.run()))
        .await
        .expect("invalid dependencies should stop startup")
        .expect_err("startup should panic");
    let payload = error.into_panic();
    match payload.downcast::<String>() {
        Ok(message) => *message,
        Err(payload) => payload.downcast_ref::<&str>().expect("expected a startup diagnostic").to_string(),
    }
}

#[tokio::test]
async fn startup_reports_the_path_to_an_unbound_trait() {
    let mut builder = ApplicationBuilder::new("StartupUnboundTrait");
    builder.configuration.update::<HostBuilder>(|host| host.service_provider.validate_on_build = false);
    builder.service.add_singleton::<GreeterConsumer>();

    let error = startup_error(builder.build()).await;
    assert!(error.contains("GreeterConsumer -> trait"), "{error}");
    assert!(error.contains("Greeter is not bound"), "{error}");
}

#[tokio::test]
async fn startup_reports_the_key_of_an_unbound_keyed_trait() {
    let mut builder = ApplicationBuilder::new("StartupUnboundKeyedTrait");
    builder.configuration.update::<HostBuilder>(|host| host.service_provider.validate_on_build = false);
    builder.service.add_singleton::<NotifierConsumer>();
    builder.service.add_singleton_as::<dyn Notifier, EmailNotifier>(|service| service);

    let error = startup_error(builder.build()).await;
    assert!(error.contains("Notifier with key \"sms\" is not bound"), "{error}");
}

#[tokio::test]
async fn startup_rejects_a_middleware_with_an_unbound_keyed_trait() {
    let mut app = ApplicationBuilder::new("StartupMiddlewareTrait").build();
    app.use_middleware::<NotifierMiddleware>();

    let error = startup_error(app).await;
    assert!(error.contains("NotifierMiddleware -> trait") && error.contains("Notifier with key \"email\" is not bound"), "{error}");
}

#[tokio::test]
async fn factory_middleware_requires_only_its_invoke_bindings() {
    let mut builder = ApplicationBuilder::new("StartupFactoryTrait");
    builder.service.add_keyed_singleton_as::<dyn Notifier, EmailNotifier>("email", |service| service);
    let mut app = builder.build();
    // The factory supplies the constructor. invoke_async requests "email" and an empty unkeyed collection.
    app.use_factory(|_| -> NotifierMiddleware { panic!("reached notifier factory") });
    assert_eq!(startup_error(app).await, "reached notifier factory");
}
