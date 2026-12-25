use std::{panic::AssertUnwindSafe, sync::Arc};

use asp_dot_rust::dependency_injection::Serv;

use asp_dot_rust::ApplicationBuilder;

use crate::dependency_injection_tests::services::*;

fn channels(notifiers: &[Serv<dyn Notifier>]) -> Vec<&'static str> {
    notifiers.iter().map(|notifier| notifier.channel()).collect()
}

#[tokio::test]
async fn macro_forwarded_trait_type_keeps_its_key_and_arc_identity() {
    macro_rules! consumer {
        ($interface:ty) => {
            #[derive(asp_dot_rust::macros::DependencyInjectableService)]
            struct ForwardedConsumer {
                #[di(key = "sms")]
                notifier: Serv<$interface>,
            }
        };
    }
    consumer!(dyn Notifier);
    let mut builder = ApplicationBuilder::new("ForwardedTrait");
    builder.service.add_singleton::<ForwardedConsumer>();
    builder.service.add_keyed_singleton_as::<dyn Notifier, SmsNotifier>("sms", |service| service);

    builder.service.check_dependency_cycles();
    let consumer = builder.service.get_required_service::<ForwardedConsumer>().await;
    let direct = builder.service.get_required_keyed_service::<dyn Notifier>("sms").await;
    let owned: Arc<dyn Notifier> = consumer.notifier.clone().unwrap();
    assert!(Arc::ptr_eq(&owned, &direct));
}

#[tokio::test]
async fn repeated_keyed_registrations_cache_each_binding_according_to_its_lifetime() {
    let mut builder = ApplicationBuilder::new("MixedKeyedLifetimes");
    let root = &mut builder.service;
    root.add_keyed_singleton_as::<dyn Identified, CounterService>("group", |service| service);
    root.add_keyed_scoped_as::<dyn Identified, CounterService>("group", |service| service);
    root.add_keyed_transient_as::<dyn Identified, CounterService>("group", |service| service);
    let scope = root.create_scope();
    let child = scope.create_scope();
    let first = scope.get_keyed_services::<dyn Identified>("group").await;
    let again = scope.get_keyed_services::<dyn Identified>("group").await;
    let nested = child.get_keyed_services::<dyn Identified>("group").await;
    assert_eq!((first.len(), again.len(), nested.len()), (3, 3, 3));
    assert!(!Arc::ptr_eq(&first[0], &first[1]));
    assert!(Arc::ptr_eq(&first[0], &nested[0]));
    assert!(Arc::ptr_eq(&first[1], &again[1]));
    assert!(!Arc::ptr_eq(&first[1], &nested[1]));
    assert!(!Arc::ptr_eq(&first[2], &again[2]));
}

fn panic_message(result: std::thread::Result<()>) -> String {
    let payload = result.expect_err("expected a panic");
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
        .expect("panic payload must be a string")
}

#[tokio::test]
async fn new_bindings_in_a_child_scope_do_not_change_its_parent_or_sibling() {
    let mut builder = ApplicationBuilder::new("ChildTraitRegistrations");
    let root = &mut builder.service;
    root.add_keyed_singleton_as::<dyn Notifier, EmailNotifier>("send", |service| service);
    let sibling = root.create_scope();
    let mut child = root.create_scope();
    child.add_keyed_singleton_as::<dyn Notifier, SmsNotifier>("send", |service| service);
    child.add_singleton_as::<dyn Notifier, PushNotifier>(|service| service);

    assert_eq!(child.get_required_keyed_service::<dyn Notifier>("send").await.channel(), "sms");
    assert_eq!(child.get_required_service::<dyn Notifier>().await.channel(), "push");
    let inherited = child.get_keyed_services::<dyn Notifier>("send").await;
    assert_eq!(channels(&inherited), ["email", "sms"]);
    for scope in [&*root, &sibling] {
        assert!(!scope.contains_service::<dyn Notifier>());
        let send = scope.get_keyed_services::<dyn Notifier>("send").await;
        assert_eq!(channels(&send), ["email"]);
        assert!(Arc::ptr_eq(&inherited[0], &send[0]));
    }
}

#[tokio::test]
async fn single_resolution_returns_the_last_binding() {
    let mut builder = ApplicationBuilder::new("TestLastWins");
    builder.service.add_singleton_as::<dyn Notifier, EmailNotifier>(|service| service);
    builder.service.add_singleton_as::<dyn Notifier, SmsNotifier>(|service| service);
    builder.service.add_singleton_as::<dyn Notifier, PushNotifier>(|service| service);

    assert_eq!(builder.service.get_required_service::<dyn Notifier>().await.channel(), "push");
}

#[tokio::test]
async fn all_resolution_returns_every_binding_in_registration_order() {
    let mut builder = ApplicationBuilder::new("TestAllInOrder");
    builder.service.add_singleton_as::<dyn Notifier, SmsNotifier>(|service| service);
    builder.service.add_singleton_as::<dyn Notifier, EmailNotifier>(|service| service);
    builder.service.add_singleton_as::<dyn Notifier, PushNotifier>(|service| service);

    let all = builder.service.get_services::<dyn Notifier>().await;
    assert_eq!(channels(&all), vec!["sms", "email", "push"]);
}

#[tokio::test]
async fn all_resolution_is_empty_when_nothing_is_bound() {
    let builder = ApplicationBuilder::new("TestAllEmpty");
    assert!(builder.service.get_services::<dyn Notifier>().await.is_empty());
    assert!(builder.service.get_keyed_services::<dyn Notifier>("none").await.is_empty());
}

#[tokio::test]
async fn keyed_resolution_returns_the_binding_of_that_key() {
    let mut builder = ApplicationBuilder::new("TestKeyed");
    builder.service.add_keyed_singleton_as::<dyn Notifier, EmailNotifier>("email", |service| service);
    builder.service.add_keyed_singleton_as::<dyn Notifier, SmsNotifier>("sms", |service| service);

    assert_eq!(builder.service.get_required_keyed_service::<dyn Notifier>("email").await.channel(), "email");
    assert_eq!(builder.service.get_required_keyed_service::<dyn Notifier>("sms").await.channel(), "sms");
    assert!(builder.service.contains_keyed_trait::<dyn Notifier>("sms"));
    assert!(!builder.service.contains_keyed_trait::<dyn Notifier>("push"));
}

#[tokio::test]
async fn keyed_all_resolution_returns_only_bindings_of_that_key() {
    let mut builder = ApplicationBuilder::new("TestKeyedAll");
    builder.service.add_keyed_singleton_as::<dyn Notifier, EmailNotifier>("group", |service| service);
    builder.service.add_keyed_singleton_as::<dyn Notifier, SmsNotifier>("group", |service| service);
    builder.service.add_keyed_singleton_as::<dyn Notifier, PushNotifier>("other", |service| service);

    let group = builder.service.get_keyed_services::<dyn Notifier>("group").await;
    assert_eq!(channels(&group), vec!["email", "sms"]);
    // last binding of the key wins for a single resolution
    assert_eq!(builder.service.get_required_keyed_service::<dyn Notifier>("group").await.channel(), "sms");
}

#[tokio::test]
async fn keyed_and_non_keyed_bindings_are_separate() {
    let mut builder = ApplicationBuilder::new("TestSeparate");
    builder.service.add_keyed_singleton_as::<dyn Notifier, EmailNotifier>("email", |service| service);
    builder.service.add_singleton_as::<dyn Notifier, PushNotifier>(|service| service);

    assert_eq!(builder.service.get_required_service::<dyn Notifier>().await.channel(), "push");
    assert_eq!(channels(&builder.service.get_services::<dyn Notifier>().await), vec!["push"]);
    assert_eq!(channels(&builder.service.get_keyed_services::<dyn Notifier>("email").await), vec!["email"]);
    assert!(builder.service.contains_trait::<dyn Notifier>());
}

#[tokio::test]
#[should_panic(expected = "not found in scope")]
async fn non_keyed_resolution_panics_when_only_keyed_bindings_exist() {
    let mut builder = ApplicationBuilder::new("TestOnlyKeyed");
    builder.service.add_keyed_singleton_as::<dyn Notifier, EmailNotifier>("email", |service| service);
    let _ = builder.service.get_required_service::<dyn Notifier>().await;
}

#[tokio::test]
#[should_panic(expected = "with key \"missing\" not found in scope")]
async fn keyed_resolution_panics_when_the_key_is_unknown() {
    let mut builder = ApplicationBuilder::new("TestMissingKey");
    builder.service.add_keyed_singleton_as::<dyn Notifier, EmailNotifier>("email", |service| service);
    let _ = builder.service.get_required_keyed_service::<dyn Notifier>("missing").await;
}

#[tokio::test]
async fn singleton_instances_are_shared_between_all_and_single_resolution() {
    let mut builder = ApplicationBuilder::new("TestSharedSingleton");
    builder.service.add_singleton_as::<dyn Notifier, EmailNotifier>(|service| service);
    builder.service.add_singleton_as::<dyn Notifier, SmsNotifier>(|service| service);

    let all = builder.service.get_services::<dyn Notifier>().await;
    let last = builder.service.get_required_service::<dyn Notifier>().await;
    assert!(Arc::ptr_eq(&*all[1], &*last), "Singleton must be the same instance however it is resolved");
}

#[tokio::test]
async fn derive_injects_keyed_default_and_all() {
    let mut builder = ApplicationBuilder::new("TestDeriveKeyed");
    builder.service.add_keyed_singleton_as::<dyn Notifier, SmsNotifier>("sms", |service| service);
    builder.service.add_singleton_as::<dyn Notifier, EmailNotifier>(|service| service);
    builder.service.add_singleton_as::<dyn Notifier, PushNotifier>(|service| service);
    builder.service.add_singleton::<NotifierConsumer>();

    let consumer = builder.service.get_required_service::<NotifierConsumer>().await;
    assert_eq!(consumer.sms.channel(), "sms");
    assert_eq!(consumer.default.channel(), "push");
    assert_eq!(channels(&consumer.all), vec!["email", "push"]);
    builder.service.check_dependency_cycles();
}

#[tokio::test]
async fn inject_attribute_injects_keyed_parameters() {
    let mut builder = ApplicationBuilder::new("TestInjectKeyed");
    builder.service.add_keyed_singleton_as::<dyn Notifier, EmailNotifier>("email", |service| service);
    builder.service.add_keyed_singleton_as::<dyn Notifier, SmsNotifier>("all", |service| service);
    builder.service.add_keyed_singleton_as::<dyn Notifier, PushNotifier>("all", |service| service);
    builder.service.add_singleton::<InjectNotifierConsumer>();

    let consumer = builder.service.get_required_service::<InjectNotifierConsumer>().await;
    assert_eq!(consumer.email.channel(), "email");
    assert_eq!(channels(&consumer.all_keyed), vec!["sms", "push"]);
}

#[tokio::test]
async fn decorator_depending_on_the_same_trait_is_valid_when_it_is_not_the_last_binding() {
    let mut builder = ApplicationBuilder::new("TestDecoratorValid");
    builder.service.add_singleton::<DecoratedLogger>();
    builder.service.add_singleton_as::<dyn Logger, DecoratedLogger>(|service| service);
    builder.service.add_singleton_as::<dyn Logger, ConsoleLogger>(|service| service);

    // Serv<dyn Logger> resolves to the last binding (ConsoleLogger), so there is no cycle
    assert_eq!(builder.service.get_required_service::<DecoratedLogger>().await.log(), "decorated(console)");
    builder.service.check_dependency_cycles();
}

#[tokio::test]
async fn decorator_depending_on_the_same_trait_is_a_cycle_when_it_is_the_last_binding() {
    let mut builder = ApplicationBuilder::new("TestDecoratorCycle");
    builder.service.add_singleton::<DecoratedLogger>();
    builder.service.add_singleton_as::<dyn Logger, ConsoleLogger>(|service| service);
    builder.service.add_singleton_as::<dyn Logger, DecoratedLogger>(|service| service);

    let message = panic_message(std::panic::catch_unwind(AssertUnwindSafe(|| {
        builder.service.check_dependency_cycles();
    })));
    assert!(message.contains("Found circular dependency") && message.contains("DecoratedLogger"), "unexpected message: {message}");
}

#[tokio::test]
async fn build_panics_on_cycle_through_a_keyed_binding() {
    let mut builder = ApplicationBuilder::new("TestKeyedCycle");
    builder.service.add_singleton::<KeyedCycleA>();
    builder.service.add_keyed_singleton_as::<dyn KeyedCycleTrait, KeyedCycleBImpl>("b", |service| service);

    let message = panic_message(std::panic::catch_unwind(AssertUnwindSafe(|| {
        builder.service.check_dependency_cycles();
    })));
    assert!(message.contains("Found circular dependency"), "unexpected message: {message}");
    assert!(message.contains("KeyedCycleA") && message.contains("KeyedCycleBImpl"), "path must name both services: {message}");
}

#[tokio::test]
async fn keyed_dependency_does_not_follow_bindings_of_other_keys() {
    let mut builder = ApplicationBuilder::new("TestKeyedNoFalseCycle");
    builder.service.add_singleton::<KeyedCycleA>();
    // KeyedCycleA asks for key "b", which is bound to a harmless service.
    // KeyedCycleBImpl (which depends on KeyedCycleA) is bound under "other" only, so there is no cycle.
    builder.service.add_keyed_singleton_as::<dyn KeyedCycleTrait, KeyedHarmlessImpl>("b", |service| service);
    builder.service.add_keyed_singleton_as::<dyn KeyedCycleTrait, KeyedCycleBImpl>("other", |service| service);

    builder.service.check_dependency_cycles();
}

#[tokio::test]
#[should_panic(expected = "is not bound")]
async fn validation_panics_when_the_requested_key_is_not_bound() {
    let mut builder = ApplicationBuilder::new("TestKeyedUnbound");
    builder.service.add_singleton::<KeyedCycleA>();
    builder.service.add_keyed_singleton_as::<dyn KeyedCycleTrait, KeyedCycleBImpl>("other", |service| service);

    builder.service.check_dependency_cycles();
}

#[tokio::test]
async fn build_panics_on_cycle_through_servs() {
    let mut builder = ApplicationBuilder::new("TestServsCycle");
    builder.service.add_singleton::<AllCycleOwner>();
    // the cycling implementation is bound first and the harmless one last, so only `Servs` (every binding) sees the cycle
    builder.service.add_singleton_as::<dyn AllCycleTrait, AllCycleSecondImpl>(|service| service);
    builder.service.add_singleton_as::<dyn AllCycleTrait, AllCycleFirstImpl>(|service| service);

    let message = panic_message(std::panic::catch_unwind(AssertUnwindSafe(|| {
        builder.service.check_dependency_cycles();
    })));
    assert!(message.contains("Found circular dependency"), "unexpected message: {message}");
    assert!(message.contains("AllCycleOwner") && message.contains("AllCycleSecondImpl"), "path must name both services: {message}");
}

#[tokio::test]
async fn servs_without_bindings_is_valid() {
    let mut builder = ApplicationBuilder::new("TestServsEmpty");
    builder.service.add_singleton::<AllCycleOwner>();

    let owner = builder.service.get_required_service::<AllCycleOwner>().await;
    assert!(owner.all.is_empty());
    builder.service.check_dependency_cycles();
}

#[tokio::test]
async fn keys_can_register_the_same_implementation_with_different_lifetimes() {
    let mut builder = ApplicationBuilder::new("IndependentKeyedRegistrations");
    let root = &mut builder.service;
    root.add_keyed_singleton_as::<dyn Identified, CounterService>("global", |service| service);
    root.add_keyed_scoped_as::<dyn Identified, CounterService>("local", |service| service);
    let child = root.create_scope();
    let global = root.get_required_keyed_service::<dyn Identified>("global").await.identity();
    let first_scope = root.create_scope();
    let local = first_scope.get_required_keyed_service::<dyn Identified>("local").await.identity();
    assert_ne!(global, local);
    assert_eq!(global, child.get_required_keyed_service::<dyn Identified>("global").await.identity());
    assert_eq!(local, first_scope.get_required_keyed_service::<dyn Identified>("local").await.identity());
    assert_ne!(local, child.get_required_keyed_service::<dyn Identified>("local").await.identity());
    assert!(!root.contains_service::<CounterService>());
}

#[tokio::test]
async fn an_optional_lookup_returns_none_for_a_missing_service() {
    let mut builder = ApplicationBuilder::new("OptionalLookup");
    builder.service.add_singleton::<CounterService>();
    builder.service.add_keyed_singleton_as::<dyn Notifier, SmsNotifier>("sms", |service| service);
    let services = &builder.service;

    let optional = services.get_service::<CounterService>().await.expect("the service is registered");
    let required = services.get_required_service::<CounterService>().await;
    assert!(Arc::ptr_eq(&optional, &required));
    assert!(services.get_keyed_service::<dyn Notifier>("sms").await.is_some());

    assert!(services.get_service::<SmsNotifier>().await.is_none());
    // A keyed registration is found only by its key.
    assert!(services.get_service::<dyn Notifier>().await.is_none());
    assert!(services.get_keyed_service::<dyn Notifier>("mail").await.is_none());
    assert_eq!(services.get_services::<dyn Notifier>().await.len(), 0);
}
