use std::{
    any::{Any, TypeId, type_name},
    cell::RefCell,
    collections::HashMap,
    ops::Deref,
    rc::Rc,
};
use worker::{Error, Result};

type Value = Rc<dyn Any>;
type Factory = Box<dyn Fn(&Scope) -> Result<Value>>;

#[derive(Default)]
pub struct Services {
    factories: HashMap<TypeId, (bool, Factory)>,
    config: HashMap<TypeId, Value>,
}

impl Services {
    pub fn add_scoped<T: 'static>(&mut self, make: impl Fn(&Scope) -> Result<T> + 'static) {
        self.register(true, make);
    }

    pub fn add_transient<T: 'static>(&mut self, make: impl Fn(&Scope) -> Result<T> + 'static) {
        self.register(false, make);
    }

    fn register<T: 'static>(&mut self, scoped: bool, make: impl Fn(&Scope) -> Result<T> + 'static) {
        self.factories.insert(TypeId::of::<T>(), (scoped, Box::new(move |scope| Ok(Rc::new(make(scope)?)))));
    }

    pub fn add_config<T: 'static>(&mut self, value: T) {
        self.config.insert(TypeId::of::<T>(), Rc::new(value));
    }
}

pub struct Scope {
    services: Rc<Services>,
    instances: RefCell<HashMap<TypeId, Value>>,
    constructing: RefCell<Vec<TypeId>>,
}

impl Scope {
    pub(super) fn new(services: Rc<Services>) -> Self {
        Self {
            services,
            instances: Default::default(),
            constructing: Default::default(),
        }
    }

    pub fn resolve<D: Inject>(&self) -> Result<D> {
        D::inject(self)
    }
}

pub trait Inject: Sized {
    fn inject(scope: &Scope) -> Result<Self>;
}

pub struct Serv<T>(pub Rc<T>);
pub struct CfgOption<T>(pub Option<Rc<T>>);
pub struct CfgRequire<T>(pub Rc<T>);

impl<T> Deref for Serv<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
impl<T> Deref for CfgRequire<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: 'static> Inject for Serv<T> {
    fn inject(scope: &Scope) -> Result<Self> {
        let id = TypeId::of::<T>();
        let cached = scope.instances.borrow().get(&id).cloned();
        let value = match cached {
            Some(value) => value,
            None => {
                let (scoped, factory) = scope.services.factories.get(&id).ok_or_else(|| Error::RustError(format!("Missing service {}", type_name::<T>())))?;
                if scope.constructing.borrow().contains(&id) {
                    return Err(Error::RustError(format!("Circular dependency on {}", type_name::<T>())));
                }
                scope.constructing.borrow_mut().push(id);
                let value = factory(scope);
                scope.constructing.borrow_mut().pop();
                let value = value?;
                if *scoped {
                    scope.instances.borrow_mut().insert(id, value.clone());
                }
                value
            }
        };
        Ok(Self(value.downcast().expect("registered service type")))
    }
}

impl<T: 'static> Inject for CfgOption<T> {
    fn inject(scope: &Scope) -> Result<Self> {
        Ok(Self(
            scope.services.config.get(&TypeId::of::<T>()).cloned().map(|v| v.downcast().expect("registered configuration type")),
        ))
    }
}
impl<T: 'static> Inject for CfgRequire<T> {
    fn inject(scope: &Scope) -> Result<Self> {
        scope
            .resolve::<CfgOption<T>>()?
            .0
            .map(Self)
            .ok_or_else(|| Error::RustError(format!("Missing configuration {}", type_name::<T>())))
    }
}
impl Inject for () {
    fn inject(_: &Scope) -> Result<Self> {
        Ok(())
    }
}
impl<A: Inject, B: Inject> Inject for (A, B) {
    fn inject(scope: &Scope) -> Result<Self> {
        Ok((scope.resolve()?, scope.resolve()?))
    }
}
