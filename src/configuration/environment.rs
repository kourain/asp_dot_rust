use std::{env, str::FromStr};

/// Runtime mode selected at startup by ASP_DOT_RUST_ENVIRONMENT.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Environment {
    #[default]
    Development,
    Production,
    Staging,
}

impl FromStr for Environment {
    type Err = &'static str;

    /// ```
    /// use asp_dot_rust::configuration::Environment;
    ///
    /// assert_eq!(Environment::default(), Environment::Development);
    /// for (name, mode) in [
    ///     ("production", Environment::Production),
    ///     (" Staging ", Environment::Staging),
    ///     ("STAGING", Environment::Staging),
    ///     ("Development", Environment::Development),
    /// ] {
    ///     assert_eq!(name.parse(), Ok(mode));
    /// }
    /// assert!("unknown".parse::<Environment>().is_err());
    /// ```
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "development" => Ok(Self::Development),
            "production" => Ok(Self::Production),
            "staging" => Ok(Self::Staging),
            _ => Err("expected Development, Staging, or Production"),
        }
    }
}

impl Environment {
    pub(crate) fn from_process() -> Self {
        match env::var("ASP_DOT_RUST_ENVIRONMENT") {
            Ok(value) => value.parse().expect("Invalid ASP_DOT_RUST_ENVIRONMENT"),
            Err(env::VarError::NotPresent) => Self::default(),
            Err(env::VarError::NotUnicode(_)) => panic!("ASP_DOT_RUST_ENVIRONMENT must be Unicode"),
        }
    }
}
