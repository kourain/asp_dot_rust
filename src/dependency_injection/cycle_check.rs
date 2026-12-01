use std::{
    any::TypeId,
    collections::{HashMap, HashSet},
};

use super::{Dependency, ServiceDependencies};
use crate::services::{
    configuration::ConfigurationService,
    service_provider::{ServiceProviderScope, ServiceType},
};

impl ServiceProviderScope {
    /// Checks the declared dependencies of services registered in this provider.
    #[track_caller]
    pub fn check_dependency_cycles(&self) {
        let graph = DependencyGraph::new(self);
        Validator::new(&graph, self, None).registered_services();
    }

    pub(crate) fn validate_startup_dependencies(&self, configuration: &ConfigurationService, request_dependencies: impl Iterator<Item = (&'static str, fn() -> Vec<Dependency>)>) {
        let graph = DependencyGraph::new(self);
        let mut validator = Validator::new(&graph, self, Some(configuration));
        validator.registered_services();
        for (name, dependencies) in request_dependencies {
            validator.dependencies(name, &dependencies(), false);
        }
    }
}

struct DependencyNode {
    name: &'static str,
    dependencies: Vec<Dependency>,
}

/// Only service registrations in this provider participate in cycle validation.
struct DependencyGraph {
    nodes: HashMap<TypeId, DependencyNode>,
}

impl DependencyGraph {
    fn new(scope: &ServiceProviderScope) -> Self {
        let mut graph = Self { nodes: HashMap::new() };
        let implementations: HashSet<_> = scope.registrations.iter().map(|registration| registration.concrete_id).collect();
        for entry in inventory::iter::<ServiceDependencies> {
            let owner = (entry.owner)();
            if implementations.contains(&owner) {
                graph.nodes.insert(
                    owner,
                    DependencyNode {
                        name: (entry.owner_name)(),
                        dependencies: (entry.dependencies)(),
                    },
                );
            }
        }
        graph
    }
}

struct Validator<'a> {
    graph: &'a DependencyGraph,
    scope: &'a ServiceProviderScope,
    configuration: Option<&'a ConfigurationService>,
    visited: HashSet<usize>,
    visiting: HashSet<usize>,
    path: Vec<&'static str>,
}

impl<'a> Validator<'a> {
    fn new(graph: &'a DependencyGraph, scope: &'a ServiceProviderScope, configuration: Option<&'a ConfigurationService>) -> Self {
        Self {
            graph,
            scope,
            configuration,
            visited: HashSet::new(),
            visiting: HashSet::new(),
            path: Vec::new(),
        }
    }

    fn registered_services(&mut self) {
        for id in 0..self.scope.registrations.len() {
            self.service(id);
        }
    }

    fn service(&mut self, id: usize) {
        let registration = &self.scope.registrations[id];
        let owner = registration.concrete_id;
        if self.visited.contains(&id) || (registration.instance.initialized() && registration.service_type != ServiceType::Scope) {
            return;
        }
        let Some(node) = self.graph.nodes.get(&owner) else {
            return;
        };
        if !self.visiting.insert(id) {
            panic!("Found circular dependency: {} -> {}", self.path.join(" -> "), node.name);
        }
        self.dependencies(node.name, &node.dependencies, true);
        self.visiting.remove(&id);
        self.visited.insert(id);
    }

    fn dependencies(&mut self, name: &'static str, dependencies: &[Dependency], follow_services: bool) {
        self.path.push(name);
        for dependency in dependencies {
            match *dependency {
                Dependency::Service(id, name, forgot_register_message) => match self.scope.registration_id(&id) {
                    Some(registration) if follow_services => self.service(registration),
                    Some(_) => {}
                    None => panic!("Invalid dependency graph: {} -> service {name} is not registered. {}", self.path.join(" -> "), forgot_register_message()),
                },
                Dependency::Trait { trait_id, name, key, all } => {
                    if all && !follow_services {
                        continue;
                    }
                    let ids = self.scope.select_bindings(&trait_id, key);
                    if all {
                        for &id in ids {
                            self.service(id);
                        }
                    } else if let Some(&id) = ids.last() {
                        if follow_services {
                            self.service(id);
                        }
                    } else {
                        let key = key.map(|key| format!(" with key \"{key}\"")).unwrap_or_default();
                        panic!("Invalid dependency graph: {} -> trait {name}{key} is not bound", self.path.join(" -> "));
                    }
                }
                Dependency::Configuration { name, problem } => {
                    if let Some(configuration) = self.configuration
                        && let Some(reason) = problem(configuration)
                    {
                        panic!("Invalid dependency graph: {} -> configuration {name} {reason}", self.path.join(" -> "));
                    }
                }
            }
        }
        self.path.pop();
    }
}
