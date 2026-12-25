use std::{panic::AssertUnwindSafe, sync::Arc};

use asp_dot_rust::ApplicationBuilder;

use crate::dependency_injection_tests::services::*;

#[tokio::test]
async fn singleton_resolved_by_trait_is_independent_of_the_concrete_one() {
    let mut builder = ApplicationBuilder::new("TestTraitSingleton");
    builder.service.add_singleton::<CounterService>();
    builder.service.add_singleton_as::<dyn Identified, CounterService>(|service| service);

    let by_trait = builder.service.get_required_service::<dyn Identified>().await;
    let concrete = builder.service.get_required_service::<CounterService>().await;

    assert_ne!(by_trait.identity(), concrete.id);
}

#[tokio::test]
async fn serv_dyn_trait_field_is_injected_through_the_binding() {
    let mut builder = ApplicationBuilder::new("TestServDynTrait");
    builder.service.add_singleton_as::<dyn Greeter, EnglishGreeter>(|service| service);
    builder.service.add_singleton::<GreeterConsumer>();

    let consumer = builder.service.get_required_service::<GreeterConsumer>().await;
    assert_eq!(consumer.greeter.greet(), "hello");
    // must not panic: GreeterConsumer -> dyn Greeter -> EnglishGreeter has no cycle
    builder.service.check_dependency_cycles();
}

#[tokio::test]
async fn transient_bound_to_trait_creates_a_new_instance_on_every_call() {
    let mut builder = ApplicationBuilder::new("TestTraitTransient");
    builder.service.add_transient_as::<dyn Identified, CounterService>(|service| service);

    let first = builder.service.get_required_service::<dyn Identified>().await;
    let second = builder.service.get_required_service::<dyn Identified>().await;

    assert_ne!(first.identity(), second.identity(), "Transient must construct a fresh instance every time");
}

#[tokio::test]
async fn scope_bound_to_trait_is_shared_inside_one_scope_only() {
    let mut builder = ApplicationBuilder::new("TestTraitScope");
    builder.service.add_scoped_as::<dyn Identified, CounterService>(|service| service);

    let first_scope = builder.service.create_scope();
    let root_first = first_scope.get_required_service::<dyn Identified>().await;
    let root_second = first_scope.get_required_service::<dyn Identified>().await;
    assert!(Arc::ptr_eq(&*root_first, &*root_second), "Scope must share the instance within the same scope");

    let child_scope = builder.service.create_scope();
    let child = child_scope.get_required_service::<dyn Identified>().await;
    assert_ne!(root_first.identity(), child.identity(), "A new scope must not reuse the instance of another scope");
}

#[tokio::test]
async fn contains_trait_reflects_binding_state() {
    let mut builder = ApplicationBuilder::new("TestContainsTrait");
    assert!(!builder.service.contains_trait::<dyn Greeter>());

    builder.service.add_singleton_as::<dyn Greeter, EnglishGreeter>(|service| service);
    assert!(builder.service.contains_trait::<dyn Greeter>());
}

#[tokio::test]
#[should_panic(expected = "not found in scope")]
async fn get_service_panics_when_the_trait_was_never_bound() {
    let builder = ApplicationBuilder::new("TestUnboundTrait");
    let _ = builder.service.get_required_service::<dyn Greeter>().await;
}

#[tokio::test]
async fn build_panics_on_cycle_that_goes_through_a_trait() {
    let mut builder = ApplicationBuilder::new("TestTraitCycle");
    builder.service.add_singleton::<TraitCycleA>();
    builder.service.add_singleton_as::<dyn TraitCycleB, TraitCycleBImpl>(|service| service);

    let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
        builder.service.check_dependency_cycles();
    }));
    let payload = result.expect_err("check_dependency_cycles() must panic on a cycle that goes through a trait");
    let message = payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
        .expect("panic payload must be a string");

    assert!(message.contains("Found circular dependency"), "unexpected message: {message}");
    assert!(message.contains("TraitCycleA") && message.contains("TraitCycleBImpl"), "path must name both services: {message}");
}

#[tokio::test]
#[should_panic(expected = "Found circular dependency")]
async fn build_panics_when_a_service_depends_on_the_trait_it_implements() {
    let mut builder = ApplicationBuilder::new("TestTraitSelfCycle");
    builder.service.add_singleton_as::<dyn SelfReferencing, SelfReferencingImpl>(|service| service);

    builder.service.check_dependency_cycles();
}

#[tokio::test]
#[should_panic(expected = "not found in scope")]
async fn dyn_trait_with_extra_auto_traits_is_a_different_type_and_is_not_bound() {
    let mut builder = ApplicationBuilder::new("TestTraitAutoTraits");
    builder.service.add_singleton_as::<dyn Greeter, EnglishGreeter>(|service| service);

    // `dyn Greeter + Send + Sync` has a different TypeId from `dyn Greeter`
    let _ = builder.service.get_required_service::<dyn Greeter + Send + Sync>().await;
}

#[tokio::test]
#[should_panic(expected = "is not bound")]
async fn validation_panics_when_a_serv_dyn_trait_dependency_is_not_bound() {
    let mut builder = ApplicationBuilder::new("TestUnboundDependency");
    builder.service.add_singleton::<GreeterConsumer>();

    builder.service.check_dependency_cycles();
}

#[tokio::test]
async fn single_resolution_prefers_trait_map_and_collection_excludes_concrete_registration() {
    let mut builder = ApplicationBuilder::new("LookupOrder");
    let scope = &mut builder.service;
    scope.add_singleton::<CounterService>();
    let concrete = scope.get_required_service::<CounterService>().await;
    assert!(scope.get_services::<CounterService>().await.is_empty());
    scope.add_singleton_as::<CounterService, CounterService>(|service| service);
    let preferred = scope.get_required_service::<CounterService>().await;
    let all = scope.get_services::<CounterService>().await;
    assert_ne!(concrete.id, preferred.id);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].id, preferred.id);
}

#[test]
#[should_panic(expected = "Found circular dependency")]
fn cycle_takes_precedence_over_a_scoped_capture() {
    let mut builder = ApplicationBuilder::new("cycle_before_lifetime");
    builder.service.add_singleton::<CycleServiceX>();
    builder.service.add_scoped::<CycleServiceY>();
    builder.service.check_dependency_cycles();
}

#[tokio::test]
async fn transient_can_resolve_a_scoped_dependency_in_a_child_scope() {
    let mut builder = ApplicationBuilder::new("transient_in_scope");
    builder.service.add_transient::<WrapperService>();
    builder.service.add_scoped::<CounterService>();
    builder.service.check_dependency_cycles();
    let child = builder.service.create_scope();
    let wrapper = child.get_required_service::<WrapperService>().await;
    assert!(Arc::ptr_eq(&wrapper.inner, &*child.get_required_service::<CounterService>().await));
}

#[tokio::test]
#[should_panic(expected = "from the root provider")]
async fn transient_cannot_resolve_a_scoped_dependency_from_root() {
    let mut builder = ApplicationBuilder::new("transient_from_root");
    builder.validate_scopes(true);
    builder.service.add_transient::<WrapperService>();
    builder.service.add_scoped::<CounterService>();
    builder.service.check_dependency_cycles();
    builder.service.get_required_service::<WrapperService>().await;
}

#[test]
#[should_panic(expected = "Captive dependency")]
fn singleton_cannot_capture_a_scoped_trait() {
    let mut builder = ApplicationBuilder::new("ScopedGreeter");
    builder.validate_scopes(true);
    builder.service.add_scoped_as::<dyn Greeter, EnglishGreeter>(|service| service);
    builder.service.add_singleton::<GreeterConsumer>();
    builder.service.check_dependency_cycles();
}

#[test]
#[should_panic(expected = "Captive dependency")]
fn singleton_cannot_capture_a_keyed_scoped_trait() {
    let mut builder = ApplicationBuilder::new("ScopedEmail");
    builder.validate_scopes(true);
    builder.service.add_keyed_scoped_as::<dyn Notifier, EmailNotifier>("email", |service| service);
    builder.service.add_singleton::<InjectNotifierConsumer>();
    builder.service.check_dependency_cycles();
}
