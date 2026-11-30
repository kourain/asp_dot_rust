use std::time::Duration;

use asp_dot_rust::{Application, ApplicationBuilder};

use crate::dependency_injection_tests::services::*;

async fn startup_error(app: Application) -> String {
    let error = tokio::time::timeout(Duration::from_secs(5), tokio::spawn(app.run()))
        .await
        .expect("invalid dependencies should stop startup")
        .expect_err("startup should panic");
    *error.into_panic().downcast::<String>().expect("expected a startup diagnostic")
}

#[tokio::test]
async fn startup_reports_the_path_to_an_unbound_trait() {
    let mut builder = ApplicationBuilder::new("StartupUnboundTrait");
    builder.service.add_singleton::<GreeterConsumer>();

    let error = startup_error(builder.build()).await;
    assert!(error.contains("GreeterConsumer -> trait"), "{error}");
    assert!(error.contains("Greeter is not bound"), "{error}");
}

#[tokio::test]
async fn startup_reports_the_key_of_an_unbound_keyed_trait() {
    let mut builder = ApplicationBuilder::new("StartupUnboundKeyedTrait");
    builder.service.add_singleton::<NotifierConsumer>();
    builder.service.add_singleton::<EmailNotifier>();
    builder.service.bind_trait::<EmailNotifier, dyn Notifier>(|service| service);

    let error = startup_error(builder.build()).await;
    assert!(error.contains("Notifier with key \"sms\" is not bound"), "{error}");
}

#[tokio::test]
async fn startup_rejects_a_middleware_with_an_unbound_keyed_trait() {
    let mut app = ApplicationBuilder::new("StartupMiddlewareTrait").build();
    app.add_middleware::<NotifierMiddleware>();

    let error = startup_error(app).await;
    assert!(error.contains("not found in scope") && error.contains("with key \"sms\""), "{error}");
}
