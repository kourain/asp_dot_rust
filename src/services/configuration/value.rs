//! Deserializes one configuration entry from the merged layers: environment variables, a TOML file, startup arguments.

use crate::utils::split_list;
use serde::de::{self, DeserializeOwned, DeserializeSeed, Deserializer, Expected, IntoDeserializer, MapAccess, SeqAccess, Unexpected, Visitor, value::MapAccessDeserializer};
use std::{collections::BTreeMap, fmt};

/// Separates the levels of a key, as in the TOML header `[mail.smtp]`.
pub(super) const KEY_SEPARATOR: char = '.';

pub(super) enum Value {
    Table(BTreeMap<String, Value>),
    Array(Vec<Value>),
    Scalar(toml::Value),
    /// The text of an environment variable or a startup argument. The configuration type tells what it means.
    Text(String),
}

impl From<toml::Value> for Value {
    fn from(value: toml::Value) -> Self {
        match value {
            toml::Value::Table(table) => Self::Table(table.into_iter().map(|(key, value)| (key, value.into())).collect()),
            toml::Value::Array(values) => Self::Array(values.into_iter().map(Into::into).collect()),
            scalar => Self::Scalar(scalar),
        }
    }
}

impl Value {
    /// The value with its text at the key `path`.
    pub(super) fn text_at(path: impl DoubleEndedIterator<Item = String>, text: String) -> Self {
        path.rev().fold(Self::Text(text), |value, key| Self::Table(BTreeMap::from([(key, value)])))
    }

    /// Merges tables key by key. Any other value of `upper` replaces the one below it.
    pub(super) fn merge(self, upper: Self) -> Self {
        match (self, upper) {
            (Self::Table(mut table), Self::Table(upper)) => {
                for (key, value) in upper {
                    let value = match table.remove(&key) {
                        Some(lower) => lower.merge(value),
                        None => value,
                    };
                    table.insert(key, value);
                }
                Self::Table(table)
            }
            (_, upper) => upper,
        }
    }

    pub(super) fn read<T: DeserializeOwned>(self) -> Result<T, ValueError> {
        T::deserialize(self)
    }
}

/// Why a value does not fit its type. It never contains the value, which can be a secret.
#[derive(Debug)]
pub(super) struct ValueError {
    /// The keys from the inner to the outer one.
    path: Vec<String>,
    reason: String,
}

impl ValueError {
    fn new(reason: impl Into<String>) -> Self {
        Self { path: Vec::new(), reason: reason.into() }
    }

    fn one_of(names: &[&str]) -> Self {
        let mut names = names.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>();
        let last = names.pop().unwrap_or_else(|| "nothing".to_owned());
        Self::new(if names.is_empty() { format!("expected {last}") } else { format!("expected {} or {last}", names.join(", ")) })
    }

    fn inside(mut self, key: String) -> Self {
        self.path.push(key);
        self
    }

    /// For example `mail.smtp.port: expected u16`.
    pub(super) fn describe(&self, section: &str) -> String {
        let keys = self.path.iter().rev().map(|key| format!("{KEY_SEPARATOR}{key}")).collect::<String>();
        format!("{section}{keys}: {}", self.reason)
    }
}

impl fmt::Display for ValueError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.reason)
    }
}

impl std::error::Error for ValueError {}

impl de::Error for ValueError {
    /// The text of a custom deserializer can contain the value.
    fn custom<T: fmt::Display>(_: T) -> Self {
        Self::new("invalid value")
    }

    fn invalid_type(_: Unexpected<'_>, expected: &dyn Expected) -> Self {
        Self::new(format!("expected {expected}"))
    }

    fn invalid_value(_: Unexpected<'_>, expected: &dyn Expected) -> Self {
        Self::new(format!("expected {expected}"))
    }

    fn invalid_length(_: usize, expected: &dyn Expected) -> Self {
        Self::new(format!("expected {expected}"))
    }

    fn unknown_variant(_: &str, expected: &'static [&'static str]) -> Self {
        Self::one_of(expected)
    }

    fn unknown_field(_: &str, expected: &'static [&'static str]) -> Self {
        Self::one_of(expected)
    }

    fn missing_field(field: &'static str) -> Self {
        Self::new(format!("missing field `{field}`"))
    }

    fn duplicate_field(field: &'static str) -> Self {
        Self::new(format!("duplicate field `{field}`"))
    }
}

struct Table {
    entries: std::collections::btree_map::IntoIter<String, Value>,
    current: Option<(String, Value)>,
}

impl<'de> MapAccess<'de> for Table {
    type Error = ValueError;

    fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, seed: K) -> Result<Option<K::Value>, ValueError> {
        self.current = self.entries.next();
        match &self.current {
            Some((key, _)) => seed.deserialize(Value::Scalar(key.clone().into())).map(Some),
            None => Ok(None),
        }
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, ValueError> {
        let (key, value) = self.current.take().ok_or_else(|| ValueError::new("a key without a value"))?;
        seed.deserialize(value).map_err(|error| error.inside(key))
    }
}

struct Array {
    values: std::iter::Enumerate<std::vec::IntoIter<Value>>,
}

impl<'de> SeqAccess<'de> for Array {
    type Error = ValueError;

    fn next_element_seed<T: DeserializeSeed<'de>>(&mut self, seed: T) -> Result<Option<T::Value>, ValueError> {
        let Some((index, value)) = self.values.next() else { return Ok(None) };
        seed.deserialize(value).map(Some).map_err(|error| error.inside(index.to_string()))
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.values.len())
    }
}

fn visit_table<'de, V: Visitor<'de>>(table: BTreeMap<String, Value>, visitor: V) -> Result<V::Value, ValueError> {
    visitor.visit_map(Table { entries: table.into_iter(), current: None })
}

fn visit_array<'de, V: Visitor<'de>>(values: Vec<Value>, visitor: V) -> Result<V::Value, ValueError> {
    visitor.visit_seq(Array { values: values.into_iter().enumerate() })
}

macro_rules! parse_text {
    ($($method:ident => $visit:ident($ty:ty)),+ $(,)?) => { $(
        fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ValueError> {
            match self {
                Value::Text(text) => match text.trim().parse::<$ty>() {
                    Ok(value) => visitor.$visit(value),
                    Err(_) => Err(ValueError::new(concat!("expected ", stringify!($ty)))),
                },
                value => value.deserialize_any(visitor),
            }
        }
    )+ };
}

impl<'de> Deserializer<'de> for Value {
    type Error = ValueError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ValueError> {
        match self {
            Self::Table(table) => visit_table(table, visitor),
            Self::Array(values) => visit_array(values, visitor),
            Self::Scalar(toml::Value::String(text)) => visitor.visit_string(text),
            Self::Scalar(toml::Value::Integer(number)) => visitor.visit_i64(number),
            Self::Scalar(toml::Value::Float(number)) => visitor.visit_f64(number),
            Self::Scalar(toml::Value::Boolean(value)) => visitor.visit_bool(value),
            Self::Scalar(other) => other.deserialize_any(visitor).map_err(de::Error::custom),
            // The type gives no hint, so read the text as TOML would, and anything else as a string.
            Self::Text(text) => match text.trim() {
                "true" => visitor.visit_bool(true),
                "false" => visitor.visit_bool(false),
                number if number.ends_with(|end: char| end.is_ascii_digit()) => match (number.parse(), number.parse()) {
                    (Ok(integer), _) => visitor.visit_i64(integer),
                    (_, Ok(float)) => visitor.visit_f64(float),
                    _ => visitor.visit_string(text),
                },
                _ => visitor.visit_string(text),
            },
        }
    }

    parse_text! {
        deserialize_i8 => visit_i8(i8),
        deserialize_i16 => visit_i16(i16),
        deserialize_i32 => visit_i32(i32),
        deserialize_i64 => visit_i64(i64),
        deserialize_i128 => visit_i128(i128),
        deserialize_u8 => visit_u8(u8),
        deserialize_u16 => visit_u16(u16),
        deserialize_u32 => visit_u32(u32),
        deserialize_u64 => visit_u64(u64),
        deserialize_u128 => visit_u128(u128),
        deserialize_f32 => visit_f32(f32),
        deserialize_f64 => visit_f64(f64),
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ValueError> {
        match self {
            Self::Text(text) => match text.trim().to_ascii_lowercase().parse() {
                Ok(value) => visitor.visit_bool(value),
                Err(_) => Err(ValueError::new("expected true or false")),
            },
            value => value.deserialize_any(visitor),
        }
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ValueError> {
        match self {
            Self::Text(text) => visitor.visit_string(text),
            value => value.deserialize_any(visitor),
        }
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ValueError> {
        self.deserialize_string(visitor)
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ValueError> {
        self.deserialize_string(visitor)
    }

    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ValueError> {
        self.deserialize_string(visitor)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ValueError> {
        visitor.visit_some(self)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(self, _: &'static str, visitor: V) -> Result<V::Value, ValueError> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ValueError> {
        match self {
            Self::Text(text) => visit_array(split_list(&text).map(|item| Self::Text(item.to_owned())).collect(), visitor),
            value => value.deserialize_any(visitor),
        }
    }

    fn deserialize_tuple<V: Visitor<'de>>(self, _: usize, visitor: V) -> Result<V::Value, ValueError> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(self, _: &'static str, _: usize, visitor: V) -> Result<V::Value, ValueError> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_struct<V: Visitor<'de>>(self, name: &'static str, fields: &'static [&'static str], visitor: V) -> Result<V::Value, ValueError> {
        match self {
            // TOML dates have their own protocol.
            Self::Scalar(date @ toml::Value::Datetime(_)) => date.deserialize_struct(name, fields, visitor).map_err(de::Error::custom),
            value => value.deserialize_any(visitor),
        }
    }

    fn deserialize_enum<V: Visitor<'de>>(self, _: &'static str, _: &'static [&'static str], visitor: V) -> Result<V::Value, ValueError> {
        match self {
            Self::Text(variant) | Self::Scalar(toml::Value::String(variant)) => visitor.visit_enum(variant.into_deserializer()),
            Self::Table(table) => visitor.visit_enum(MapAccessDeserializer::new(Table { entries: table.into_iter(), current: None })),
            value => value.deserialize_any(visitor),
        }
    }

    serde::forward_to_deserialize_any! { bytes byte_buf unit unit_struct map ignored_any }
}
