use std::{env, str::FromStr};

/// Reads process variables on demand using the platform's key lookup rules.
#[derive(Clone, Copy, Default)]
pub struct EnvironmentVariables;

impl EnvironmentVariables {
    pub fn get(&self, key: &str) -> Result<String, env::VarError> {
        env::var(key)
    }

    pub fn get_parsed<T: FromStr>(&self, key: &str) -> Option<T> {
        self.get(key).ok()?.parse().ok()
    }
}

/// Runtime mode selected at startup by ASP_DOT_RUST_ENVIRONMENT.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Environment {
    #[default]
    Production,
    Stagging,
    Development,
}

impl FromStr for Environment {
    type Err = &'static str;

    ///```no_run
    /// assert_eq!(Environment::default(), Environment::Production);
    /// for (name, mode) in [
    ///     ("production", Environment::Production),
    ///     (" Staging ", Environment::Stagging),
    ///     ("STAGGING", Environment::Stagging),
    ///     ("Development", Environment::Development),
    /// ] {
    ///     assert_eq!(name.parse(), Ok(mode));
    /// }
    /// assert!("unknown".parse::<Environment>().is_err());
    ///```
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "production" => Ok(Self::Production),
            "stagging" | "staging" => Ok(Self::Stagging),
            "development" => Ok(Self::Development),
            _ => Err("expected Production, Stagging (or Staging), or Development"),
        }
    }
}

impl Environment {
    pub(crate) fn from_process() -> Self {
        match EnvironmentVariables.get("ASP_DOT_RUST_ENVIRONMENT") {
            Ok(value) => value.parse().expect("Invalid ASP_DOT_RUST_ENVIRONMENT"),
            Err(env::VarError::NotPresent) => Self::default(),
            Err(env::VarError::NotUnicode(_)) => panic!("ASP_DOT_RUST_ENVIRONMENT must be Unicode"),
        }
    }
}
