use asp_dot_rust::{
    ApplicationBuilder,
    logging::{LOGGER, LogCommand, LogLevel},
};
use serde::Deserialize;

const SECRET: &str = "hunter2, expected in the vault";

#[derive(Clone, Deserialize)]
#[allow(dead_code)]
struct Account {
    password: String,
    #[serde(default)]
    retries: u32,
    #[serde(default)]
    mode: Mode,
    #[serde(default, deserialize_with = "read_code")]
    code: u32,
}

#[derive(Clone, Copy, Default, Deserialize)]
enum Mode {
    #[default]
    Fast,
    Safe,
}

fn read_code<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let text = String::deserialize(deserializer)?;
    text.parse().map_err(|_| serde::de::Error::custom(format!("{text:?} is not a code")))
}

/// Loads `content` and returns the message logged about its file.
fn message_for(content: &str) -> String {
    let name = format!("asp-config-{}.toml", uuid::Uuid::now_v7());
    let path = std::env::temp_dir().join(&name);
    std::fs::write(&path, content).unwrap();
    let mut logs = LOGGER::spawn_log_receiver();
    let mut builder = ApplicationBuilder::new("TestTomlLogMessages");
    builder.configuration.add_toml_file(&path, false).configure::<Account>("account");
    builder.configuration.build();
    std::fs::remove_file(&path).unwrap();
    let mut messages = Vec::new();
    while let Ok(command) = logs.try_recv() {
        if let LogCommand::Log(log) = command {
            messages.push(log.message);
        }
    }
    assert!(!messages.iter().any(|message| message.contains("hunter2")), "a value was logged: {messages:?}");
    messages.into_iter().find(|message| message.contains(&name)).unwrap_or_else(|| panic!("nothing was logged about {content}"))
}

#[tokio::test]
async fn configuration_errors_name_the_place_but_not_the_value() {
    let syntax = message_for(&format!("[account]\npassword = \"{SECRET}\nretries = 3\n"));
    assert!(syntax.contains("line 2"), "{syntax}");

    for (line, key, reason) in [
        (format!("retries = \"{SECRET}\""), "account.retries", "expected u32"),
        (format!("mode = \"{SECRET}\""), "account.mode", "expected `Fast` or `Safe`"),
        (format!("code = \"{SECRET}\""), "account.code", "invalid value"),
    ] {
        let message = message_for(&format!("[account]\npassword = \"{SECRET}\"\n{line}\n"));
        assert!(message.contains(key) && message.contains(reason), "{message}");
    }

    let missing = message_for("[account]\nretries = 3\n");
    assert!(missing.contains("missing field `password`"), "{missing}");
}

#[tokio::test]
async fn only_a_missing_file_that_was_added_is_an_error() {
    let name = format!("asp-config-{}.toml", uuid::Uuid::now_v7());
    let mut logs = LOGGER::spawn_log_receiver();
    let mut builder = ApplicationBuilder::new("TestTomlMissingFiles");
    builder.configuration.add_toml_file(&name, false);
    builder.configuration.build();
    let mut levels = Vec::new();
    while let Ok(command) = logs.try_recv() {
        if let LogCommand::Log(log) = command
            && log.message.contains("does not exist")
            && (log.message.contains(&name) || log.message.contains("appsettings.toml"))
        {
            levels.push((log.message.contains(&name), log.level));
        }
    }
    assert!(levels.contains(&(false, LogLevel::Info)), "{levels:?}");
    assert!(levels.contains(&(true, LogLevel::Error)), "{levels:?}");
    assert!(!levels.contains(&(false, LogLevel::Error)), "{levels:?}");
}
