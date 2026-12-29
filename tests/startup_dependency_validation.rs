#![allow(deprecated)]

use std::{
    any::type_name,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

use asp_dot_rust::{
    Application, ApplicationBuilder, api_controller,
    configuration::HostBuilder,
    controller::{ActionResult, get, results::ok},
    dependency_injection::{Cfg, CfgOption, CfgReload, CfgRequire, DependencyInjectableService, Serv},
    hosted_service::{BackGroundService, CancellationToken},
    http_context::HttpContext,
    macros::{DependencyInjectableService, controller_inject, controller_route, inject, middleware},
    middleware::{Middleware, MiddlewareNext},
    services::routing::RoutingService,
};

static RESOLUTIONS: AtomicUsize = AtomicUsize::new(0);

#[derive(Default)]
struct OptionalRequestConfiguration;

#[derive(Default)]
struct RequiredRequestConfiguration;

#[derive(Default)]
struct ReloadableRequestConfiguration;

#[derive(Default)]
struct AliasRequestConfiguration;

struct ResolutionProbe;

#[inject]
impl ResolutionProbe {
    fn new() -> Self {
        RESOLUTIONS.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

mod request_controller {
    use asp_dot_rust::controller::results::ok;

    use super::*;

    api_controller!(RegistrationController {});

    #[controller_route]
    #[controller_inject]
    impl RegistrationController {
        fn new(
            http_context: HttpContext,
            _: Serv<ResolutionProbe>,
            _: Serv<MissingService>,
            _: CfgOption<OptionalRequestConfiguration>,
            _: CfgRequire<RequiredRequestConfiguration>,
            _: CfgReload<ReloadableRequestConfiguration>,
            _: Cfg<AliasRequestConfiguration>,
        ) -> Self {
            Self { http_context }
        }

        #[get("/registration-check")]
        async fn get(&self) -> impl ActionResult {
            ok("unexpected")
        }
    }
}

struct MissingService;

#[async_trait::async_trait]
impl DependencyInjectableService for MissingService {
    fn dependencies() -> asp_dot_rust::dependency_injection::Dependency {
        Default::default()
    }

    async fn inject(_: &asp_dot_rust::services::service_provider::ServiceProviderScope) -> Self {
        Self
    }

    fn forgot_register_message() -> String {
        "Register MissingService with the application builder.".to_owned()
    }
}

#[derive(DependencyInjectableService)]
struct IntermediateService {
    _dependency: Serv<MissingService>,
}

api_controller!(DependencyController {});

#[controller_route]
#[controller_inject]
impl DependencyController {
    fn new(http_context: HttpContext, _: Serv<IntermediateService>) -> Self {
        Self { http_context }
    }

    #[get("/dependency")]
    async fn get(&mut self) -> impl ActionResult {
        ok("ok")
    }
}

#[derive(DependencyInjectableService)]
struct ConstructorService;

struct RequestMiddleware {
    next: MiddlewareNext,
}

#[middleware]
impl RequestMiddleware {
    fn new(next: MiddlewareNext, _: Serv<ConstructorService>) -> Self {
        Self { next }
    }

    async fn invoke_async(
        &self,
        ctx: &mut HttpContext,
        _: CfgOption<OptionalRequestConfiguration>,
        _: Serv<ResolutionProbe>,
        _: Serv<MissingService>,
        _: CfgRequire<RequiredRequestConfiguration>,
        _: CfgReload<ReloadableRequestConfiguration>,
        _: Cfg<AliasRequestConfiguration>,
    ) {
        self.next.next_async(ctx).await.unwrap();
    }
}

#[derive(serde::Deserialize)]
struct StartupConfiguration {}

#[test]
fn macros_emit_service_edges_before_configuration_edges() {
    use asp_dot_rust::dependency_injection::DependencyEdge::{Configuration, Service, Trait};

    trait Clock: Send + Sync {}
    #[derive(DependencyInjectableService)]
    struct Mixed {
        _settings: CfgOption<OptionalRequestConfiguration>,
        _clock: Serv<dyn Clock>,
        _service: Serv<MissingService>,
    }

    assert!(matches!(Mixed::dependencies().constructor.as_slice(), [Service { .. }, Trait { .. }, Configuration { .. }]));
    assert!(matches!(
        RequestMiddleware::dependencies().inject_call.as_slice(),
        [Service { .. }, Service { .. }, Configuration { .. }, Configuration { .. }, Configuration { .. }, Configuration { .. }]
    ));
}

macro_rules! configuration_service {
    ($name:ident, $wrapper:ident) => {
        struct $name;

        #[inject]
        impl $name {
            fn new(_: $wrapper<StartupConfiguration>) -> Self {
                Self
            }
        }
    };
}

configuration_service!(OptionalConfigurationService, CfgOption);
configuration_service!(RequiredConfigurationService, CfgRequire);
configuration_service!(ReloadableConfigurationService, CfgReload);
configuration_service!(AliasConfigurationService, Cfg);

struct OptionalConfigurationMiddleware {
    next: MiddlewareNext,
}

#[middleware]
impl OptionalConfigurationMiddleware {
    fn new(next: MiddlewareNext, _: CfgOption<StartupConfiguration>) -> Self {
        Self { next }
    }

    async fn invoke_async(&self, ctx: &mut HttpContext) {
        self.next.next_async(ctx).await.unwrap();
    }
}

struct ReloadableConfigurationMiddleware {
    next: MiddlewareNext,
}

#[middleware]
impl ReloadableConfigurationMiddleware {
    fn new(next: MiddlewareNext, _: CfgReload<StartupConfiguration>) -> Self {
        Self { next }
    }

    async fn invoke_async(&self, ctx: &mut HttpContext) {
        self.next.next_async(ctx).await.unwrap();
    }
}

struct ConfigurationMiddleware {
    next: MiddlewareNext,
}

#[middleware]
impl ConfigurationMiddleware {
    fn new(next: MiddlewareNext, _: CfgRequire<StartupConfiguration>) -> Self {
        Self { next }
    }

    async fn invoke_async(&self, ctx: &mut HttpContext) {
        self.next.next_async(ctx).await.unwrap();
    }
}

struct HostedWorker;

#[inject]
impl HostedWorker {
    fn new(_: Serv<MissingService>) -> Self {
        Self
    }
}

#[async_trait::async_trait]
impl BackGroundService for HostedWorker {
    async fn invoke_async(&mut self, _: CancellationToken) {
        unreachable!("invalid applications must fail before spawning hosted services");
    }
}

async fn startup_error(app: Application) -> String {
    let error = tokio::time::timeout(Duration::from_secs(5), tokio::spawn(app.run()))
        .await
        .expect("invalid dependencies should stop startup")
        .expect_err("startup should panic");
    *error.into_panic().downcast::<String>().expect("expected a startup diagnostic")
}

#[tokio::test]
async fn every_service_configuration_wrapper_requires_registration_at_startup() {
    async fn check<S: DependencyInjectableService>() {
        let mut builder = ApplicationBuilder::new("unregistered_service_configuration");
        builder.configuration.update::<HostBuilder>(|host| host.service_provider.validate_on_build = false);
        builder.service.add_singleton::<S>();
        let error = startup_error(builder.build()).await;
        let expected = format!("configuration {} is not registered", type_name::<StartupConfiguration>());
        assert!(error.contains(&expected), "{error}");
    }

    check::<OptionalConfigurationService>().await;
    check::<RequiredConfigurationService>().await;
    check::<ReloadableConfigurationService>().await;
    check::<AliasConfigurationService>().await;
}

#[tokio::test]
async fn registered_service_reports_the_full_path_to_a_missing_service() {
    let mut builder = ApplicationBuilder::new("controller_dependency");
    builder.configuration.update::<HostBuilder>(|host| host.service_provider.validate_on_build = false);
    builder.add_controllers();
    builder.service.add_singleton::<IntermediateService>();
    let error = startup_error(builder.build()).await;
    assert!(
        error.contains("IntermediateService -> service startup_dependency_validation::MissingService is not registered"),
        "{error}"
    );
    assert!(error.contains(&MissingService::forgot_register_message()), "{error}");
}

#[tokio::test]
async fn middleware_constructor_dependencies_are_validated() {
    let mut builder = ApplicationBuilder::new("middleware_constructor_dependency");
    builder.service.add_singleton::<ResolutionProbe>();
    builder.service.add_singleton::<MissingService>();
    builder.configuration.insert::<OptionalRequestConfiguration>(|_| {});
    builder.configuration.insert::<RequiredRequestConfiguration>(|_| {});
    builder.configuration.insert::<ReloadableRequestConfiguration>(|_| {});
    builder.configuration.insert::<AliasRequestConfiguration>(|_| {});
    let mut app = builder.build();
    app.use_middleware::<RequestMiddleware>();
    let error = startup_error(app).await;
    let expected = format!("RequestMiddleware -> service {} is not registered", type_name::<ConstructorService>());
    assert!(error.contains(&expected), "{error}");
}

#[tokio::test]
async fn swagger_without_registration_reports_the_missing_service() {
    let mut app = ApplicationBuilder::new("unregistered_swagger").build();
    app.use_swagger();
    let error = startup_error(app).await;
    assert!(error.contains("OpenApiService is not registered"), "{error}");
}

#[tokio::test]
#[should_panic(expected = "ResolutionProbe is not registered")]
async fn middleware_request_dependencies_are_checked_before_construction() {
    let mut app = ApplicationBuilder::new("middleware_factory_dependency").build();
    app.use_factory(|_| -> RequestMiddleware { panic!("middleware factory was called") });
    tokio::time::timeout(Duration::from_secs(5), app.run()).await.expect("application should reach its middleware factory");
}

#[tokio::test]
async fn every_configuration_wrapper_requires_registration_at_startup() {
    async fn check<M: Middleware + 'static>() {
        let mut app = ApplicationBuilder::new("unregistered_configuration").build();
        app.use_middleware::<M>();

        let error = startup_error(app).await;
        let expected = format!("configuration {} is not registered", type_name::<StartupConfiguration>());
        assert!(error.contains(&expected), "{error}");
    }

    check::<OptionalConfigurationMiddleware>().await;
    check::<ReloadableConfigurationMiddleware>().await;
    check::<ConfigurationMiddleware>().await;
}

#[tokio::test]
#[should_panic(expected = "StartupConfiguration has no value")]
async fn middleware_constructor_rejects_an_empty_required_configuration() {
    let mut builder = ApplicationBuilder::new("middleware_config_dependency");
    builder.configuration.configure::<StartupConfiguration>("missing_startup_validation_section");
    let mut app = builder.build();
    app.use_middleware::<ConfigurationMiddleware>();
    tokio::time::timeout(Duration::from_secs(5), app.run())
        .await
        .expect("application should resolve the required configuration");
}

#[tokio::test]
async fn hosted_service_is_validated_before_it_is_spawned() {
    let mut builder = ApplicationBuilder::new("hosted_dependency");
    builder.add_hosted_service::<HostedWorker>();
    let error = startup_error(builder.build()).await;
    let expected = format!("Service {} not found in scope", type_name::<MissingService>());
    assert!(error.contains(&expected), "{error}");
}

#[tokio::test]
#[should_panic(expected = "second application reached its middleware factory")]
async fn startup_dependencies_are_isolated_by_application() {
    let mut first = ApplicationBuilder::new("first_application");
    first.add_controllers().add_hosted_service::<HostedWorker>();
    let mut first = first.build();
    first.use_middleware::<RequestMiddleware>();

    let mut second = ApplicationBuilder::new("second_application");
    second.configuration.configure::<StartupConfiguration>("startup_configuration");
    let mut second = second.build();
    second.use_factory(|_| -> OptionalConfigurationMiddleware { panic!("second application reached its middleware factory") });
    tokio::time::timeout(Duration::from_secs(5), second.run())
        .await
        .expect("application should reach its middleware factory");
}

#[tokio::test]
async fn startup_checks_request_registrations_before_resolving_arguments() {
    for (with_middleware, missing) in [false, true]
        .into_iter()
        .flat_map(|with_middleware| ["service", "optional", "required", "reload", "alias"].map(|missing| (with_middleware, missing)))
    {
        let mut builder = ApplicationBuilder::new("request_registration_check");
        if !with_middleware {
            builder.add_controllers();
            if missing != "service" {
                builder.service.add_singleton::<IntermediateService>();
            }
        }
        builder.service.add_transient::<ResolutionProbe>();
        builder.service.add_singleton::<ConstructorService>();
        if missing != "service" {
            builder.service.add_singleton::<MissingService>();
        }
        if missing != "optional" {
            builder.configuration.insert::<OptionalRequestConfiguration>(|_| {});
        }
        if missing != "required" {
            builder.configuration.insert::<RequiredRequestConfiguration>(|_| {});
        }
        if missing != "reload" {
            builder.configuration.insert::<ReloadableRequestConfiguration>(|_| {});
        }
        if missing != "alias" {
            builder.configuration.insert::<AliasRequestConfiguration>(|_| {});
        }
        let mut app = builder.build();
        assert!(app.service_provider.contains_service::<RoutingService>());
        // Startup must replace an already cached empty router with the compiled routes.
        let empty_routing = app.service_provider.get_service::<RoutingService>().await;
        assert!(empty_routing.get_allowed_methods("/registration-check").is_none());
        if with_middleware {
            app.use_middleware::<RequestMiddleware>();
        }
        let error = startup_error(app).await;
        assert!(error.contains("is not registered"), "missing {missing}, middleware={with_middleware}: {error}");
        assert!(error.contains(if with_middleware { "RequestMiddleware ->" } else { "Controller ->" }), "{error}");
        assert_eq!(
            RESOLUTIONS.load(Ordering::SeqCst),
            0,
            "missing {missing}, middleware={with_middleware}: all registrations must be checked before the first argument is resolved"
        );
    }
}
#[derive(DependencyInjectableService)]
struct SingletonHolder {
    _inner: Serv<IntermediateService>,
}

#[tokio::test]
#[should_panic(expected = "Captive dependency")]
async fn cycle_check_rejects_scoped_dependency_through_previously_visited_transient() {
    let mut builder = ApplicationBuilder::new("captive_graph");
    builder.validate_scopes(true);
    builder.service.add_scoped::<MissingService>();
    builder.service.add_transient::<IntermediateService>();
    builder.service.add_singleton::<SingletonHolder>();
    builder.service.check_dependency_cycles();
}

#[tokio::test]
async fn startup_skips_singleton_lifetime_checks_when_build_validation_is_disabled() {
    let mut builder = ApplicationBuilder::new("captive_resolution");
    builder.configuration.update::<HostBuilder>(|host| host.service_provider.validate_on_build = false);
    builder.service.add_scoped::<MissingService>();
    builder.service.add_singleton::<IntermediateService>();
    // Reaching the hosted worker's root lookup proves startup passed the singleton registration.
    builder.add_hosted_service::<HostedWorker>();
    let error = startup_error(builder.build()).await;
    assert!(error.contains("from the root provider") && error.contains("MissingService"), "{error}");
}

#[tokio::test]
async fn hosted_service_cannot_capture_scoped_dependency() {
    let mut builder = ApplicationBuilder::new("captive_hosted_service");
    builder.validate_scopes(true);
    builder.service.add_scoped::<MissingService>();
    builder.add_hosted_service::<HostedWorker>();
    let error = startup_error(builder.build()).await;
    assert!(error.contains("from the root provider") && error.contains("MissingService"), "{error}");
}

fn app_with_scoped_middleware_dependency(validate_scopes: bool) -> ApplicationBuilder {
    let mut builder = ApplicationBuilder::new("captive_middleware");
    builder.validate_scopes(validate_scopes);
    builder.service.add_scoped::<ConstructorService>();
    builder.service.add_scoped::<ResolutionProbe>();
    builder.service.add_scoped::<MissingService>();
    builder.configuration.insert::<OptionalRequestConfiguration>(|_| {});
    builder.configuration.insert::<RequiredRequestConfiguration>(|_| {});
    builder.configuration.insert::<ReloadableRequestConfiguration>(|_| {});
    builder.configuration.insert::<AliasRequestConfiguration>(|_| {});
    builder
}

#[tokio::test]
async fn middleware_constructor_cannot_capture_scoped_dependency() {
    let mut app = app_with_scoped_middleware_dependency(true).build();
    app.use_middleware::<RequestMiddleware>();
    let error = startup_error(app).await;
    assert!(error.contains(&format!("{} -> {}", type_name::<RequestMiddleware>(), type_name::<ConstructorService>())), "{error}");
}

#[tokio::test]
async fn disabling_validation_allows_scoped_dependencies_in_long_lived_constructors() {
    static STARTED: tokio::sync::Notify = tokio::sync::Notify::const_new();

    #[derive(DependencyInjectableService)]
    struct Worker {
        _dependency: Serv<MissingService>,
    }

    #[async_trait::async_trait]
    impl BackGroundService for Worker {
        async fn invoke_async(&mut self, _: CancellationToken) {
            STARTED.notify_one();
        }
    }

    let mut builder = app_with_scoped_middleware_dependency(false);
    builder.service.add_singleton::<IntermediateService>();
    builder.with_http_port(0).add_hosted_service::<Worker>();
    let mut app = builder.build();
    app.use_middleware::<RequestMiddleware>();
    tokio::select! {
        () = app.run() => panic!("application stopped before the worker started"),
        result = tokio::time::timeout(Duration::from_secs(5), STARTED.notified()) => result.unwrap(),
    }
}

struct ManualA;
struct ManualB;

#[async_trait::async_trait]
impl DependencyInjectableService for ManualA {
    fn dependencies() -> asp_dot_rust::dependency_injection::Dependency {
        use asp_dot_rust::dependency_injection::{Dependency, DependencyEdge};
        Dependency {
            constructor: vec![DependencyEdge::service::<ManualB>()],
            ..Default::default()
        }
    }

    async fn inject(scope: &asp_dot_rust::services::service_provider::ServiceProviderScope) -> Self {
        scope.get_service::<ManualB>().await;
        Self
    }
}

#[async_trait::async_trait]
impl DependencyInjectableService for ManualB {
    fn dependencies() -> asp_dot_rust::dependency_injection::Dependency {
        use asp_dot_rust::dependency_injection::{Dependency, DependencyEdge};
        Dependency {
            constructor: vec![DependencyEdge::service::<ManualA>()],
            ..Default::default()
        }
    }

    async fn inject(scope: &asp_dot_rust::services::service_provider::ServiceProviderScope) -> Self {
        scope.get_service::<ManualA>().await;
        Self
    }
}

#[test]
#[should_panic(expected = "Found circular dependency")]
fn handwritten_services_report_cycles_from_trait_metadata() {
    let mut builder = ApplicationBuilder::new("manual_cycle");
    builder.service.add_singleton::<ManualA>();
    builder.service.add_singleton::<ManualB>();
    builder.service.check_dependency_cycles();
}

#[test]
#[should_panic(expected = "Captive dependency")]
fn handwritten_service_metadata_is_used_for_lifetime_validation() {
    let mut builder = ApplicationBuilder::new("manual_lifetime");
    builder.validate_scopes(true);
    // Use a leaf registration for B so this graph has a lifetime error but no cycle.
    builder.service.add_scoped_as::<ManualB, MissingService>(|_| std::sync::Arc::new(ManualB));
    builder.service.add_singleton::<ManualA>();
    builder.service.check_dependency_cycles();
}
