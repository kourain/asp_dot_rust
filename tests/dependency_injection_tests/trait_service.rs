use std::{panic::AssertUnwindSafe, sync::Arc};

use asp_dot_rust::ApplicationBuilder;

use crate::dependency_injection_tests::services::*;

#[tokio::test]
async fn singleton_resolved_by_trait_is_the_same_instance_as_the_concrete_one() {
    let mut builder = ApplicationBuilder::new("TestTraitSingleton");
    builder.service.add_singleton::<CounterService>();
    builder.service.bind_trait::<CounterService, dyn Identified>(|service| service);

    let by_trait = builder.service.get_trait_service::<dyn Identified>().await;
    let concrete = builder.service.get_service::<CounterService>().await;

    assert_eq!(by_trait.identity(), concrete.id, "Trait and concrete resolution must share the Singleton");
}

#[tokio::test]
async fn serv_dyn_trait_field_is_injected_through_the_binding() {
    let mut builder = ApplicationBuilder::new("TestServDynTrait");
    builder.service.add_singleton::<EnglishGreeter>();
    builder.service.bind_trait::<EnglishGreeter, dyn Greeter>(|service| service);
    builder.service.add_singleton::<GreeterConsumer>();

    let consumer = builder.service.get_service::<GreeterConsumer>().await;
    assert_eq!(consumer.greeter.greet(), "hello");
    // must not panic: GreeterConsumer -> dyn Greeter -> EnglishGreeter has no cycle
    builder.service.check_dependency_cycles();
}

#[tokio::test]
async fn transient_bound_to_trait_creates_a_new_instance_on_every_call() {
    let mut builder = ApplicationBuilder::new("TestTraitTransient");
    builder.service.add_transient::<CounterService>();
    builder.service.bind_trait::<CounterService, dyn Identified>(|service| service);

    let first = builder.service.get_trait_service::<dyn Identified>().await;
    let second = builder.service.get_trait_service::<dyn Identified>().await;

    assert_ne!(first.identity(), second.identity(), "Transient must construct a fresh instance every time");
}

#[tokio::test]
async fn scope_bound_to_trait_is_shared_inside_one_scope_only() {
    let mut builder = ApplicationBuilder::new("TestTraitScope");
    builder.service.add_scope::<CounterService>();
    builder.service.bind_trait::<CounterService, dyn Identified>(|service| service);

    let root_first = builder.service.get_trait_service::<dyn Identified>().await;
    let root_second = builder.service.get_trait_service::<dyn Identified>().await;
    assert!(Arc::ptr_eq(&*root_first, &*root_second), "Scope must share the instance within the same scope");

    let child_scope = builder.service.create_scope();
    let child = child_scope.get_trait_service::<dyn Identified>().await;
    assert_ne!(root_first.identity(), child.identity(), "A new scope must not reuse the instance of another scope");
}

#[tokio::test]
async fn contains_trait_reflects_binding_state() {
    let mut builder = ApplicationBuilder::new("TestContainsTrait");
    assert!(!builder.service.contains_trait::<dyn Greeter>());

    builder.service.add_singleton::<EnglishGreeter>();
    builder.service.bind_trait::<EnglishGreeter, dyn Greeter>(|service| service);
    assert!(builder.service.contains_trait::<dyn Greeter>());
}

#[tokio::test]
#[should_panic(expected = "is not registered in ServiceProviderScope")]
async fn bind_trait_panics_when_the_concrete_service_is_not_registered() {
    let mut builder = ApplicationBuilder::new("TestBindUnregistered");
    builder.service.bind_trait::<EnglishGreeter, dyn Greeter>(|service| service);
}

#[tokio::test]
#[should_panic(expected = "not found in scope")]
async fn get_trait_service_panics_when_the_trait_was_never_bound() {
    let builder = ApplicationBuilder::new("TestUnboundTrait");
    let _ = builder.service.get_trait_service::<dyn Greeter>().await;
}

#[tokio::test]
async fn build_panics_on_cycle_that_goes_through_a_trait() {
    let mut builder = ApplicationBuilder::new("TestTraitCycle");
    builder.service.add_singleton::<TraitCycleA>();
    builder.service.add_singleton::<TraitCycleBImpl>();
    builder.service.bind_trait::<TraitCycleBImpl, dyn TraitCycleB>(|service| service);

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
    builder.service.add_singleton::<SelfReferencingImpl>();
    builder.service.bind_trait::<SelfReferencingImpl, dyn SelfReferencing>(|service| service);

    builder.service.check_dependency_cycles();
}

#[tokio::test]
#[should_panic(expected = "not found in scope")]
async fn dyn_trait_with_extra_auto_traits_is_a_different_type_and_is_not_bound() {
    let mut builder = ApplicationBuilder::new("TestTraitAutoTraits");
    builder.service.add_singleton::<EnglishGreeter>();
    builder.service.bind_trait::<EnglishGreeter, dyn Greeter>(|service| service);

    // `dyn Greeter + Send + Sync` has a different TypeId from `dyn Greeter`
    let _ = builder.service.get_trait_service::<dyn Greeter + Send + Sync>().await;
}

#[tokio::test]
#[should_panic(expected = "is not bound")]
async fn validation_panics_when_a_serv_dyn_trait_dependency_is_not_bound() {
    let mut builder = ApplicationBuilder::new("TestUnboundDependency");
    builder.service.add_singleton::<GreeterConsumer>();

    builder.service.check_dependency_cycles();
}
