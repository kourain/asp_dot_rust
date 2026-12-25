use super::services::{CounterService, CycleServiceX, CycleServiceY, Identified, WrapperOwnerService, WrapperService};
use asp_dot_rust::{ApplicationBuilder, configuration::{Environment, HostBuilder}, services::service_provider::ServiceType};
use std::sync::Arc;

#[test]
fn scope_validation_defaults_to_enabled_in_all_environments_and_explicit_settings_win() {
    for environment in [Environment::Development, Environment::Staging, Environment::Production] {
        for override_value in [None, Some(true), Some(false)] {
            let mut builder = ApplicationBuilder::new("validation");
            if let Some(enabled) = override_value {
                builder.validate_scopes(enabled);
                assert_eq!(builder.service.scope_validation_enabled(), enabled);
            }
            builder.configuration.insert::<Environment>(|mode| *mode = environment);
            assert_eq!(builder.environment().is_development(), environment == Environment::Development);
            assert_eq!(builder.environment().is_staging(), environment == Environment::Staging);
            assert_eq!(builder.environment().is_production(), environment == Environment::Production);
            let app = builder.build();
            assert_eq!(app.environment(), environment);
            let root = app.service_provider;
            let expected = override_value.unwrap_or(true);
            assert_eq!(root.scope_validation_enabled(), expected);
            assert_eq!(root.create_scope().scope_validation_enabled(), expected);
        }
    }
}

#[tokio::test]
#[should_panic(expected = "from the root provider")]
async fn development_rejects_a_root_scoped_collection() {
    let mut builder = ApplicationBuilder::new("scoped_collection");
    builder.configuration.insert::<Environment>(|mode| *mode = Environment::Development);
    builder.service.add_keyed_scoped_as::<dyn Identified, CounterService>("counter", |value| value);
    builder.build().service_provider.get_keyed_services::<dyn Identified>("counter").await;
}

#[test]
#[should_panic(expected = "Captive dependency")]
fn development_checks_scoped_constructor_dependencies_at_build() {
    let mut builder = ApplicationBuilder::new("development");
    builder.configuration.insert::<Environment>(|mode| *mode = Environment::Development);
    builder.service.add_scoped::<CounterService>();
    builder.service.add_singleton::<WrapperService>();
    builder.build();
}

#[test]
#[should_panic(expected = "is not registered")]
fn production_checks_missing_dependencies_at_build_by_default() {
    let mut builder = ApplicationBuilder::new("build_validation");
    builder.configuration.insert::<Environment>(|mode| *mode = Environment::Production);
    builder.service.add_singleton::<WrapperService>();
    builder.build();
}

#[test]
#[should_panic(expected = "Captive dependency")]
fn staging_checks_scoped_dependencies_at_build_by_default() {
    let mut builder = ApplicationBuilder::new("staging");
    builder.configuration.insert::<Environment>(|mode| *mode = Environment::Staging);
    builder.service.add_scoped::<CounterService>();
    builder.service.add_singleton::<WrapperService>();
    builder.build();
}

#[tokio::test]
async fn host_builder_updates_compose_and_defer_build_validation() {
    let mut builder = ApplicationBuilder::new("deferred_validation");
    builder.configuration.insert::<Environment>(|mode| *mode = Environment::Development);
    builder.service.add_scoped::<CounterService>();
    builder.service.add_singleton::<WrapperService>();
    builder.configuration.update::<HostBuilder>(|host| host.service_provider.validate_scopes = false);
    builder.configuration.update::<HostBuilder>(|host| host.service_provider.validate_on_build = false);
    let app = builder.build();
    assert!(!app.service_provider.scope_validation_enabled());
    let host = app.service_provider.get_required_service::<asp_dot_rust::services::configuration::ConfigurationService>().await.get::<HostBuilder>().capture().unwrap();
    assert!(!host.service_provider.validate_scopes && !host.service_provider.validate_on_build);
    app.service_provider.get_required_service::<CounterService>().await;
}

#[tokio::test]
#[should_panic(expected = "Captive dependency")]
async fn scope_validation_rejects_captive_singleton_at_resolution_without_build_validation() {
    let mut builder = ApplicationBuilder::new("deferred_child");
    builder.configuration.update::<HostBuilder>(|host| host.service_provider.validate_on_build = false);
    builder.service.add_scoped::<CounterService>();
    builder.service.add_singleton::<WrapperService>();
    let child = builder.build().service_provider.create_scope();
    child.get_required_service::<WrapperService>().await;
}

#[tokio::test]
#[should_panic(expected = "WrapperOwnerService -> dependency_injection::dependency_injection_tests::services::WrapperService -> dependency_injection::dependency_injection_tests::services::CounterService")]
async fn scope_validation_rejects_indirect_captive_singleton_registered_after_build() {
    let mut builder = ApplicationBuilder::new("late_singleton");
    builder.service.add_scoped::<CounterService>();
    builder.service.add_transient::<WrapperService>();
    let mut child = builder.build().service_provider.create_scope();
    child.add_singleton::<WrapperOwnerService>();
    child.get_required_service::<WrapperOwnerService>().await;
}

#[tokio::test]
async fn disabling_both_checks_allows_singleton_first_resolved_in_a_child() {
    let mut builder = ApplicationBuilder::new("unchecked_child");
    builder.configuration.update::<HostBuilder>(|host| {
        host.service_provider.validate_scopes = false;
        host.service_provider.validate_on_build = false;
    });
    builder.service.add_scoped::<CounterService>();
    builder.service.add_singleton::<WrapperService>();
    let child = builder.build().service_provider.create_scope();
    let wrapper = child.get_required_service::<WrapperService>().await;
    assert!(Arc::ptr_eq(&wrapper.inner, &*child.get_required_service::<CounterService>().await));
}

#[tokio::test]
#[should_panic(expected = "Captive dependency")]
async fn build_checks_singletons_already_created_by_a_child() {
    let mut builder = ApplicationBuilder::new("early_child");
    builder.service.add_scoped::<CounterService>();
    builder.service.add_singleton::<WrapperService>();
    builder.service.create_scope().get_required_service::<WrapperService>().await;
    builder.build();
}

#[tokio::test]
async fn build_validation_can_run_without_scope_validation() {
    let mut builder = ApplicationBuilder::new("independent_checks");
    builder.configuration.insert::<Environment>(|mode| *mode = Environment::Development);
    builder.configuration.update::<HostBuilder>(|host| {
        host.service_provider.validate_scopes = false;
        host.service_provider.validate_on_build = true;
    });
    builder.service.add_scoped::<CounterService>();
    builder.service.add_singleton::<WrapperService>();
    let app = builder.build();
    let wrapper = app.service_provider.get_required_service::<WrapperService>().await;
    assert!(Arc::ptr_eq(&wrapper.inner, &*app.service_provider.get_required_service::<CounterService>().await));
}

#[tokio::test]
async fn production_can_explicitly_disable_scope_validation() {
    let mut builder = ApplicationBuilder::new("production");
    builder.configuration.insert::<Environment>(|mode| *mode = Environment::Production);
    builder.validate_scopes(false);
    builder.service.add_scoped::<CounterService>();
    builder.service.add_singleton::<WrapperService>();
    let root = builder.build().service_provider;
    root.check_dependency_cycles();
    let first = root.get_required_service::<CounterService>().await;
    assert!(Arc::ptr_eq(&first, &*root.get_required_service::<CounterService>().await));
    assert!(Arc::ptr_eq(&first, &root.get_required_service::<WrapperService>().await.inner));
    let child = root.create_scope();
    let local = child.get_required_service::<CounterService>().await;
    assert!(!Arc::ptr_eq(&first, &local));
    assert!(Arc::ptr_eq(&local, &*child.get_required_service::<CounterService>().await));
}

#[tokio::test]
#[should_panic(expected = "from the root provider")]
async fn root_rejects_prebuilt_scoped_instances() {
    let mut builder = ApplicationBuilder::new("root");
    builder.service.add_instance(Arc::new(CounterService::new()), ServiceType::Scoped);
    builder.build().service_provider.get_required_service::<CounterService>().await;
}

#[tokio::test]
async fn child_can_resolve_its_own_prebuilt_scoped_instance() {
    let mut child = ApplicationBuilder::new("child").build().service_provider.create_scope();
    let instance = Arc::new(CounterService::new());
    child.add_instance(instance.clone(), ServiceType::Scoped);
    assert!(Arc::ptr_eq(&instance, &*child.get_required_service::<CounterService>().await));
}

#[tokio::test]
async fn prebuilt_singleton_does_not_require_constructor_registrations() {
    let mut builder = ApplicationBuilder::new("prebuilt_singleton");
    let mut child = builder.service.create_scope();
    child.add_scoped::<CounterService>();
    let instance = Arc::new(WrapperService { inner: child.get_required_service::<CounterService>().await });
    builder.service.add_instance(instance.clone(), ServiceType::Singleton);
    let root = builder.build().service_provider;
    assert!(Arc::ptr_eq(&instance, &*root.get_required_service::<WrapperService>().await));
}

#[tokio::test]
async fn root_can_resolve_prebuilt_scoped_instances_with_validation_disabled() {
    let mut builder = ApplicationBuilder::new("root_without_validation");
    builder.validate_scopes(false);
    let supplied = Arc::new(CounterService::new());
    builder.service.add_instance(supplied.clone(), ServiceType::Scoped);
    let root = builder.build().service_provider;
    assert!(Arc::ptr_eq(&supplied, &*root.get_required_service::<CounterService>().await));
    assert!(!Arc::ptr_eq(&supplied, &*root.create_scope().get_required_service::<CounterService>().await));
}

#[test]
#[should_panic(expected = "Found circular dependency")]
fn disabling_scope_validation_keeps_cycle_detection() {
    let mut builder = ApplicationBuilder::new("cycle");
    builder.validate_scopes(false);
    builder.service.add_singleton::<CycleServiceX>();
    builder.service.add_scoped::<CycleServiceY>();
    builder.service.check_dependency_cycles();
}

#[test]
#[should_panic(expected = "is not registered")]
fn disabling_scope_validation_keeps_registration_checks() {
    let mut builder = ApplicationBuilder::new("registration");
    builder.validate_scopes(false);
    builder.service.add_singleton::<WrapperService>();
    builder.service.check_dependency_cycles();
}
