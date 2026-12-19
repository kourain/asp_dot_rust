use std::sync::atomic::{AtomicU32, Ordering};

use asp_dot_rust::dependency_injection::{Serv, Servs};
use asp_dot_rust::{http_context::HttpContext, middleware::MiddlewareNext};
use asp_dot_rust::macros::{DependencyInjectableService, inject, middleware};

/// A simple service with no dependencies.
pub struct CounterService {
    pub id: u32,
}

#[inject]
impl CounterService {
    pub fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        CounterService {
            id: COUNTER.fetch_add(1, Ordering::SeqCst),
        }
    }
}

/// A service that depends on `CounterService`. Every field is a wrapper
/// type, so `#[derive(DependencyInjectableService)]` builds `inject()` for us
/// -- no `fn new` needed.
#[derive(DependencyInjectableService)]
pub struct WrapperService {
    pub inner: Serv<CounterService>,
}

/// Depends on `CounterService` only through `WrapperService`.
#[allow(dead_code)] // Only constructed to trigger the lifetime check.
#[derive(DependencyInjectableService)]
pub struct WrapperOwnerService {
    pub wrapper: Serv<WrapperService>,
}

/// A service mixing an injected dependency with a field that is
/// intentionally not injected. `#[di(default)]` marks the opt-in so the
/// derive builds it with `Default::default()` without emitting the
/// "silently defaulted" warning.
#[derive(DependencyInjectableService)]
pub struct DiDefaultService {
    pub inner: Serv<CounterService>,
    #[di(default)]
    pub label: String,
    #[di(default)]
    pub call_count: u32,
}

pub struct CycleServiceX {}

#[inject]
impl CycleServiceX {
    pub fn new(_: Serv<CycleServiceY>) -> Self {
        CycleServiceX {}
    }
}
pub struct CycleServiceY {}

#[inject]
impl CycleServiceY {
    pub fn new(_: Serv<CycleServiceX>) -> Self {
        CycleServiceY {}
    }
}

// --- Trait object services (`Serv<dyn Trait>`) -----------------------------

/// Trait exposed by `CounterService`, used to test lifetimes through `dyn Trait`.
pub trait Identified: Send + Sync {
    fn identity(&self) -> u32;
}
impl Identified for CounterService {
    fn identity(&self) -> u32 {
        self.id
    }
}

pub trait Greeter: Send + Sync {
    fn greet(&self) -> String;
}

#[derive(DependencyInjectableService)]
pub struct EnglishGreeter;
impl Greeter for EnglishGreeter {
    fn greet(&self) -> String {
        "hello".to_string()
    }
}

/// Depends on a trait object instead of a concrete service.
#[derive(DependencyInjectableService)]
pub struct GreeterConsumer {
    pub greeter: Serv<dyn Greeter>,
}

/// Cycle that goes through a trait: TraitCycleA -> dyn TraitCycleB (TraitCycleBImpl) -> TraitCycleA
pub trait TraitCycleB: Send + Sync {}

#[allow(dead_code)]
#[derive(DependencyInjectableService)]
pub struct TraitCycleA {
    pub b: Serv<dyn TraitCycleB>,
}

#[allow(dead_code)]
#[derive(DependencyInjectableService)]
pub struct TraitCycleBImpl {
    pub a: Serv<TraitCycleA>,
}
impl TraitCycleB for TraitCycleBImpl {}

/// Service that depends on the trait it implements itself.
pub trait SelfReferencing: Send + Sync {}

#[allow(dead_code)]
#[derive(DependencyInjectableService)]
pub struct SelfReferencingImpl {
    pub me: Serv<dyn SelfReferencing>,
}
impl SelfReferencing for SelfReferencingImpl {}

// --- Keyed and multiple implementations --------------------------------------

pub trait Notifier: Send + Sync {
    fn channel(&self) -> &'static str;
}

#[derive(DependencyInjectableService)]
pub struct EmailNotifier;
impl Notifier for EmailNotifier {
    fn channel(&self) -> &'static str {
        "email"
    }
}

#[derive(DependencyInjectableService)]
pub struct SmsNotifier;
impl Notifier for SmsNotifier {
    fn channel(&self) -> &'static str {
        "sms"
    }
}

#[derive(DependencyInjectableService)]
pub struct PushNotifier;
impl Notifier for PushNotifier {
    fn channel(&self) -> &'static str {
        "push"
    }
}

/// Injects one keyed implementation, the default (last) one and all of them.
#[derive(DependencyInjectableService)]
pub struct NotifierConsumer {
    #[di(key = "sms")]
    pub sms: Serv<dyn Notifier>,
    pub default: Serv<dyn Notifier>,
    pub all: Servs<dyn Notifier>,
}

/// Same through `#[inject]`, the key is placed on the parameter.
pub struct InjectNotifierConsumer {
    pub email: Serv<dyn Notifier>,
    pub all_keyed: Servs<dyn Notifier>,
}
#[inject]
impl InjectNotifierConsumer {
    pub fn new(#[di(key = "email")] email: Serv<dyn Notifier>, #[di(key = "all")] all_keyed: Servs<dyn Notifier>) -> Self {
        Self { email, all_keyed }
    }
}

/// Decorator: depends on the trait it implements. Valid as long as the injected binding is another implementation.
pub trait Logger: Send + Sync {
    fn log(&self) -> String;
}

#[derive(DependencyInjectableService)]
pub struct ConsoleLogger;
impl Logger for ConsoleLogger {
    fn log(&self) -> String {
        "console".to_string()
    }
}

#[derive(DependencyInjectableService)]
pub struct DecoratedLogger {
    pub inner: Serv<dyn Logger>,
}
impl Logger for DecoratedLogger {
    fn log(&self) -> String {
        format!("decorated({})", self.inner.log())
    }
}

/// Cycle through a keyed binding: KeyedCycleA -> dyn KeyedCycleTrait["b"] (KeyedCycleBImpl) -> KeyedCycleA
pub trait KeyedCycleTrait: Send + Sync {}

#[allow(dead_code)]
#[derive(DependencyInjectableService)]
pub struct KeyedCycleA {
    #[di(key = "b")]
    pub b: Serv<dyn KeyedCycleTrait>,
}

#[allow(dead_code)]
#[derive(DependencyInjectableService)]
pub struct KeyedCycleBImpl {
    pub a: Serv<KeyedCycleA>,
}
impl KeyedCycleTrait for KeyedCycleBImpl {}

/// Cycle through `Servs`: the owner depends on every implementation, one of them depends on the owner.
pub trait AllCycleTrait: Send + Sync {}

#[allow(dead_code)]
#[derive(DependencyInjectableService)]
pub struct AllCycleOwner {
    pub all: Servs<dyn AllCycleTrait>,
}

#[derive(DependencyInjectableService)]
pub struct AllCycleFirstImpl;
impl AllCycleTrait for AllCycleFirstImpl {}

#[allow(dead_code)]
#[derive(DependencyInjectableService)]
pub struct AllCycleSecondImpl {
    pub owner: Serv<AllCycleOwner>,
}
impl AllCycleTrait for AllCycleSecondImpl {}

/// Harmless implementation bound under the key that `KeyedCycleA` asks for.
#[derive(DependencyInjectableService)]
pub struct KeyedHarmlessImpl;
impl KeyedCycleTrait for KeyedHarmlessImpl {}

/// Middleware injecting keyed and multiple trait services, in the constructor and in `invoke_async`.
pub struct NotifierMiddleware {
    next: MiddlewareNext,
}

#[middleware]
impl NotifierMiddleware {
    fn new(next: MiddlewareNext, #[di(key = "sms")] _sms: Serv<dyn Notifier>) -> Self {
        Self { next }
    }

    async fn invoke_async(&self, ctx: &mut HttpContext, #[di(key = "email")] _email: Serv<dyn Notifier>, _all: Servs<dyn Notifier>) {
        self.next.next_async(ctx).await.unwrap();
    }
}
