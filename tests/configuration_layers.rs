//! Environment variables, TOML files, startup arguments and code, each over the one before.
//! Changes process environment variables, so it runs as its own test binary with a single test.
use asp_dot_rust::{
    ApplicationBuilder,
    configuration::{HyperConfig, StartupArgsConfiguration},
    dependency_injection::{DependencyInjectableService, Serv},
    logging::{LOGGER, LogCommand},
    macros::DependencyInjectableService,
    services::configuration::ConfigurationService,
};
use serde::Deserialize;
use std::{collections::HashMap, path::Path, time::Duration};

/// Gets the service like a constructor.
#[derive(DependencyInjectableService)]
struct Probe {
    configuration: Serv<ConfigurationService>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
struct Mail {
    host: String,
    port: u16,
    password: String,
    #[serde(default)]
    retries: u32,
    #[serde(default)]
    smtp: Smtp,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Smtp {
    tls: bool,
    timeout: Option<f64>,
    recipients: Vec<String>,
    mode: Mode,
    weights: [u8; 2],
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Mode {
    #[default]
    Queue,
    Direct,
    Relay {
        host: String,
    },
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
struct Cache {
    max_size: usize,
    #[serde(flatten)]
    extra: HashMap<String, toml::Value>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Strict {
    #[allow(dead_code)]
    port: u16,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
struct Workers(u32);

const VARIABLES: &[(&str, &str)] = &[
    ("ASP_DOT_RUST_MAIL__HOST", "lowest"),
    ("ASP_RS_MAIL__HOST", "variable"),
    ("ASP_RS_MAIL__PORT", "1"),
    // A string stays as it is, even when it looks like a number.
    ("ASP_DOT_RUST_MAIL__PASSWORD", "ignored"),
    ("ASP_RS_MAIL__PASSWORD", " 0123 "),
    ("ASP_RS_MAIL__RETRIES", "1"),
    ("ASP_RS_MAIL__SMTP__TLS", "True"),
    ("ASP_RS_MAIL__SMTP__TIMEOUT", "2.5"),
    ("ASP_RS_MAIL__SMTP__RECIPIENTS", "a@example.com; b@example.com"),
    ("ASP_RS_MAIL__SMTP__WEIGHTS", "1,2"),
    ("ASP_RS_CACHE__maxSize", "10"),
    ("ASP_RS_CACHE__NAME", "main"),
    ("ASP_RS_CACHE__LEVEL", "3"),
    ("ASP_RS_WORKERS", "8"),
    ("ASP_RS_STRICT__PORT", "hunter2"),
    ("ASP_RS_HYPER_SERVER__MAX_HTTP2_REQUESTS_PER_SOCKET", "7"),
    // Not a level of its own
    ("ASP_RS_MAIL_HOST", "other"),
    ("MAIL__HOST", "without prefix"),
];

fn builder(file: &Path, args: &[&str]) -> ApplicationBuilder {
    let mut builder = ApplicationBuilder::new("ConfigurationLayers");
    let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
    builder.configuration.update::<StartupArgsConfiguration>(move |cli| _ = cli.parse(args.clone()));
    builder
        .configuration
        .add_toml_file(file, true)
        .configure::<Mail>("mail")
        .configure::<Smtp>("mail.smtp")
        .configure::<Cache>("cache")
        .configure::<Workers>("workers");
    builder
}

fn mail(configuration: &ConfigurationService) -> Mail {
    (**configuration.get::<Mail>().capture().unwrap()).clone()
}

#[tokio::test]
async fn each_source_replaces_the_one_before() {
    // SAFETY: this binary has one test, and no other thread runs yet.
    unsafe {
        for (name, value) in VARIABLES {
            std::env::set_var(name, value);
        }
    }
    let smtp = Smtp {
        tls: true,
        timeout: Some(2.5),
        recipients: vec!["a@example.com".into(), "b@example.com".into()],
        mode: Mode::Queue,
        weights: [1, 2],
    };

    // Only variables
    let missing = std::env::temp_dir().join(format!("asp-layers-{}.toml", uuid::Uuid::now_v7()));
    let configuration = builder(&missing, &[]).configuration.build();
    let variables = Mail { host: "variable".into(), port: 1, password: " 0123 ".into(), retries: 1, smtp: smtp.clone() };
    assert_eq!(mail(&configuration), variables);
    assert_eq!(**configuration.get::<Smtp>().capture().unwrap(), smtp);
    assert_eq!(**configuration.get::<Workers>().capture().unwrap(), Workers(8));
    assert_eq!(configuration.get::<HyperConfig>().capture().unwrap().max_http2_requests_per_socket, 7);
    assert_eq!(configuration.get::<HyperConfig>().capture().unwrap().header_read_timeout, 10);
    let cache = configuration.get::<Cache>().capture().unwrap();
    assert_eq!(cache.max_size, 10);
    // Without a type, the text decides.
    assert_eq!(cache.extra["name"], toml::Value::from("main"));
    assert_eq!(cache.extra["level"], toml::Value::from(3));

    // A file, arguments and code. The file leaves out the password.
    let file = missing;
    std::fs::write(&file, "[mail]\nhost = \"file\"\nport = 2\n[mail.smtp]\ntimeout = 5.0\nrecipients = []\nmode = { relay = { host = \"file\" } }\n").unwrap();
    let mut layered = builder(&file, &["--mail.port", "3", "--mail.smtp.mode=direct", "--mail.smtp.tls", "--workers", "9"]);
    layered.configuration.update::<Mail>(|mail| mail.retries = 9);
    let configuration = layered.configuration.build();
    let expected = Mail {
        host: "file".into(),
        port: 3,
        retries: 9,
        smtp: Smtp { timeout: Some(5.0), recipients: vec![], mode: Mode::Direct, ..smtp.clone() },
        ..variables.clone()
    };
    assert_eq!(mail(&configuration), expected);
    assert_eq!(**configuration.get::<Workers>().capture().unwrap(), Workers(9));

    // A reload of the file goes through the same layers.
    let mut watched = builder(&file, &["--mail.port", "3"]);
    watched.with_loopback_ip().with_http_port(0);
    let app = watched.build();
    let Probe { configuration } = Probe::inject(&app.service_provider).await;
    assert_eq!(mail(&configuration).smtp.mode, Mode::Relay { host: "file".into() });
    let run = tokio::spawn(app.run());
    tokio::time::sleep(Duration::from_millis(500)).await;
    std::fs::write(&file, "[mail]\nhost = \"changed\"\nport = 4\n").unwrap();
    tokio::time::timeout(Duration::from_secs(15), async {
        while mail(&configuration).host != "changed" {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the file was not reloaded");
    assert_eq!(mail(&configuration), Mail { host: "changed".into(), port: 3, ..variables });
    run.abort();

    // A wrong text is reported without its value.
    let mut logs = LOGGER::spawn_log_receiver();
    let mut wrong = builder(&file, &["--mail.port=many"]);
    wrong.configuration.configure::<Strict>("strict");
    let configuration = wrong.configuration.build();
    assert!(!configuration.get::<Strict>().capture().has_value());
    let mut messages = Vec::new();
    while let Ok(command) = logs.try_recv() {
        if let LogCommand::Log(log) = command {
            messages.push(log.message);
        }
    }
    let has = |parts: &[&str]| messages.iter().any(|message| parts.iter().all(|part| message.contains(part)));
    assert!(has(&["[strict] of environment variables and startup arguments", "strict.port: expected u16"]), "{messages:?}");
    assert!(has(&["[mail] of", "mail.port: expected u16"]), "{messages:?}");
    assert!(!has(&["hunter2"]) && !has(&["many"]), "{messages:?}");
    std::fs::remove_file(&file).unwrap();
}
