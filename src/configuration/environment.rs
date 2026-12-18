use crate::utils::split_list;
use std::{env, str::FromStr};

/// Runtime mode selected at startup by `ASP_RS_ENVIRONMENT` or `ASP_DOT_RUST_ENVIRONMENT`.
/// Defaults to `Production`, like ASP.NET Core.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Environment {
    Development,
    #[default]
    Production,
    Staging,
}

impl FromStr for Environment {
    type Err = &'static str;

    /// ```
    /// use asp_dot_rust::configuration::Environment;
    ///
    /// assert_eq!(Environment::default(), Environment::Production);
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
    pub fn is_development(self) -> bool {
        self == Self::Development
    }

    pub fn is_staging(self) -> bool {
        self == Self::Staging
    }

    pub fn is_production(self) -> bool {
        self == Self::Production
    }

    /// `ASP_RS_ENVIRONMENT` wins over `ASP_DOT_RUST_ENVIRONMENT`. Neither set means `Production`.
    pub(crate) fn from_process() -> Self {
        Self::get("ENVIRONMENT").unwrap_or_default()
    }

    /// Reads and parses the `ASP_RS_{suffix}` environment variable, falling back to
    /// `ASP_DOT_RUST_{suffix}`. Surrounding whitespace is trimmed.
    /// Returns `None` when neither variable is set.
    ///
    /// ```
    /// use asp_dot_rust::configuration::Environment;
    ///
    /// // Reads ASP_RS_WORKER_COUNT, then ASP_DOT_RUST_WORKER_COUNT.
    /// let workers: usize = Environment::get("WORKER_COUNT").unwrap_or(4);
    /// # let _ = workers;
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if the selected variable is not valid Unicode or does not parse as `T`.
    #[track_caller]
    pub fn get<T: FromStr>(suffix: &str) -> Option<T>
    where
        T::Err: std::fmt::Display,
    {
        ["ASP_RS_", "ASP_DOT_RUST_"].into_iter().find_map(|prefix| {
            let name = format!("{prefix}{suffix}");
            match env::var(&name) {
                Ok(value) => Some(value.trim().parse().unwrap_or_else(|e| panic!("Invalid {name} {value:?}: {e}"))),
                Err(env::VarError::NotPresent) => None,
                Err(env::VarError::NotUnicode(_)) => panic!("{name} must be Unicode"),
            }
        })
    }

    /// Like [`Environment::get`], parsing a list separated by `;` or `,`.
    /// Entries are trimmed and empty entries are skipped.
    /// Returns an empty `Vec` when neither variable is set.
    ///
    /// ```
    /// use asp_dot_rust::configuration::Environment;
    ///
    /// // ASP_RS_ALLOWED_HOSTS="example.com; api.example.com"
    /// let hosts: Vec<String> = Environment::gets("ALLOWED_HOSTS");
    /// # let _ = hosts;
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if the selected variable is not valid Unicode, has an entry that
    /// does not parse as `T`, or is set but has no entries.
    #[track_caller]
    pub fn gets<T: FromStr>(suffix: &str) -> Vec<T>
    where
        T::Err: std::fmt::Display,
    {
        for prefix in ["ASP_RS_", "ASP_DOT_RUST_"] {
            let name = format!("{prefix}{suffix}");
            let value = match env::var(&name) {
                Ok(value) => value,
                Err(env::VarError::NotPresent) => continue,
                Err(env::VarError::NotUnicode(_)) => panic!("{name} must be Unicode"),
            };
            let list: Vec<T> = split_list(&value)
                .map(|entry| entry.parse().unwrap_or_else(|e| panic!("Invalid {name} {value:?}: {entry:?}: {e}")))
                .collect();
            assert!(!list.is_empty(), "Invalid {name} {value:?}: expected at least one value");
            return list;
        }
        Vec::new()
    }
}
