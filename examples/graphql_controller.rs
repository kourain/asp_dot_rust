use asp_dot_rust::{ApplicationBuilder, api_controller, macros::inject, prelude::*};
use async_graphql::{Context, EmptyMutation, EmptySubscription, Object, Request, Response, Schema};

struct Query;
struct RequestPath(String);

#[Object]
impl Query {
    async fn path(&self, ctx: &Context<'_>) -> async_graphql::Result<String> {
        Ok(ctx.data::<RequestPath>()?.0.clone())
    }
}

struct GraphqlService {
    schema: Schema<Query, EmptyMutation, EmptySubscription>,
}

#[inject]
impl GraphqlService {
    fn new() -> Self {
        Self {
            schema: Schema::new(Query, EmptyMutation, EmptySubscription),
        }
    }

    async fn execute(&self, request: Request) -> Response {
        self.schema.execute(request).await
    }
}

api_controller!(GraphqlController {
    graphql: Serv<GraphqlService>,
});

#[controller_route]
#[controller_inject]
impl GraphqlController {
    fn new(http_context: HttpContextRef, graphql: Serv<GraphqlService>) -> Self {
        Self { http_context, graphql }
    }

    #[post("/graphql")]
    async fn execute(&self, request: Body<Request>) -> Response {
        let path = RequestPath(self.http_context.request.uri.path().to_owned());
        self.graphql.execute(request.into_inner().data(path)).await
    }
}

#[tokio::main]
async fn main() {
    let mut builder = ApplicationBuilder::new("GraphQL controller");
    builder.service.add_singleton::<GraphqlService>();
    builder.add_controllers();
    builder.build().run().await;
}
