use crate::{
    services::{
        openapi::{OpenApiService, RegisteredOperation},
        routing::{Endpoint, EndpointActivator, EndpointMetadata, RouteType, RoutingService, SendEndpointCall, routing_service::encode_non_ascii},
    },
};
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
    /// In the order of registration. `matchit` cannot look up a pattern, and removing one can leave a part of it behind.
    _routes: Vec<(String, RouteType)>,
    /// Finds conflicts between patterns when they are registered.
    _patterns: Router<()>,
    #[cfg(feature = "controller")]
    pub(crate) _registered_controllers: HashSet<TypeId>,
    pub(crate) dependencies: HashMap<&'static str, fn() -> Vec<crate::dependency_injection::DependencyEdge>>,
    /// Flat list of operations for OpenAPI generation.
    _operations: Vec<RegisteredOperation>,
}

impl RoutingServiceBuilder {
    /// Registers a mapped endpoint for `methods`, or for every method when there are none. Returns its pattern.
    #[track_caller]
    pub(crate) fn add_endpoint<F>(&mut self, path: String, methods: &[http::Method], handler: F) -> String
    where
        F: for<'a> SendEndpointCall<'a> + Clone + Send + Sync + 'static,
    {
        let path = Self::join_route("", &path);
        let pattern = encode_non_ascii(&path, true).into_owned();
        let endpoint = |handler: F| {
            Arc::new(Endpoint {
                controller_name: "",
                controller_type_name: "",
                action_name: std::any::type_name::<F>(),
                metadata: EndpointMetadata::new(HashMap::new()),
                activator: EndpointActivator::ApplicationRoute(Box::new(move |ctx| Box::pin(handler.clone().call(ctx)))),
            })
        };
        if methods.is_empty() {
            if let Err(error) = self._patterns.insert(pattern.as_str(), ()) {
                panic!("Failed to insert mapped endpoint {path}: {error}");
            }
            self._routes.push((pattern.clone(), RouteType::MappedEnpoint(endpoint(handler))));
            return pattern;
        }
        let method_map = match self.methods_of(&pattern) {
            Ok(methods) => methods,
            Err(error) => panic!("Failed to insert mapped endpoint {path}: {error}"),
        };
        for method in methods {
            if let Some(old) = method_map.insert(method.clone(), endpoint(handler.clone())) {
                let old = format!("{}::{}", old.controller_type_name, old.action_name);
                panic!("Duplicate route \"{path}\", method {method} at \"{}\" and \"{}\"", old.trim_start_matches("::"), std::any::type_name::<F>());
            }
        }
        pattern
    }

    /// Adds metadata to the endpoint that `add_endpoint` registered for this pattern and these methods.
    pub(crate) fn add_metadata<V: Clone + Send + Sync + 'static>(&mut self, pattern: &str, methods: &[http::Method], key: &'static str, value: V) {
        let route = self._routes.iter_mut().find(|(known, _)| known == pattern).map(|(_, route)| route);
        let endpoints = match route.expect("the endpoint is registered") {
            RouteType::MappedEnpoint(endpoint) => vec![endpoint],
            RouteType::MethodEndpoints(map) => map.iter_mut().filter(|(method, _)| methods.contains(method)).map(|(_, endpoint)| endpoint).collect(),
        };
        for endpoint in endpoints {
            Arc::get_mut(endpoint).expect("only the running application shares endpoints").metadata.insert(key, value.clone());
        }
    }

    /// The endpoints of exactly this pattern by method: matching a URL here could confuse static
    /// routes with parameters or silently merge different parameter names.
    fn methods_of(&mut self, pattern: &str) -> Result<&mut HashMap<http::Method, Arc<Endpoint>>, String> {
        let position = match self._routes.iter().position(|(known, _)| known == pattern) {
            Some(position) => position,
            None => {
                self._patterns.insert(pattern, ()).map_err(|error| error.to_string())?;
                self._routes.push((pattern.to_owned(), RouteType::MethodEndpoints(HashMap::new())));
                self._routes.len() - 1
            }
        };
        match &mut self._routes[position].1 {
            RouteType::MethodEndpoints(methods) => Ok(methods),
            RouteType::MappedEnpoint(_) => Err("an Application::map endpoint already handles every method".into()),
        }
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
    pub fn add_controller_route<T>(&mut self, root_route: &str, action: ActionRoute)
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
            metadata: EndpointMetadata::new(action.route_attribute_map),
            activator: EndpointActivator::Controller(activator_async),
        });

        for method in action.method {
            let http_method = match http::Method::from_str(&method.to_uppercase()) {
                Ok(method) => method,
                Err(error) => panic!("Invalid HTTP method {method} for route {route} at {}::{action_name}: {error}", std::any::type_name::<T>()),
            };
            let method_map = match self.methods_of(&encode_non_ascii(&route, true)) {
                Ok(methods) => methods,
                Err(error) => panic!("Failed to insert route {route} at {}::{action_name}: {error}", std::any::type_name::<T>()),
            };
            if let Some(old) = method_map.get(&http_method) {
                panic!(
                    "Duplicate route \"{}\", method {} at \"{}::{}\" and \"{}::{}\"",
                    route, method, old.controller_type_name, old.action_name, route_info.controller_type_name, route_info.action_name
                );
            }
            method_map.insert(http_method.clone(), route_info.clone());
            self._operations.push(RegisteredOperation {
                path: route.clone(),
                method: http_method,
                controller_name,
                action_name,
            });
        }
    }
    pub fn build(self) -> (RoutingService, OpenApiService) {
        let mut router = Router::new();
        for (pattern, route) in self._routes {
            router.insert(pattern, route).expect("the pattern was checked when it was registered");
        }
        (RoutingService { _router: router }, OpenApiService { _operations: self._operations })
    }
}
