use asp_dot_rust::{
    ApplicationBuilder,
    dependency_injection::Serv,
    macros::{DependencyInjectableService, inject},
};
use std::marker::PhantomData;

pub trait Entity: Send + Sync + 'static {
    const TABLE: &'static str;
}

pub struct User;
pub struct Order;

impl Entity for User {
    const TABLE: &'static str = "users";
}

impl Entity for Order {
    const TABLE: &'static str = "orders";
}

#[derive(DependencyInjectableService)]
pub struct Database;

#[derive(DependencyInjectableService)]
pub struct Repository<T: Entity, const PAGE: usize>
where
    T: Clone,
{
    pub database: Serv<Database>,
    #[di(default)]
    entity: PhantomData<T>,
}

impl Clone for User {
    fn clone(&self) -> Self {
        Self
    }
}

impl Clone for Order {
    fn clone(&self) -> Self {
        Self
    }
}

impl<T: Entity + Clone, const PAGE: usize> Repository<T, PAGE> {
    fn query(&self) -> String {
        format!("select * from {} limit {PAGE}", T::TABLE)
    }
}

pub struct Reports {
    users: Serv<Repository<User, 10>>,
    orders: Serv<Repository<Order, 20>>,
}

#[inject]
impl Reports {
    pub fn new(users: Serv<Repository<User, 10>>, orders: Serv<Repository<Order, 20>>) -> Self {
        Self { users, orders }
    }
}

#[tokio::test]
async fn a_generic_service_is_registered_once_per_type() {
    let mut builder = ApplicationBuilder::new("TestGenericService");
    builder.service.add_singleton::<Database>();
    builder.service.add_singleton::<Repository<User, 10>>();
    builder.service.add_singleton::<Repository<Order, 20>>();
    builder.service.add_singleton::<Reports>();
    let app = builder.build();
    let reports = app.service_provider.get_required_service::<Reports>().await;
    assert_eq!(reports.users.query(), "select * from users limit 10");
    assert_eq!(reports.orders.query(), "select * from orders limit 20");
    assert!(std::sync::Arc::ptr_eq(&reports.users.database, &reports.orders.database));
}
