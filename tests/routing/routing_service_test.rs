use asp_dot_rust::controller::{ActionResult, ActionRoute, Controller, RoutingError};
use asp_dot_rust::dependency_injection::DependencyInjectableController;
use asp_dot_rust::http_context::HttpContext;
use asp_dot_rust::services::routing::{RoutingResult, RoutingService, RoutingServiceBuilder};
use std::collections::HashSet;

struct TestController;
#[async_trait::async_trait]
impl DependencyInjectableController for TestController {
    async fn inject(_http_context: HttpContext) -> Self {
        TestController
    }
}
#[async_trait::async_trait]
impl Controller for TestController {
    async fn routing(&mut self, _method_name: &'static str) -> Result<Option<Box<dyn ActionResult>>, RoutingError> {
        Err(RoutingError::ActionNotFound)
    }
}

/// Routes with text beside a parameter or with braces. Each accepts GET and DELETE and matches the path next to it.
const MIXED_ROUTES: [(&str, &str); 4] = [
    ("reports/report-{id}.pdf", "/reports/report-7.pdf"),
    ("tệp/tệp-{id}.pdf", "/tệp/tệp-7.pdf"),
    ("archives/{id}.json/{*rest}", "/archives/7.json/a/b"),
    ("braces/{{x}}/{id}", "/braces/{x}/7"),
];

/// `/home` accepts GET and POST, `/home/{id}` and `/home/files/{*path}` accept GET only.
/// `/café` accepts GET and POST, the routes below it accept GET only.
fn build_test_service() -> RoutingService {
    let mut builder = RoutingServiceBuilder::default();
    for method in ["get", "delete"] {
        for (route, _) in MIXED_ROUTES {
            builder.add_controller_route::<TestController>("", ActionRoute::new(method, vec![method], route));
        }
    }
    for (action, method, route) in [("index", "get", ""), ("create", "post", ""), ("by_name", "get", "{tên}/sửa"), ("brace", "get", "{{é}}")] {
        builder.add_controller_route::<TestController>("café", ActionRoute::new(action, vec![method], route));
    }
    builder.register_controller::<TestController>(
        "home",
        vec![
            ActionRoute::new("index", vec!["get"], ""),
            ActionRoute::new("create", vec!["post"], ""),
            ActionRoute::new("by_id", vec!["get"], "{id}"),
            ActionRoute::new("file", vec!["get"], "files/{*path}"),
        ],
    );
    let (service, _) = builder.build();
    service
}

#[test]
fn resolve_returns_found_for_a_registered_route_and_method() {
    let service = build_test_service();
    let uri = http::Uri::from_static("/home");
    let resolved = service.resolve(&uri, &http::Method::GET);
    match resolved.route_info {
        RoutingResult::Found(info) => {
            assert_eq!(info.action_name, "index");
        }
        other => panic!("expected Found, got {:?}", other),
    }
}

#[test]
fn resolve_returns_not_found_for_an_unregistered_path() {
    let service = build_test_service();
    let uri = http::Uri::from_static("/does-not-exist");
    let resolved = service.resolve(&uri, &http::Method::GET);
    assert!(matches!(resolved.route_info, RoutingResult::NotFound));
}

#[test]
fn resolve_returns_method_not_allowed_and_lists_registered_methods() {
    let service = build_test_service();
    let uri = http::Uri::from_static("/home");
    let resolved = service.resolve(&uri, &http::Method::DELETE);
    match resolved.route_info {
        RoutingResult::MethodNotAllowed(methods) => {
            let methods: HashSet<_> = methods.into_iter().collect();
            assert_eq!(methods, HashSet::from([http::Method::GET, http::Method::POST]));
        }
        other => panic!("expected MethodNotAllowed, got {:?}", other),
    }
}

#[test]
fn resolve_extracts_path_params() {
    let service = build_test_service();
    let uri = http::Uri::from_static("/home/42");
    let resolved = service.resolve(&uri, &http::Method::GET);
    assert_eq!(resolved.route_values.get("id").map(|v| (v.value.as_str(), v.is_decoded)), Some(("42", true)));
    assert!(matches!(resolved.route_info, RoutingResult::Found(_)));
}

#[test]
fn query_params_are_url_decoded_for_both_key_and_value() {
    let service = build_test_service();
    let uri = http::Uri::from_static("/home?na%20me=John%20Doe");
    let resolved = service.resolve(&uri, &http::Method::GET);
    assert_eq!(resolved.query_values.get("na me").map(|v| (v.value.as_str(), v.is_decoded)), Some(("John Doe", true)));
}

#[test]
fn query_params_without_equals_sign_become_empty_string_values() {
    let service = build_test_service();
    let uri = http::Uri::from_static("/home?flag");
    let resolved = service.resolve(&uri, &http::Method::GET);
    assert_eq!(resolved.query_values.get("flag").map(|v| (v.value.as_str(), v.is_decoded)), Some(("", true)));
}

#[test]
fn get_allowed_methods_returns_registered_methods_for_a_path() {
    let service = build_test_service();
    assert_eq!(service.get_allowed_methods("/home/"), Some(HashSet::from([http::Method::GET, http::Method::POST])));
    assert_eq!(service.get_allowed_methods("/home/42///"), Some(HashSet::from([http::Method::GET])));
    assert_eq!(service.get_allowed_methods("/does-not-exist"), None);
}

#[test]
fn a_route_of_any_shape_can_have_several_methods() {
    let service = build_test_service();
    for (route, path) in MIXED_ROUTES {
        assert_eq!(service.get_allowed_methods(path), Some(HashSet::from([http::Method::GET, http::Method::DELETE])), "{route}");
    }
}

#[test]
fn explicit_head_takes_priority_over_get_after_path_normalization() {
    let mut builder = RoutingServiceBuilder::default();
    builder.register_controller::<TestController>("/", vec![
        ActionRoute::new("index", vec!["get"], "/"),
        ActionRoute::new("headers", vec!["head"], "/"),
    ]);
    let (service, _) = builder.build();
    assert_eq!(service.get_allowed_methods("/"), Some(HashSet::from([http::Method::GET, http::Method::HEAD])));
    for (method, expected) in [(http::Method::HEAD, "headers"), (http::Method::GET, "index")] {
        let resolved = service.resolve(&http::Uri::from_static("/"), &method);
        assert!(matches!(resolved.route_info, RoutingResult::Found(route) if route.action_name == expected));
    }
}

fn resolve_get(path_and_query: &str) -> asp_dot_rust::services::routing::ResolvedRoute {
    build_test_service().resolve(&path_and_query.parse::<http::Uri>().unwrap(), &http::Method::GET)
}

#[test]
fn path_params_are_percent_decoded_after_matching() {
    assert_eq!(resolve_get("/home/a%20b").route_values.get("id").map(|v| (v.value.as_str(), v.is_decoded)), Some(("a b", true)));
    assert_eq!(resolve_get("/home/%E1%BA%BF").route_values.get("id").map(|v| (v.value.as_str(), v.is_decoded)), Some(("ế", true)));
    // `+` is a plain character in a path.
    assert_eq!(resolve_get("/home/a+b").route_values.get("id").map(|v| (v.value.as_str(), v.is_decoded)), Some(("a+b", true)));
    // An encoded slash stays inside its segment, the route still matched on the raw path.
    let resolved = resolve_get("/home/a%2Fb");
    assert!(matches!(resolved.route_info, RoutingResult::Found(_)));
    assert_eq!(resolved.route_values.get("id").map(|v| (v.value.as_str(), v.is_decoded)), Some(("a/b", true)));
    assert_eq!(resolve_get("/home/files/x%20y/z").route_values.get("path").map(|v| (v.value.as_str(), v.is_decoded)), Some(("x y/z", true)));
}

#[test]
fn path_params_with_invalid_utf8_are_reported_not_altered() {
    let resolved = resolve_get("/home/%FF");
    assert!(matches!(resolved.route_info, RoutingResult::Found(_)));
    assert_eq!(resolved.route_values.get("id").map(|v| (v.value.as_str(), v.is_decoded)), Some(("%FF", false)));
}

#[test]
fn query_plus_is_a_space_and_encoded_plus_is_a_plus() {
    let resolved = resolve_get("/home?a+b=c+d&sum=1%2B1");
    assert_eq!(resolved.query_values.get("a b").map(|v| (v.value.as_str(), v.is_decoded)), Some(("c d", true)));
    assert_eq!(resolved.query_values.get("sum").map(|v| (v.value.as_str(), v.is_decoded)), Some(("1+1", true)));
}

#[test]
fn query_value_keeps_everything_after_the_first_equals_sign() {
    assert_eq!(resolve_get("/home?a=b=c").query_values.get("a").map(|v| (v.value.as_str(), v.is_decoded)), Some(("b=c", true)));
}

#[test]
fn query_flag_is_present_with_an_empty_value_and_absent_keys_are_missing() {
    let resolved = resolve_get("/home?debug&other=");
    assert_eq!(resolved.query_values.get("debug").map(|v| (v.value.as_str(), v.is_decoded)), Some(("", true)));
    assert_eq!(resolved.query_values.get("other").map(|v| (v.value.as_str(), v.is_decoded)), Some(("", true)));
    assert!(resolved.query_values.get("missing").is_none());
}

#[test]
fn query_repeated_key_keeps_the_last_occurrence() {
    let resolved = resolve_get("/home?id=1&id=2&id=3");
    assert_eq!(resolved.query_values.get("id").map(|v| (v.value.as_str(), v.is_decoded)), Some(("3", true)));
    assert_eq!(resolved.query_values.len(), 1);
}

#[test]
fn query_empty_pairs_and_empty_keys_are_skipped() {
    let resolved = resolve_get("/home?&&x=1&&=v&");
    assert_eq!(resolved.query_values.len(), 1);
    assert_eq!(resolved.query_values.get("x").map(|v| (v.value.as_str(), v.is_decoded)), Some(("1", true)));
}

#[test]
fn query_value_with_invalid_utf8_is_reported_with_its_raw_text() {
    let resolved = resolve_get("/home?term=%FF&ok=1");
    assert_eq!(resolved.query_values.get("term").map(|v| (v.value.as_str(), v.is_decoded)), Some(("%FF", false)));
    assert_eq!(resolved.query_values.get("ok").map(|v| (v.value.as_str(), v.is_decoded)), Some(("1", true)));
}

#[test]
fn query_last_occurrence_decides_between_a_valid_and_an_invalid_value() {
    let invalid_last = resolve_get("/home?term=ok&term=%FF");
    assert!(matches!(invalid_last.query_values.get("term"), Some(v) if !v.is_decoded && v.value == "%FF"));
    let valid_last = resolve_get("/home?term=%FF&term=ok");
    assert_eq!(valid_last.query_values.get("term").map(|v| (v.value.as_str(), v.is_decoded)), Some(("ok", true)));
}

#[test]
fn query_key_with_invalid_utf8_is_dropped() {
    let resolved = resolve_get("/home?%FF=v&ok=1");
    assert_eq!(resolved.query_values.len(), 1);
    assert_eq!(resolved.query_values.get("ok").map(|v| (v.value.as_str(), v.is_decoded)), Some(("1", true)));
}

#[test]
fn query_is_parsed_even_when_the_route_is_not_found_or_the_method_is_not_allowed() {
    let service = build_test_service();
    let not_found = service.resolve(&"/nope?a=1".parse().unwrap(), &http::Method::GET);
    assert_eq!(not_found.query_values.get("a").map(|v| (v.value.as_str(), v.is_decoded)), Some(("1", true)));
    let not_allowed = service.resolve(&"/home?a=1".parse().unwrap(), &http::Method::DELETE);
    assert_eq!(not_allowed.query_values.get("a").map(|v| (v.value.as_str(), v.is_decoded)), Some(("1", true)));
    assert!(not_allowed.route_values.is_empty());
}

#[test]
fn non_ascii_routes_match_their_percent_encoded_path() {
    let service = build_test_service();
    let resolve = |path: &str| service.resolve(&path.parse().unwrap(), &http::Method::GET);
    let action = |path: &str| match resolve(path).route_info {
        RoutingResult::Found(endpoint) => Some(endpoint.action_name),
        _ => None,
    };
    for path in ["/caf%C3%A9", "/caf%c3%a9", "/caf%C3%A9/"] {
        assert_eq!(action(path), Some("index"), "{path}");
        assert_eq!(service.get_allowed_methods(path), Some(HashSet::from([http::Method::GET, http::Method::POST])), "{path}");
    }
    assert_eq!(service.get_allowed_methods("/café"), service.get_allowed_methods("/caf%C3%A9"));
    assert_eq!(action("/caf%C3%A9/%7B%C3%A9%7D"), None, "ASCII escapes are not decoded");

    let edit = "/caf%C3%A9/A%2Fb%e1%ba%bf/s%E1%BB%ADa";
    assert_eq!(action(edit), Some("by_name"));
    assert_eq!(resolve(edit).route_values.get("tên").map(|v| (v.value.as_str(), v.is_decoded)), Some(("A/bế", true)));

    assert_eq!(action("/home"), Some("index"));
    assert_eq!(action("/%68ome"), None, "an escaped ASCII character does not match the plain one");
}

#[test]
fn dot_segments_are_resolved_before_matching() {
    let service = build_test_service();
    let resolve = |path: &str| service.resolve(&path.parse().unwrap(), &http::Method::GET);
    let action = |path: &str| match resolve(path).route_info {
        RoutingResult::Found(endpoint) => Some(endpoint.action_name),
        _ => None,
    };
    for (path, expected) in [
        ("/home/..", None),
        ("/home/%2e%2E", None),
        ("/home/files/../..", None),
        ("/x/../home", Some("index")),
        ("/x/.%2e/home/", Some("index")),
        ("/home/./42/%2e", Some("by_id")),
        ("/home/files/../42", Some("by_id")),
    ] {
        assert_eq!(action(path), expected, "{path}");
    }
    assert_eq!(service.get_allowed_methods("/x/../home"), service.get_allowed_methods("/home"));

    let value = |path: &str, name: &str| resolve(path).route_values.get(name).map(|v| v.value.clone());
    assert_eq!(value("/home/files/a/%2e%2e/b", "path").as_deref(), Some("b"));
    // An encoded slash or percent sign is data, so these segments are not dot segments.
    assert_eq!(value("/home/..%2F42", "id").as_deref(), Some("../42"));
    assert_eq!(value("/home/%252e%252e", "id").as_deref(), Some("%2e%2e"));
    assert_eq!(value("/home/...", "id").as_deref(), Some("..."));
}
