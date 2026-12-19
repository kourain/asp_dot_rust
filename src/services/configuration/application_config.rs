use crate::{
    ApplicationBuilder,
    configuration::{Environment, StartupArgsConfiguration, WebHostConfig},
    dependency_injection::CfgRequire,
    utils::split_list,
};
use std::net::IpAddr;

impl ApplicationBuilder {
    /// Apply listener and environment flags already parsed into `StartupArgsConfiguration`,
    /// falling back to `ASP_RS_*` / `ASP_DOT_RUST_*` environment variables.
    /// Values already set in code win over both.
    /// Services can read custom flags through `CfgRequire<StartupArgsConfiguration>`.
    pub(crate) fn load_data_from_args(&mut self) -> &mut Self {
        let new_cli = self.configuration.get::<StartupArgsConfiguration>().capture().unwrap();

        self.set_ip(&new_cli);
        self.set_http_port(&new_cli);
        #[cfg(feature = "https")]
        self.set_https_port(&new_cli);
        self.set_environment();
        self
    }

    /// Priority: `with_ip`/`with_loopback_ip`/`with_any_ip` in code, `--ip`, `ASP_RS_IP`, `ASP_DOT_RUST_IP`.
    /// The flag and the variables accept a `;`- or `,`-separated list.
    #[track_caller]
    fn set_ip(&mut self, cli: &CfgRequire<StartupArgsConfiguration>) {
        if !self.web_host().ip.is_empty() {
            return;
        }
        let ips: Vec<IpAddr> = match cli.get("ip") {
            Some(value) => split_list(value)
                .map(|entry| entry.parse().unwrap_or_else(|e| panic!("Invalid --ip {value:?}: {entry:?}: {e}")))
                .collect(),
            None => Environment::gets("IP"),
        };
        // Insert directly: `with_ip` would drop an unspecified address such as `0.0.0.0` when `::` follows.
        self.configuration.update::<WebHostConfig>(move |web| web.ip.extend(ips.iter().copied()));
    }

    fn web_host(&self) -> CfgRequire<WebHostConfig> {
        self.configuration.get::<WebHostConfig>().capture().unwrap()
    }

    /// Parses a `--http-port`/`--https-port` list. An invalid or empty list is ignored as a whole,
    /// as a single invalid port was, so the variables apply. A warning names the ignored value.
    fn port_flag(cli: &CfgRequire<StartupArgsConfiguration>, flag: &str) -> Option<Vec<u16>> {
        let value = cli.get(flag)?;
        match split_list(value).map(str::parse).collect::<Result<Vec<u16>, _>>() {
            Ok(ports) if !ports.is_empty() => Some(ports),
            Ok(_) => {
                crate::logging::LOGGER::warn(format!("Ignoring --{flag} {value:?}: expected at least one port"));
                None
            }
            Err(e) => {
                crate::logging::LOGGER::warn(format!("Ignoring --{flag} {value:?}: {e}"));
                None
            }
        }
    }

    /// Priority: `with_http_port` in code, `--http-port`, `ASP_RS_HTTP_PORT`, `ASP_DOT_RUST_HTTP_PORT`.
    /// The flag and the variables accept a `;`- or `,`-separated list.
    fn set_http_port(&mut self, cli: &CfgRequire<StartupArgsConfiguration>) {
        if !self.web_host().http_port.is_empty() {
            return;
        }
        for port in Self::port_flag(cli, "http-port").unwrap_or_else(|| Environment::gets("HTTP_PORT")) {
            self.with_http_port(port);
        }
    }

    /// Priority: `with_https_port` in code, then per value the command-line flag
    /// (`--https-port`, `--tls-cert`, `--tls-key`) over `ASP_RS_*` over `ASP_DOT_RUST_*`
    /// (`HTTPS_PORT`, `TLS_CERT`, `TLS_KEY`). The ports accept a `;`- or `,`-separated list
    /// and share one certificate.
    #[cfg(feature = "https")]
    fn set_https_port(&mut self, cli: &CfgRequire<StartupArgsConfiguration>) {
        if !self.web_host().https_port.is_empty() {
            return;
        }
        let ports = Self::port_flag(cli, "https-port").unwrap_or_else(|| Environment::gets("HTTPS_PORT"));
        if ports.is_empty() {
            return;
        }
        let path = |flag: &str, suffix: &str| cli.get(flag).map(str::to_owned).or_else(|| Environment::get::<String>(suffix));
        match (path("tls-cert", "TLS_CERT"), path("tls-key", "TLS_KEY")) {
            (Some(cert), Some(key)) => {
                for port in ports {
                    self.with_https_port(port, &cert, &key);
                }
            }
            (None, _) => crate::logging::LOGGER::warn(format!("HTTPS ports {ports:?} were specified without a TLS certificate (--tls-cert or ASP_RS_TLS_CERT)")),
            (_, None) => crate::logging::LOGGER::warn(format!("HTTPS ports {ports:?} were specified without a TLS key (--tls-key or ASP_RS_TLS_KEY)")),
        }
    }
    /// Store the final environment so `CfgRequire<Environment>` matches `app.environment()`.
    fn set_environment(&mut self) {
        let mode = self.environment();
        self.configuration.insert::<Environment>(move |value| *value = mode);
    }

    /// The environment selected by `--environment` (or its alias `--env`), parsed.
    /// Panics if the flag has an invalid value.
    #[track_caller]
    pub(crate) fn environment_from_args(&self) -> Option<Environment> {
        let cli = self.configuration.get::<StartupArgsConfiguration>().capture().unwrap();
        // `--environment` wins over `--env` when both are given.
        let value = cli.get("environment").or_else(|| cli.get("env"))?;
        Some(value.parse().unwrap_or_else(|e| panic!("Invalid --environment {value:?}: {e}")))
    }
}
