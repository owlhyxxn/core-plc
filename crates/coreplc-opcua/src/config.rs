use crate::api;
use crate::opcua::{EndpointUrl, OpcUaClient};
use axum::Router;
use coreplc::{AppState, ConfigFormat, ConnectionConfig, PlcDriver, Result};
use serde::Deserialize;
use std::path::PathBuf;
use std::time::Duration;

pub const CONFIG_FORMAT: ConfigFormat = ConfigFormat {
    section: "opcua",
    env: &[
        ("OPCUA_ENDPOINT_URL", "opcua.connection.endpoint_url"),
        ("OPCUA_TIMEOUT_MS", "opcua.connection.timeout_ms"),
        ("OPCUA_SECURITY_POLICY", "opcua.connection.security_policy"),
        ("OPCUA_SECURITY_MODE", "opcua.connection.security_mode"),
        ("OPCUA_USERNAME", "opcua.connection.username"),
        ("OPCUA_PASSWORD", "opcua.connection.password"),
        ("OPCUA_USER_CERTIFICATE", "opcua.connection.user_certificate"),
        ("OPCUA_USER_PRIVATE_KEY", "opcua.connection.user_private_key"),
        ("SERVER_PORT", "server.port"),
        ("API_HOST", "api.host"),
        ("LOG_LEVEL", "logging.level"),
        ("LOG_FORMAT", "logging.format"),
    ],
    current_dir_first: false,
};

#[derive(Clone, Deserialize)]
pub struct OpcUaConnectionConfig {
    pub endpoint_url: String,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default = "default_security")]
    pub security_policy: String,
    #[serde(default = "default_security")]
    pub security_mode: String,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub user_certificate: Option<PathBuf>,
    #[serde(default)]
    pub user_private_key: Option<PathBuf>,
    #[serde(default = "default_pki_dir")]
    pub pki_dir: PathBuf,
    #[serde(default)]
    pub trust_server_cert: bool,
}

impl std::fmt::Debug for OpcUaConnectionConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpcUaConnectionConfig")
            .field("endpoint_url", &self.endpoint_url)
            .field("timeout_ms", &self.timeout_ms)
            .field("security_policy", &self.security_policy)
            .field("security_mode", &self.security_mode)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "***"))
            .field("user_certificate", &self.user_certificate)
            .field("user_private_key", &self.user_private_key)
            .field("pki_dir", &self.pki_dir)
            .field("trust_server_cert", &self.trust_server_cert)
            .finish()
    }
}

fn default_security() -> String {
    "None".to_string()
}

fn default_pki_dir() -> PathBuf {
    PathBuf::from("pki")
}

impl ConnectionConfig for OpcUaConnectionConfig {
    fn protocol(&self) -> &'static str {
        "OPC UA"
    }

    fn endpoint(&self) -> (&str, u16) {
        EndpointUrl::host_port(&self.endpoint_url).unwrap_or((&self.endpoint_url, 0))
    }

    fn driver(&self, timeout: Duration) -> Result<Box<dyn PlcDriver>> {
        let mut config = self.clone();
        if let Some(name) = self.password_env() {
            config.password = std::env::var(name).ok().filter(|p| !p.is_empty());
        }
        Ok(Box::new(OpcUaClient::new(config, timeout)?))
    }

    fn timeout_ms(&self) -> Option<u64> {
        self.timeout_ms
    }

    fn password_env(&self) -> Option<&'static str> {
        (self.username.is_some() && self.password.is_none()).then_some("OPCUA_PASSWORD")
    }

    fn routes(&self) -> Router<AppState> {
        api::routes(self.endpoint_url.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coreplc::AppConfig;

    fn load(env: impl Fn(&str) -> Option<&'static str>) -> AppConfig<OpcUaConnectionConfig> {
        AppConfig::from_yaml_with(include_str!("../res/config.yml"), &CONFIG_FORMAT, |name| {
            env(name).map(String::from)
        })
        .unwrap()
    }

    #[test]
    fn loads_bundled_config() {
        let c = load(|_| None);
        assert_eq!(c.server.port, 8000);
        assert_eq!(c.plc.connection.endpoint(), ("192.168.1.100", 4840));
        assert_eq!(c.timeout(), Duration::from_secs(5));
        assert_eq!(c.plc.connection.username, None);
        assert!(!c.plc.connection.trust_server_cert);
        assert!(c.plc.time_sync.is_none());
    }

    #[test]
    fn env_overrides_file_and_empty_is_ignored() {
        let c = load(|name| match name {
            "OPCUA_ENDPOINT_URL" => Some("opc.tcp://10.0.0.1:4840"),
            "OPCUA_TIMEOUT_MS" => Some("700"),
            "OPCUA_PASSWORD" => Some("0123"),
            "OPCUA_USERNAME" => Some(""),
            "SERVER_PORT" => Some("9001"),
            _ => None,
        });
        assert_eq!(c.plc.connection.endpoint_url, "opc.tcp://10.0.0.1:4840");
        assert_eq!(c.timeout(), Duration::from_millis(700));
        assert_eq!(c.plc.connection.password.as_deref(), Some("0123"));
        assert_eq!(c.plc.connection.username, None);
        assert_eq!(c.server.port, 9001);
        let c = load(|name| (name == "OPCUA_PASSWORD").then_some("123456"));
        assert_eq!(c.plc.connection.password.as_deref(), Some("123456"));
    }

    #[test]
    fn password_is_not_printed() {
        let c = load(|name| (name == "OPCUA_PASSWORD").then_some("s3cret"));
        assert_eq!(c.plc.connection.password.as_deref(), Some("s3cret"));
        assert!(!format!("{:?}", c).contains("s3cret"));
    }

    #[test]
    fn missing_endpoint_is_an_error() {
        let config = AppConfig::<OpcUaConnectionConfig>::from_yaml_with("{opcua: {connection: {}}}", &CONFIG_FORMAT, |_| None);
        assert!(config.unwrap_err().to_string().contains("endpoint_url"));
    }
}
