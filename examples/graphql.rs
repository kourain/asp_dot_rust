use asp_dot_rust::{
    ApplicationBuilder,
    third_party::async_graphql::{EmptyMutation, EmptySubscription, Object, Schema},
};

struct Query;

#[Object]
impl Query {
    async fn hello(&self, name: String) -> String {
        format!("Hello, {name}!")
    }
}

#[tokio::main]
async fn main() {
    let mut app = ApplicationBuilder::new("GraphQL").build();
    app.map_graphql("/graphql", Schema::new(Query, EmptyMutation, EmptySubscription));
    app.run().await;
}
