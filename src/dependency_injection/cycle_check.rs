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

    pub(crate) fn validate_registered_services(&self, configuration: &ConfigurationService) {
        Validator::new(self, Some(configuration)).registered_services();
    }

    /// Panics if the singleton at `id` reaches a scoped service through its constructor graph.
    /// Runs before the singleton is first created while scope validation is enabled.
    #[track_caller]
    pub(crate) fn check_singleton_lifetime(&self, id: usize) {
        let mut validator = Validator::new(self, None);
        validator.validate_and_check_for_scoped_service(id);
        if let Visit::Done { next_on_scoped_path: Some(child) } = validator.visits[id] {
            validator.captive_dependency(self.registrations[id].concrete_name, child);
        }
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub(crate) fn validate_startup_dependencies(
        &self,
        configuration: &ConfigurationService,
        controllers: impl Iterator<Item = (&'static str, fn() -> Vec<DependencyEdge>)>,
        middleware: impl Iterator<Item = (&'static str, super::Dependency)>,
    ) {
        let mut validator = Validator::new(self, Some(configuration));
        // Recheck registrations and cycles for late additions. Singleton lifetimes were checked at build.
        validator.visit_registered_services();

        // Controllers resolve dependencies per request, so scoped services are valid here.
        // Only the controller's direct requirements still need checking.
        for (name, dependencies) in controllers {
            validator.dependencies(name, &dependencies(), false);
        }
        for (name, dependencies) in middleware {
            // Call arguments are resolved per request, just like controller dependencies.
            validator.dependencies(name, &dependencies.inject_call, false);

            // The pipeline reuses this middleware across requests. A constructor dependency
            // that holds a scoped service, even indirectly, would outlive its request scope.
            if let Some(child) = validator.dependencies(name, &dependencies.constructor, true)
                && self.scope_validation_enabled()
            {
                validator.captive_dependency(name, child);
            }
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

    fn visit_registered_services(&mut self) {
        for id in 0..self.scope.registrations.len() {
            self.validate_and_check_for_scoped_service(id);
        }
    }

    fn registered_services(&mut self) {
        self.visit_registered_services();
        // Check lifetimes after every component has passed cycle detection.
        if !self.scope.scope_validation_enabled() {
            return;
        }
        for (id, registration) in self.scope.registrations.iter().enumerate() {
            if registration.service_type == ServiceType::Singleton
                && let Visit::Done { next_on_scoped_path: Some(child) } = self.visits[id]
            {
                self.captive_dependency(registration.concrete_name, child);
            }
        }
    }

    fn captive_dependency(&self, owner: &'static str, mut child: usize) -> ! {
        let mut path = vec![owner];
        loop {
            let dependency = &self.scope.registrations[child];
            path.push(dependency.concrete_name);
            if dependency.service_type == ServiceType::Scoped {
                break;
            }
            let Visit::Done { next_on_scoped_path: Some(next) } = self.visits[child] else { unreachable!() };
            child = next;
        }
        panic!("Captive dependency: {}", path.join(" -> "));
    }

    /// Validates the constructor graph and returns true if it contains a scoped service,
    /// including the registration itself.
    fn validate_and_check_for_scoped_service(&mut self, id: usize) -> bool {
        let registration = &self.scope.registrations[id];
        let scoped = registration.service_type == ServiceType::Scoped;
        match self.visits[id] {
            Visit::Done { next_on_scoped_path } => return scoped || next_on_scoped_path.is_some(),
            Visit::Visiting => panic!("Found circular dependency: {} -> {}", self.path.join(" -> "), registration.concrete_name),
            Visit::Unvisited => {}
        }
        self.visits[id] = Visit::Visiting;
        let next_on_scoped_path = self.dependencies(registration.concrete_name, &(registration.dependencies)().constructor, true);
        self.visits[id] = Visit::Done { next_on_scoped_path };
        scoped || next_on_scoped_path.is_some()
    }

    /// Checks the owner's declared requirements. With `follow_services` enabled, also returns
    /// the first direct dependency that is scoped or has a scoped service in its constructor chain.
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
                    Some(registration) if follow_services && self.validate_and_check_for_scoped_service(registration) => {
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
                            if self.validate_and_check_for_scoped_service(id) {
                                next_on_scoped_path.get_or_insert(id);
                            }
                        }
                    } else if let Some(&id) = ids.last() {
                        if follow_services && self.validate_and_check_for_scoped_service(id) {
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
