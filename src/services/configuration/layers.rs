use super::value::{KEY_SEPARATOR, Value};
use crate::{configuration::StartupArgsConfiguration, logging::LOGGER};
use std::env;

/// Separates the levels of a key in the name of an environment variable, as in ASP.NET Core.
const VARIABLE_SEPARATOR: &str = "__";

/// The layers around the TOML files. A file replaces what an environment variable sets, and a startup argument
/// replaces both. They are read once, so a reload of a file meets the same values.
#[derive(Default)]
pub(super) struct Layers {
    /// The keys of the variables without their prefix, and the texts.
    variables: Vec<(Vec<String>, String)>,
    arguments: Vec<(Vec<String>, String)>,
}

impl Layers {
    pub(super) fn new(arguments: Option<&StartupArgsConfiguration>) -> Self {
        let mut variables = Vec::new();
        for prefix in ["ASP_DOT_RUST_", "ASP_RS_"] {
            let mut found: Vec<_> = env::vars_os().filter_map(|(name, text)| Some((strip_prefix(name.to_str()?, prefix)?.to_owned(), text))).collect();
            found.sort();
            for (name, text) in found {
                match text.into_string() {
                    Ok(text) => variables.push((name.split(VARIABLE_SEPARATOR).map(str::to_owned).collect(), text)),
                    Err(_) => LOGGER::warn(format!("Ignoring {prefix}{name}: it is not valid Unicode")),
                }
            }
        }
        let mut arguments: Vec<_> = arguments.into_iter().flat_map(StartupArgsConfiguration::iter).collect();
        arguments.sort();
        let arguments = arguments.into_iter().map(|(name, text)| (name.split(KEY_SEPARATOR).map(str::to_owned).collect(), text.to_owned())).collect();
        Self { variables, arguments }
    }

    /// The value of the entry `key`. `None` when no layer has one.
    pub(super) fn merge(&self, key: &str, file: Option<Value>) -> Option<Value> {
        // Variables are usually written in upper case, but the keys of a configuration in lower case.
        let field = |segment: &String| match segment.chars().any(|letter| letter.is_ascii_lowercase()) {
            true => segment.clone(),
            false => segment.to_ascii_lowercase(),
        };
        let below = section(&self.variables, key, str::eq_ignore_ascii_case, field);
        let above = section(&self.arguments, key, |a, b| a == b, String::clone);
        below.chain(file).chain(above).reduce(Value::merge)
    }

    pub(super) fn contains(&self, key: &str) -> bool {
        self.merge(key, None).is_some()
    }
}

fn strip_prefix<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
    // Windows ignores the case of variable names.
    let (start, rest) = name.split_at_checked(prefix.len())?;
    (start == prefix || cfg!(windows) && start.eq_ignore_ascii_case(prefix)).then_some(rest)
}

/// The values of `layer` at or below the entry `key`.
fn section<'a>(layer: &'a [(Vec<String>, String)], key: &str, is_same: fn(&str, &str) -> bool, field: impl Fn(&String) -> String + Copy + 'a) -> impl Iterator<Item = Value> + 'a {
    let key: Vec<String> = key.split(KEY_SEPARATOR).map(str::to_owned).collect();
    layer.iter().filter_map(move |(path, text)| {
        let (start, rest) = path.split_at_checked(key.len())?;
        let is_below = start.iter().zip(&key).all(|(a, b)| is_same(a, b)) && rest.iter().all(|segment| !segment.is_empty());
        is_below.then(|| Value::text_at(rest.iter().map(field), text.clone()))
    })
}
