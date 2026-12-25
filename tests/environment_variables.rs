//! Changes process environment variables, so it runs as its own test binary with a single test.

use asp_dot_rust::{
    ApplicationBuilder,
    configuration::{Environment, StartupArgsConfiguration, WebHostConfig},
    services::configuration::ConfigurationService,
};
use std::{collections::HashSet, net::IpAddr, panic::AssertUnwindSafe};

const SUFFIXES: [&str; 6] = ["ENVIRONMENT", "IP", "HTTP_PORT", "HTTPS_PORT", "TLS_CERT", "TLS_KEY"];

/// Clears every host variable, then sets the given `(name, value)` pairs.
fn set_variables(values: &[(&str, &str)]) {
    // SAFETY: this binary has one test, so no other thread reads the environment concurrently.
    unsafe {
        for suffix in SUFFIXES {
            std::env::remove_var(format!("ASP_RS_{suffix}"));
            std::env::remove_var(format!("ASP_DOT_RUST_{suffix}"));
        }
        for (name, value) in values {
            std::env::set_var(name, value);
        }
    }
}

fn builder(args: &[&str]) -> ApplicationBuilder {
    let mut builder = ApplicationBuilder::new("EnvironmentVariables");
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    builder.configuration.update::<StartupArgsConfiguration>(move |cli| {
        cli.parse(args.clone());
    });
    builder
}

fn environment_with(values: &[(&str, &str)]) -> Environment {
    set_variables(values);
    builder(&[]).environment()
}

async fn web_host(builder: ApplicationBuilder) -> WebHostConfig {
    let app = builder.build();
    let configuration = app.service_provider.get_required_service::<ConfigurationService>().await;
    (**configuration.get::<WebHostConfig>().capture().unwrap()).clone()
}

async fn http_ports(builder: ApplicationBuilder) -> HashSet<u16> {
    web_host(builder).await.http_port
}

async fn ips_with(values: &[(&str, &str)], args: &[&str]) -> HashSet<IpAddr> {
    set_variables(values);
    web_host(builder(args)).await.ip
}

fn ips(list: &[&str]) -> HashSet<IpAddr> {
    list.iter().map(|ip| ip.parse().unwrap()).collect()
}

async fn http_ports_with(values: &[(&str, &str)], args: &[&str]) -> HashSet<u16> {
    set_variables(values);
    http_ports(builder(args)).await
}

fn panic_message(run: impl FnOnce()) -> String {
    let error = std::panic::catch_unwind(AssertUnwindSafe(run)).unwrap_err();
    error.downcast_ref::<String>().cloned().unwrap_or_else(|| error.downcast_ref::<&str>().unwrap().to_string())
}

#[tokio::test]
async fn host_variables_have_the_lowest_priority() {
    // Environment: ASP_DOT_RUST_ < ASP_RS_, defaulting to Production.
    assert_eq!(environment_with(&[]), Environment::Production);
    assert_eq!(environment_with(&[("ASP_DOT_RUST_ENVIRONMENT", "development")]), Environment::Development);
    assert_eq!(environment_with(&[("ASP_RS_ENVIRONMENT", "Staging")]), Environment::Staging);
    assert_eq!(
        environment_with(&[("ASP_RS_ENVIRONMENT", "Staging"), ("ASP_DOT_RUST_ENVIRONMENT", "Development")]),
        Environment::Staging
    );
    let message = panic_message(|| {
        environment_with(&[("ASP_RS_ENVIRONMENT", "Testing")]);
    });
    assert!(message.contains("Invalid ASP_RS_ENVIRONMENT \"Testing\""), "{message}");

    // Public API: Environment::get and Environment::gets.
    set_variables(&[]);
    assert_eq!(Environment::get::<u16>("HTTP_PORT"), None);
    assert!(Environment::gets::<u16>("HTTP_PORT").is_empty());
    set_variables(&[("ASP_DOT_RUST_HTTP_PORT", " 80 "), ("ASP_RS_IP", "::1, 127.0.0.1;")]);
    assert_eq!(Environment::get::<u16>("HTTP_PORT"), Some(80));
    assert_eq!(Environment::gets::<IpAddr>("IP"), vec!["::1".parse::<IpAddr>().unwrap(), "127.0.0.1".parse().unwrap()]);
    assert_eq!(Environment::get::<String>("IP").as_deref(), Some("::1, 127.0.0.1;"));
    set_variables(&[("ASP_RS_HTTP_PORT", "8080"), ("ASP_DOT_RUST_HTTP_PORT", "80")]);
    assert_eq!(Environment::gets::<u16>("HTTP_PORT"), vec![8080]);

    // HTTP port: ASP_DOT_RUST_ < ASP_RS_ < --http-port < with_http_port.
    assert_eq!(http_ports_with(&[("ASP_DOT_RUST_HTTP_PORT", "18001")], &[]).await, HashSet::from([18001]));
    let both = [("ASP_DOT_RUST_HTTP_PORT", "18001"), ("ASP_RS_HTTP_PORT", "18002")];
    assert_eq!(http_ports_with(&both, &[]).await, HashSet::from([18002]));
    assert_eq!(http_ports_with(&both, &["--http-port", "18003"]).await, HashSet::from([18003]));
    set_variables(&both);
    let mut code = builder(&["--http-port", "18003"]);
    code.with_http_port(18004);
    assert_eq!(http_ports(code).await, HashSet::from([18004]));
    set_variables(&[("ASP_RS_HTTP_PORT", "http")]);
    let message = panic_message(|| {
        builder(&[]).build();
    });
    assert!(message.contains("Invalid ASP_RS_HTTP_PORT \"http\""), "{message}");

    // IP: ASP_DOT_RUST_ < ASP_RS_ < --ip < with_ip, defaulting to loopback.
    assert_eq!(ips_with(&[], &[]).await, ips(&["127.0.0.1"]));
    let both = [("ASP_DOT_RUST_IP", "10.0.0.1"), ("ASP_RS_IP", " ::1 ")];
    assert_eq!(ips_with(&both[..1], &[]).await, ips(&["10.0.0.1"]));
    assert_eq!(ips_with(&both, &[]).await, ips(&["::1"]));
    assert_eq!(ips_with(&both, &["--ip", "0.0.0.0"]).await, ips(&["0.0.0.0"]));
    set_variables(&both);
    let mut code = builder(&["--ip", "0.0.0.0"]);
    code.with_ip("192.168.1.1");
    assert_eq!(web_host(code).await.ip, ips(&["192.168.1.1"]));
    set_variables(&[("ASP_RS_IP", "localhost")]);
    let message = panic_message(|| {
        builder(&[]).build();
    });
    assert!(message.contains("Invalid ASP_RS_IP \"localhost\""), "{message}");

    // Lists: `;` or `,` separate entries; spaces and empty entries are ignored.
    assert_eq!(
        http_ports_with(&[("ASP_RS_HTTP_PORT", "18005; 18006,18007;")], &[]).await,
        HashSet::from([18005, 18006, 18007])
    );
    assert_eq!(http_ports_with(&[("ASP_RS_HTTP_PORT", "18005")], &["--http-port", "18008,18009"]).await, HashSet::from([18008, 18009]));
    // An invalid flag list is ignored as a whole, so the variable applies.
    assert_eq!(http_ports_with(&[("ASP_RS_HTTP_PORT", "18005")], &["--http-port", "18008,x"]).await, HashSet::from([18005]));
    assert_eq!(ips_with(&[("ASP_RS_IP", "0.0.0.0;::")], &[]).await, ips(&["0.0.0.0", "::"]));
    assert_eq!(ips_with(&[("ASP_RS_IP", "::1")], &["--ip", "127.0.0.1, ::1"]).await, ips(&["127.0.0.1", "::1"]));
    for (name, value, expected) in [
        ("ASP_RS_HTTP_PORT", "18005;x", "Invalid ASP_RS_HTTP_PORT \"18005;x\": \"x\""),
        ("ASP_DOT_RUST_IP", "127.0.0.1,localhost", "Invalid ASP_DOT_RUST_IP \"127.0.0.1,localhost\": \"localhost\""),
        ("ASP_RS_HTTP_PORT", " ; ", "Invalid ASP_RS_HTTP_PORT \" ; \": expected at least one value"),
    ] {
        set_variables(&[(name, value)]);
        let message = panic_message(|| {
            builder(&[]).build();
        });
        assert!(message.contains(expected), "{message}");
    }
    let message = panic_message(|| {
        set_variables(&[]);
        builder(&["--ip", "127.0.0.1;nope"]).build();
    });
    assert!(message.contains("Invalid --ip \"127.0.0.1;nope\": \"nope\""), "{message}");

    #[cfg(feature = "https")]
    {
        // HTTPS: each value comes from the flag if given, otherwise from ASP_RS_, then ASP_DOT_RUST_.
        let https = [
            ("ASP_DOT_RUST_HTTPS_PORT", "18011"),
            ("ASP_DOT_RUST_TLS_CERT", "long_cert.pem"),
            ("ASP_RS_TLS_CERT", "short_cert.pem"),
            ("ASP_DOT_RUST_TLS_KEY", "long_key.pem"),
        ];
        set_variables(&https);
        let message = panic_message(|| {
            builder(&[]).build();
        });
        assert!(message.contains("short_cert.pem"), "{message}");

        set_variables(&https);
        let message = panic_message(|| {
            builder(&["--tls-cert", "cli_cert.pem"]).build();
        });
        assert!(message.contains("cli_cert.pem"), "{message}");

        // The env HTTPS port conflicts with the CLI HTTP port, proving it was applied.
        set_variables(&https);
        let message = panic_message(|| {
            builder(&["--http-port", "18011"]).build();
        });
        assert!(message.contains("Port 18011 is already in use by HTTP"), "{message}");

        // A code HTTPS port ignores every HTTPS variable.
        set_variables(&[("ASP_RS_HTTPS_PORT", "https")]);
        let message = panic_message(|| {
            builder(&[]).with_https_port(18012, "code_cert.pem", "code_key.pem");
        });
        assert!(message.contains("code_cert.pem"), "{message}");

        // HTTPS ports also take a list.
        set_variables(&[("ASP_RS_HTTPS_PORT", "18013;x"), ("ASP_RS_TLS_CERT", "c.pem"), ("ASP_RS_TLS_KEY", "k.pem")]);
        let message = panic_message(|| {
            builder(&[]).build();
        });
        assert!(message.contains("Invalid ASP_RS_HTTPS_PORT \"18013;x\": \"x\""), "{message}");
    }

    set_variables(&[]);
}
