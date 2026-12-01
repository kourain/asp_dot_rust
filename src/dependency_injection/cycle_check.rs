use super::DependencyEdge;
use crate::services::{
    configuration::ConfigurationService,
    service_provider::{ServiceProviderScope, ServiceType},
};

impl ServiceProviderScope {
    /// Checks the declared dependencies of services registered in this provider.
    #[track_caller]
    pub fn check_dependency_cycles(&self) {
        Validator::new(self, None).registered_services();
    }

    pub(crate) fn validate_startup_dependencies(&self, configuration: &ConfigurationService, request_dependencies: impl Iterator<Item = (&'static str, fn() -> Vec<DependencyEdge>)>) {
        let mut validator = Validator::new(self, Some(configuration));
        validator.registered_services();
        for (name, dependencies) in request_dependencies {
            validator.dependencies(name, &dependencies(), false);
        }
    }
}

#[derive(Clone, Copy)]
enum Visit {
    Unvisited,
    Visiting,
    // First edge on a path to a scoped registration, if one exists.
    Done { next_on_scoped_path: Option<usize> },
}

struct Validator<'a> {
    scope: &'a ServiceProviderScope,
    configuration: Option<&'a ConfigurationService>,
    visits: Vec<Visit>,
    path: Vec<&'static str>,
}

impl<'a> Validator<'a> {
    fn new(scope: &'a ServiceProviderScope, configuration: Option<&'a ConfigurationService>) -> Self {
        Self {
            scope,
            configuration,
            visits: vec![Visit::Unvisited; scope.registrations.len()],
            path: Vec::new(),
        }
    }

    fn registered_services(&mut self) {
        for id in 0..self.scope.registrations.len() {
            self.service(id);
        }
        // Check lifetimes after every component has passed cycle detection.
        for (id, registration) in self.scope.registrations.iter().enumerate() {
            if registration.service_type == ServiceType::Singleton
                && let Visit::Done { next_on_scoped_path: Some(mut child) } = self.visits[id]
            {
                let mut path = vec![registration.concrete_name];
                loop {
                    let dependency = &self.scope.registrations[child];
                    path.push(dependency.concrete_name);
                    if dependency.service_type == ServiceType::Scope {
                        break;
                    }
                    let Visit::Done { next_on_scoped_path: Some(next) } = self.visits[child] else { unreachable!() };
                    child = next;
                }
                panic!("Captive dependency: {}", path.join(" -> "));
            }
        }
    }

    /// Returns whether this registration is scoped or reaches a scoped registration.
    fn service(&mut self, id: usize) -> bool {
        let registration = &self.scope.registrations[id];
        let scoped = registration.service_type == ServiceType::Scope;
        match self.visits[id] {
            Visit::Done { next_on_scoped_path } => return scoped || next_on_scoped_path.is_some(),
            Visit::Visiting => panic!("Found circular dependency: {} -> {}", self.path.join(" -> "), registration.concrete_name),
            Visit::Unvisited => {}
        }
        self.visits[id] = Visit::Visiting;
        let next_on_scoped_path = if registration.instance.initialized() && !scoped {
            None
        } else {
            self.dependencies(registration.concrete_name, &(registration.dependencies)().constructor, true)
        };
        self.visits[id] = Visit::Done { next_on_scoped_path };
        scoped || next_on_scoped_path.is_some()
    }

    fn dependencies(&mut self, name: &'static str, dependencies: &[DependencyEdge], follow_services: bool) -> Option<usize> {
        let mut next_on_scoped_path = None;
        self.path.push(name);
        for dependency in dependencies {
            match *dependency {
                DependencyEdge::Service {
                    type_id: id,
                    name,
                    forgot_register_message,
                } => match self.scope.registration_id(&id) {
                    Some(registration) if follow_services && self.service(registration) => {
                        next_on_scoped_path.get_or_insert(registration);
                    }
                    Some(_) => {}
                    None => panic!(
                        "Invalid dependency graph: {} -> service {name} is not registered. {}",
                        self.path.join(" -> "),
                        forgot_register_message()
                    ),
                },
                DependencyEdge::Trait { trait_id, name, key, all } => {
                    if all && !follow_services {
                        continue;
                    }
                    let ids = self.scope.select_bindings(&trait_id, key);
                    if all {
                        for &id in ids {
                            if self.service(id) {
                                next_on_scoped_path.get_or_insert(id);
                            }
                        }
                    } else if let Some(&id) = ids.last() {
                        if follow_services && self.service(id) {
                            next_on_scoped_path.get_or_insert(id);
                        }
                    } else {
                        let key = key.map(|key| format!(" with key \"{key}\"")).unwrap_or_default();
                        panic!("Invalid dependency graph: {} -> trait {name}{key} is not bound", self.path.join(" -> "));
                    }
                }
                DependencyEdge::Configuration { name, problem, .. } => {
                    if let Some(configuration) = self.configuration
                        && let Some(reason) = problem(configuration)
                    {
                        panic!("Invalid dependency graph: {} -> configuration {} {reason}", self.path.join(" -> "), name);
                    }
                }
            }
        }
        self.path.pop();
        next_on_scoped_path
    }
}
