use std::{collections::HashMap, sync::Arc};

use matchit::{InsertError, Params, Router};

use crate::services::routing::{Endpoint, MethodEndpoints, RouteType};

/// The registered routes. `matchit` cannot look up a pattern, and removing one can leave a part of it behind,
/// so the router holds only the position of each route.
#[derive(Default)]
pub(crate) struct RouteTable {
    router: Router<usize>,
    positions: HashMap<String, usize>,
    routes: Vec<RouteType>,
}

impl RouteTable {
    pub(crate) fn insert(&mut self, pattern: &str, route: RouteType) -> Result<(), InsertError> {
        let position = self.routes.len();
        self.router.insert(pattern, position)?;
        self.positions.insert(pattern.to_owned(), position);
        self.routes.push(route);
        Ok(())
    }

    /// The endpoints of exactly this pattern by HTTP method, empty for a new pattern. `None` when one endpoint
    /// handles every method.
    pub(crate) fn methods_mut(&mut self, pattern: &str) -> Result<Option<&mut MethodEndpoints>, InsertError> {
        if !self.positions.contains_key(pattern) {
            self.insert(pattern, RouteType::Methods(HashMap::new()))?;
        }
        Ok(match &mut self.routes[self.positions[pattern]] {
            RouteType::Methods(endpoints) => Some(endpoints),
            RouteType::AnyMethod(_) => None,
        })
    }

    /// The endpoints that this pattern has for `methods`, or its endpoint for every method.
    pub(crate) fn endpoints_mut(&mut self, pattern: &str, methods: &[http::Method]) -> Vec<&mut Arc<Endpoint>> {
        match &mut self.routes[self.positions[pattern]] {
            RouteType::Methods(endpoints) => endpoints.iter_mut().filter(|(method, _)| methods.contains(method)).map(|(_, endpoint)| endpoint).collect(),
            RouteType::AnyMethod(endpoint) => vec![endpoint],
        }
    }

    /// The route that matches a request path, and its parameters.
    pub(crate) fn at<'path>(&self, path: &'path str) -> Option<(&RouteType, Params<'_, 'path>)> {
        let matched = self.router.at(path).ok()?;
        Some((&self.routes[*matched.value], matched.params))
    }
}
