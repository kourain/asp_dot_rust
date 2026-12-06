use std::{any::Any, collections::HashMap, sync::Arc};

use crate::http_context::HttpContext;
#[cfg(feature = "controller")]
use crate::{controller::Controller, http_context::HttpContextRef};

#[cfg(feature = "controller")]
pub(crate) type ControllerActivator = fn(HttpContextRef) -> std::pin::Pin<Box<dyn Future<Output = Box<dyn Controller>> + Send>>;
pub type RouteAttributeMap = HashMap<&'static str, Box<dyn Any + Send + Sync + 'static>>;

type EndpointHandler = dyn for<'a> Fn(&'a mut HttpContext) -> futures::future::BoxFuture<'a, ()> + Send + Sync;

pub(crate) enum RouteActivator {
    ApplicationRoute(Box<EndpointHandler>),
    #[cfg(feature = "controller")]
    Controller(ControllerActivator),
}

impl std::fmt::Debug for RouteActivator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::ApplicationRoute(_) => "ApplicationRoute",
            #[cfg(feature = "controller")]
            Self::Controller(_) => "Controller",
        })
    }
}

pub(crate) enum RouteType {
    #[cfg(feature = "controller")]
    ByMethod(HashMap<http::Method, Arc<Route>>),
    Any(Arc<Route>),
}
#[derive(Debug)]
pub struct Route {
    pub controller_name: &'static str,
    pub controller_type_name: &'static str,
    pub action_name: &'static str,
    pub route_attr: RouteAttribute,
    pub(crate) activator: RouteActivator,
}
impl Route {
    /// The attributes of the route, set with `#[attr(key = value)]` and `#[max_body_size(bytes)]`.
    pub fn attributes(&self) -> &RouteAttribute {
        &self.route_attr
    }
}
#[derive(Debug)]
pub struct RouteAttribute(RouteAttributeMap);
impl RouteAttribute {
    pub(crate) fn new(val: RouteAttributeMap) -> Self {
        Self(val)
    }
    /// The value of `key` when it was stored as exactly the type `T`, `None` when there is no such attribute or it is of another type.
    pub fn get<T: Send + Sync + Clone + 'static>(&self, key: &str) -> Option<T> {
        if let Some(val) = self.0.get(key) {
            return val.downcast_ref::<T>().cloned();
        }
        None
    }

    pub fn contains(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[doc(hidden)]
pub trait SendEndpointCall<'a> {
    fn call(self, ctx: &'a mut HttpContext) -> impl Future<Output = ()> + Send + 'a;
}

impl<'a, F, Fut> SendEndpointCall<'a> for F
where
    F: FnOnce(&'a mut HttpContext) -> Fut,
    Fut: Future<Output = ()> + Send + 'a,
{
    fn call(self, ctx: &'a mut HttpContext) -> impl Future<Output = ()> + Send + 'a {
        self(ctx)
    }
}
