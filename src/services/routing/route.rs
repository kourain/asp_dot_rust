use std::{any::Any, collections::HashMap, sync::Arc};

#[cfg(feature = "controller")]
use crate::controller::Controller;
use crate::http_context::HttpContext;

#[cfg(feature = "controller")]
pub(crate) type ControllerActivator = fn(HttpContext) -> std::pin::Pin<Box<dyn Future<Output = Box<dyn Controller>> + Send>>;
pub type RouteAttributeMap = HashMap<&'static str, Box<dyn Any + Send + Sync + 'static>>;

type EndpointHandler = dyn for<'a> Fn(&'a mut HttpContext) -> futures::future::BoxFuture<'a, ()> + Send + Sync;

pub(crate) enum EndpointActivator {
    ApplicationRoute(Box<EndpointHandler>),
    #[cfg(feature = "controller")]
    Controller(ControllerActivator),
}

impl std::fmt::Debug for EndpointActivator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::ApplicationRoute(_) => "ApplicationRoute",
            #[cfg(feature = "controller")]
            Self::Controller(_) => "Controller",
        })
    }
}

pub(crate) type MethodEndpoints = HashMap<http::Method, Arc<Endpoint>>;

pub(crate) enum RouteType {
    Methods(MethodEndpoints),
    AnyMethod(Arc<Endpoint>),
}
#[derive(Debug)]
pub struct Endpoint {
    pub controller_name: &'static str,
    pub controller_type_name: &'static str,
    pub action_name: &'static str,
    pub metadata: EndpointMetadata,
    pub(crate) activator: EndpointActivator,
}
impl Endpoint {
    /// The controller action, or the handler of a mapped endpoint.
    pub(crate) fn source(&self) -> String {
        match self.controller_type_name {
            "" => self.action_name.to_owned(),
            controller => format!("{controller}::{}", self.action_name),
        }
    }

    /// Route metadata from `#[attr(key = value)]` or `RouteHandlerBuilder::with_metadata`
    pub fn attributes(&self) -> &EndpointMetadata {
        &self.metadata
    }
}
#[derive(Debug)]
pub struct EndpointMetadata(RouteAttributeMap);
impl EndpointMetadata {
    pub(crate) fn new(val: RouteAttributeMap) -> Self {
        Self(val)
    }

    pub(crate) fn insert<V: Send + Sync + 'static>(&mut self, key: &'static str, value: V) {
        self.0.insert(key, Box::new(value));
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
