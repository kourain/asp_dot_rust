use super::RouteContext;
use std::{collections::HashMap, future::Future, pin::Pin, rc::Rc};
use worker::{Method, Request, Response, Result};

pub(in crate::cloudflare_worker) type Reply = Pin<Box<dyn Future<Output = Result<Response>>>>;
pub(in crate::cloudflare_worker) type Handler = Rc<dyn Fn(Request, RouteContext) -> Reply>;

/// Handlers of one path: one for any method, or one per method.
#[derive(Default)]
struct Endpoints {
    any: Option<Handler>,
    methods: HashMap<Method, Handler>,
}

/// Routes matched with the same matchit version and path normalization as the native router.
#[derive(Default)]
pub(in crate::cloudflare_worker) struct Router(matchit::Router<Endpoints>);

impl Router {
    /// Adds `handler` for `method`, or for any method when it is `None`. Panics on a duplicate route.
    pub fn add(&mut self, path: &str, method: Option<Method>, handler: Handler) {
        let path = crate::route_path::join("", path);
        let mut endpoints = self.0.remove(&path).unwrap_or_default();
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
        self.0.insert(path.clone(), endpoints).unwrap_or_else(|e| panic!("Invalid route {path}: {e}"));
    }

    /// The handler for `path` and `method` with the decoded route parameters.
    /// HEAD falls back to GET. An unknown path gets 404 and an unsupported method 405.
    pub fn find(&self, path: &str, method: &Method) -> (Handler, HashMap<String, String>) {
        let Ok(route) = self.0.at(crate::route_path::normalize(path)) else {
            return (not_found(), HashMap::new());
        };
        let params = route
            .params
            .iter()
            .map(|(name, raw)| (name.to_owned(), urlencoding::decode(raw).unwrap_or_else(|_| raw.into()).into_owned()))
            .collect();
        let endpoints = route.value;
        let handler = endpoints
            .any
            .as_ref()
            .or_else(|| endpoints.methods.get(method))
            .or_else(|| (*method == Method::Head).then(|| endpoints.methods.get(&Method::Get)).flatten())
            .cloned()
            .unwrap_or_else(|| method_not_allowed(endpoints));
        (handler, params)
    }
}

fn not_found() -> Handler {
    Rc::new(|_, _| Box::pin(async { Response::error("Not Found", 404) }))
}

/// 405 with an `Allow` header listing the methods of `endpoints`, HEAD included when GET is.
fn method_not_allowed(endpoints: &Endpoints) -> Handler {
    let mut allowed: Vec<_> = endpoints.methods.keys().map(ToString::to_string).collect();
    if endpoints.methods.contains_key(&Method::Get) && !endpoints.methods.contains_key(&Method::Head) {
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
}
