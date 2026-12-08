mod services;
pub use services::{CfgOption, CfgRequire, Inject, Scope, Serv, Services};

use std::{collections::HashMap, future::Future, pin::Pin, rc::Rc};
use worker::{Env, Method, Request, Response, Result};

type Reply = Pin<Box<dyn Future<Output = Result<Response>>>>;
type Handler = Rc<dyn Fn(Request, RouteContext) -> Reply>;
type Middleware = Rc<dyn Fn(Request, RouteContext, Next) -> Reply>;

pub struct RouteContext {
    pub env: Env,
    pub services: Rc<Scope>,
    params: HashMap<String, String>,
}

impl RouteContext {
    pub fn param(&self, name: &str) -> Option<&String> {
        self.params.get(name)
    }
}

pub struct Next {
    middleware: std::vec::IntoIter<Middleware>,
    endpoint: Handler,
}

impl Next {
    pub async fn run(mut self, request: Request, context: RouteContext) -> Result<Response> {
        match self.middleware.next() {
            Some(invoke) => invoke(request, context, self).await,
            None => (self.endpoint)(request, context).await,
        }
    }
}

pub trait Controller {
    fn register(app: &mut Application);
}

#[derive(Default)]
struct Endpoints {
    any: Option<Handler>,
    methods: HashMap<Method, Handler>,
}

#[derive(Default)]
pub struct Application {
    router: matchit::Router<Endpoints>,
    middleware: Vec<Middleware>,
    pub services: Services,
}

impl Application {
    pub fn new() -> Self {
        Self::default()
    }

    fn register(&mut self, path: &str, method: Option<Method>, handler: Handler) {
        let path = crate::route_path::join("", path);
        let mut endpoints = self.router.remove(&path).unwrap_or_default();
        match method {
            Some(method) => {
                assert!(endpoints.any.is_none() && !endpoints.methods.contains_key(&method), "Duplicate {method} route {path}");
                endpoints.methods.insert(method, handler);
            }
            None => {
                assert!(endpoints.any.is_none() && endpoints.methods.is_empty(), "Duplicate route {path}");
                endpoints.any = Some(handler);
            }
        }
        self.router.insert(path.clone(), endpoints).unwrap_or_else(|e| panic!("Invalid route {path}: {e}"));
    }
    pub fn map<F, Fut>(&mut self, path: &str, handler: F) -> &mut Self
    where
        F: Fn(Request, RouteContext) -> Fut + 'static,
        Fut: Future<Output = Result<Response>> + 'static,
    {
        self.register(path, None, Rc::new(move |req, ctx| Box::pin(handler(req, ctx))));
        self
    }

    pub fn add_controller<C: Controller>(&mut self) -> &mut Self {
        C::register(self);
        self
    }

    pub fn map_action<F, Fut>(&mut self, method: Method, path: &str, action: F) -> &mut Self
    where
        F: Fn(Request, RouteContext) -> Fut + 'static,
        Fut: Future<Output = Result<Response>> + 'static,
    {
        self.register(path, Some(method), Rc::new(move |req, ctx| Box::pin(action(req, ctx))));
        self
    }

    /// Resolve D from this request's scope immediately before invoking the middleware.
    pub fn inject_invoke<D, F, Fut>(&mut self, invoke: F) -> &mut Self
    where
        D: Inject + 'static,
        F: Fn(Request, RouteContext, D, Next) -> Fut + 'static,
        Fut: Future<Output = Result<Response>> + 'static,
    {
        self.middleware.push(Rc::new(move |req, ctx, next| match ctx.services.resolve() {
            Ok(dep) => Box::pin(invoke(req, ctx, dep, next)),
            Err(err) => Box::pin(async { Err(err) }),
        }));
        self
    }

    pub async fn fetch(self, request: Request, env: Env) -> Result<Response> {
        let url = request.url()?;
        let mut params = HashMap::new();
        let endpoint: Handler = match self.router.at(crate::route_path::normalize(url.path())) {
            Ok(route) => {
                for (name, raw) in route.params.iter() {
                    params.insert(name.to_owned(), urlencoding::decode(raw).unwrap_or_else(|_| raw.into()).into_owned());
                }
                let method = request.method();
                route
                    .value
                    .any
                    .as_ref()
                    .or_else(|| route.value.methods.get(&method))
                    .or_else(|| (method == Method::Head).then(|| route.value.methods.get(&Method::Get)).flatten())
                    .cloned()
                    .unwrap_or_else(|| {
                        let mut allowed: Vec<_> = route.value.methods.keys().map(ToString::to_string).collect();
                        if route.value.methods.contains_key(&Method::Get) && !route.value.methods.contains_key(&Method::Head) {
                            allowed.push("HEAD".into());
                        }
                        allowed.sort();
                        let allow = allowed.join(", ");
                        Rc::new(move |_, _| {
                            let allow = allow.clone();
                            Box::pin(async move {
                                let mut response = Response::error("Method Not Allowed", 405)?;
                                response.headers_mut().set("Allow", &allow)?;
                                Ok(response)
                            })
                        })
                    })
            }
            Err(_) => Rc::new(|_, _| Box::pin(async { Response::error("Not Found", 404) })),
        };
        let ctx = RouteContext {
            env,
            services: Rc::new(Scope::new(Rc::new(self.services))),
            params,
        };
        Next {
            middleware: self.middleware.into_iter(),
            endpoint,
        }
        .run(request, ctx)
        .await
    }
}
