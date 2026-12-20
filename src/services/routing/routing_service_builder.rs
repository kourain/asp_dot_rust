use crate::services::routing::{Endpoint, EndpointActivator, EndpointMetadata, RouteType, RoutingService, SendEndpointCall, routing_service::encode_non_ascii};
#[cfg(feature = "openapi")]
use crate::services::openapi::{OpenApiService, RegisteredOperation};
#[cfg(feature = "controller")]
use crate::{controller::{ActionRoute, Controller}, services::routing::ControllerActivator};
use matchit::Router;
#[cfg(feature = "controller")]
use std::{any::TypeId, collections::HashSet, str::FromStr};
use std::{
    collections::HashMap,
    sync::Arc,
};

#[derive(Default)]
pub struct RoutingServiceBuilder {
    _router: Router<RouteType>,
    #[cfg(feature = "controller")]
    pub(crate) _registered_controllers: HashSet<TypeId>,
    pub(crate) dependencies: HashMap<&'static str, fn() -> Vec<crate::dependency_injection::DependencyEdge>>,
    /// Flat list of operations for OpenAPI generation.
    #[cfg(feature = "openapi")]
    _operations: Vec<RegisteredOperation>,
}

impl RoutingServiceBuilder {
    #[track_caller]
    pub(crate) fn add_endpoint<F>(&mut self, path: String, handler: F)
    where
        F: for<'a> SendEndpointCall<'a> + Clone + Send + Sync + 'static,
    {
        let path = Self::join_route("", &path);
        let endpoint = RouteType::MappedEnpoint(Arc::new(Endpoint {
            controller_name: "",
            controller_type_name: "",
            action_name: std::any::type_name::<F>(),
            metadata: EndpointMetadata::new(HashMap::new()),
            activator: EndpointActivator::ApplicationRoute(Box::new(move |ctx| Box::pin(handler.clone().call(ctx)))),
        }));
        self._router
            .insert(encode_non_ascii(&path, true), endpoint)
            .unwrap_or_else(|error| panic!("Failed to insert mapped endpoint {path}: {error}"));
    }

    #[cfg(feature = "controller")]
    #[track_caller]
    pub fn register_controller<T>(&mut self, root_route: &'static str, action_routes: Vec<ActionRoute>)
    where
        T: Controller,
    {
        self.register_controller_type::<T>();
        for action in action_routes {
            self.add_controller_route::<T>(root_route, action);
        }
    }

    #[cfg(feature = "controller")]
    #[track_caller]
    pub fn register_controller_type<T>(&mut self)
    where
        T: Controller,
    {
        self.dependencies.insert(std::any::type_name::<T>(), || T::dependencies().constructor);
        if !self._registered_controllers.insert(TypeId::of::<T>()) {
            panic!("Registered Controller {} twice", std::any::type_name::<T>());
        }
    }

    pub fn join_route(root_route: &str, action_route: &str) -> String {
        let root = root_route.trim_matches('/');
        let action = action_route.trim_matches('/');
        match (root.is_empty(), action.is_empty()) {
            (true, true) => "/".into(),
            (true, false) => format!("/{action}"),
            (false, true) => format!("/{root}"),
            (false, false) => format!("/{root}/{action}"),
        }
    }

    #[cfg(feature = "controller")]
    #[track_caller]
    pub fn add_controller_route<T>(&mut self, root_route: &str, mut action: ActionRoute)
    where
        T: Controller,
    {
        self.dependencies.insert(std::any::type_name::<T>(), || T::dependencies().constructor);
        let route = Self::join_route(root_route, action.route);
        assert!(!action.method.is_empty(), "Controller route {route} requires at least one HTTP method");
        let action_name = action.action_name;
        let controller_name: &'static str = std::any::type_name::<T>().rsplit("::").next().unwrap_or(std::any::type_name::<T>());
        let activator_async: ControllerActivator = |http_context| Box::pin(async move { Box::new(T::inject(http_context).await) as Box<dyn Controller> });
        let route_info = Arc::new(Endpoint {
            controller_name,
            controller_type_name: std::any::type_name::<T>(),
            action_name,
            metadata: EndpointMetadata::new(std::mem::take(&mut action.route_attribute_map)),
            activator: EndpointActivator::Controller(activator_async),
        });

        // Remove by the exact pattern: matching a URL here could confuse static
        // routes with parameters or silently merge different parameter names.
        let pattern = encode_non_ascii(&route, true);
        let mut method_map = match self._router.remove(pattern.as_ref()) {
            None => HashMap::new(),
            Some(RouteType::ControllerEndpoint(methods)) => methods,
            Some(endpoint @ RouteType::MappedEnpoint(_)) => {
                self._router.insert(pattern.as_ref(), endpoint).expect("restore existing mapped endpoint");
                panic!("Cannot register controller route {route}: an Application::map endpoint already handles");
            }
        };
        for method in std::mem::take(&mut action.method) {
            let http_method = match http::Method::from_str(&method.to_uppercase()) {
                Ok(method) => method,
                Err(error) => panic!("Invalid HTTP method {method} for route {route} at {}::{action_name}: {error}", std::any::type_name::<T>()),
            };
            if let Some(old) = method_map.get(&http_method) {
                panic!(
                    "Duplicate route \"{}\", method {} at \"{}::{}\" and \"{}::{}\"",
                    route, method, old.controller_type_name, old.action_name, route_info.controller_type_name, route_info.action_name
                );
            }
            method_map.insert(http_method.clone(), route_info.clone());
            #[cfg(feature = "openapi")]
            self._operations.push(RegisteredOperation {
                path: route.clone(),
                method: http_method,
                controller_name,
                action_name,
                doc: action.doc.clone(),
            });
        }
        if let Err(error) = self._router.insert(pattern.as_ref(), RouteType::ControllerEndpoint(method_map)) {
            panic!("Failed to insert route {route} at {}::{action_name}: {error}", std::any::type_name::<T>());
        }
    }
    /// Moves the operations registered so far into the service that serves the OpenAPI document.
    #[cfg(feature = "openapi")]
    pub fn take_open_api_service(&mut self) -> OpenApiService {
        OpenApiService { _operations: std::mem::take(&mut self._operations) }
    }

    pub fn build(self) -> RoutingService {
        RoutingService { _router: self._router }
    }
}
