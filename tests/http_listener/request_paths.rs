use super::{body_of, ports::free_port, raw_request, start, status_of};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_path_check_in_middleware_sees_the_routed_path() {
    let port = free_port();
    start(
        port,
        |_| {},
        |app| {
            app.Use(async |ctx, next| {
                if ctx.request.path().starts_with("/admin") {
                    ctx.response.status_code = http::StatusCode::UNAUTHORIZED;
                } else {
                    next(ctx).await.unwrap();
                }
            });
            app.map("/admin/{id}", async |ctx| ctx.response.body = b"admin".to_vec());
            app.map("/admin/{tenant}/users", async |ctx| ctx.response.body = b"admin".to_vec());
            app.map("/users", async |ctx| {
                ctx.response.status_code = http::StatusCode::OK;
                ctx.response.body = b"users".to_vec();
            });
        },
    )
    .await;

    for (path, status, body) in [
        ("/admin/7", 401, ""),
        ("/public/../admin/7", 401, ""),
        ("/users", 200, "users"),
        ("/admin/..", 404, "Not Found"),
        ("/admin/%2e%2e", 404, "Not Found"),
        ("/admin/../users", 200, "users"),
        ("/admin/%2E%2e/users", 200, "users"),
    ] {
        let response = raw_request(port, "GET", path, "").await;
        assert_eq!((status_of(&response), body_of(&response)), (status, body), "{path}");
    }
}
