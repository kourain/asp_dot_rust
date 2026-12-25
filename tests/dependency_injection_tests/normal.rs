use crate::dependency_injection_tests::services::*;
use asp_dot_rust::ApplicationBuilder;
use std::sync::Arc;

#[tokio::test]
async fn singleton_returns_the_same_instance_on_every_call() {
    let mut builder = ApplicationBuilder::new("TestSingleton");
    builder.service.add_singleton::<CounterService>();

    let first = builder.service.get_required_service::<CounterService>().await;
    let second = builder.service.get_required_service::<CounterService>().await;

    assert!(Arc::ptr_eq(&first, &second), "Singleton must resolve to the same Arc on every call");
    assert_eq!(first.id, second.id, "Singleton must not be constructed more than once");
}

#[tokio::test]
async fn overriding_an_inherited_singleton_warns_and_keeps_the_parent_instance() {
    use asp_dot_rust::logging::{LOGGER, LogCommand, LogLevel};
    use asp_dot_rust::services::service_provider::ServiceProviderScope;

    let mut logs = LOGGER::spawn_log_receiver();
    let mut root = ServiceProviderScope::default();
    root.add_singleton::<CounterService>();
    let mut child = root.create_scope();
    let inherited = child.get_required_service::<CounterService>().await;
    child.add_singleton::<CounterService>();

    let mut warnings = 0;
    while let Ok(command) = logs.try_recv() {
        if let LogCommand::Log(info) = command
            && info.level == LogLevel::Warn
            && info.message.contains(std::any::type_name::<CounterService>())
            && info.message.contains("inherited singleton")
        {
            warnings += 1;
        }
    }
    assert_eq!(warnings, 1);

    let parent = root.get_required_service::<CounterService>().await;
    let local = child.get_required_service::<CounterService>().await;
    let descendant = child.create_scope().get_required_service::<CounterService>().await;
    assert!(Arc::ptr_eq(&parent, &inherited));
    assert!(!Arc::ptr_eq(&parent, &local));
    assert!(Arc::ptr_eq(&local, &descendant));
}

#[tokio::test]
async fn transient_returns_a_new_instance_on_every_call() {
    let mut builder = ApplicationBuilder::new("TestTransient");
    builder.service.add_transient::<CounterService>();

    let first = builder.service.get_required_service::<CounterService>().await;
    let second = builder.service.get_required_service::<CounterService>().await;

    assert!(!Arc::ptr_eq(&first, &second), "Transient must resolve to a new Arc on every call");
    assert_ne!(first.id, second.id, "Transient must construct a fresh instance every time");
}

#[tokio::test]
async fn scope_shares_the_instance_within_one_scope_but_not_across_scopes() {
    let mut builder = ApplicationBuilder::new("TestScope");
    builder.service.add_scoped::<CounterService>();

    // Two calls within the same scope must return the same instance.
    let first_scope = builder.service.create_scope();
    let root_first = first_scope.get_required_service::<CounterService>().await;
    let root_second = first_scope.get_required_service::<CounterService>().await;
    assert!(Arc::ptr_eq(&root_first, &root_second), "Scope must share the instance within the same scope");

    // A fresh scope (e.g. a new incoming request) must get its own instance.
    let child_scope = builder.service.create_scope();
    let child_first = child_scope.get_required_service::<CounterService>().await;

    assert!(!Arc::ptr_eq(&root_first, &child_first), "A new scope must not reuse the instance created in a previous scope");
}

#[tokio::test]
async fn nested_dependency_resolves_through_the_same_scope() {
    let mut builder = ApplicationBuilder::new("TestNestedDependency");
    builder.service.add_singleton::<CounterService>();
    builder.service.add_singleton::<WrapperService>();

    let wrapper = builder.service.get_required_service::<WrapperService>().await;
    let direct = builder.service.get_required_service::<CounterService>().await;

    assert!(
        Arc::ptr_eq(&wrapper.inner, &direct),
        "A service resolved as a constructor dependency must be the same Singleton instance as one resolved directly"
    );
}

#[tokio::test]
async fn di_default_fields_are_defaulted_while_dependencies_still_inject() {
    let mut builder = ApplicationBuilder::new("TestDiDefault");
    builder.service.add_singleton::<CounterService>();
    builder.service.add_singleton::<DiDefaultService>();

    let service = builder.service.get_required_service::<DiDefaultService>().await;
    let direct = builder.service.get_required_service::<CounterService>().await;

    assert_eq!(service.label, String::default(), "A #[di(default)] field must be built with Default::default()");
    assert_eq!(service.call_count, u32::default(), "A #[di(default)] field must be built with Default::default()");
    assert!(
        Arc::ptr_eq(&service.inner, &direct),
        "Marking other fields #[di(default)] must not stop the wrapper fields from being injected normally"
    );
}

#[tokio::test]
async fn contains_service_reflects_registration_state() {
    let mut builder = ApplicationBuilder::new("TestContainsService");

    assert!(!builder.service.contains_service::<CounterService>());
    builder.service.add_singleton::<CounterService>();
    assert!(builder.service.contains_service::<CounterService>());
}

#[tokio::test]
#[should_panic(expected = "Service")]
async fn get_service_panics_when_the_type_was_never_registered() {
    let builder = ApplicationBuilder::new("TestUnregisteredService");
    // CounterService was never added to the scope, so this must panic rather
    // than silently returning a default value.
    let _ = builder.service.get_required_service::<CounterService>().await;
}
