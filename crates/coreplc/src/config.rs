use crate::api::AppState;
use crate::driver::PlcDriver;
use crate::time_sync::WindowsClock;
use axum::Router;
use config::ConfigError;
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

pub trait ConnectionConfig: Send + Sync + 'static {
    fn protocol(&self) -> &'static str;
    fn endpoint(&self) -> (&str, u16);
    fn driver(&self, timeout: Duration) -> crate::error::Result<Box<dyn PlcDriver>>;

    fn timeout_ms(&self) -> Option<u64> {
        None
    }

    fn password_env(&self) -> Option<&'static str> {
        None
    }

    fn routes(&self) -> Router<AppState> {
        Router::new()
    }

    fn windows_clock(&self) -> WindowsClock {
        WindowsClock::Utc
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct AppConfig<C> {
    pub server: ServerConfig,
    pub plc: PlcConfig<C>,
    #[serde(default)]
    pub api: ApiConfig,
    #[serde(default)]
    pub logging: LoggingConfig,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServerSettings {
    pub server: ServerConfig,
    #[serde(default)]
    pub api: ApiConfig,
    #[serde(default)]
    pub logging: LoggingConfig,
    #[serde(skip)]
    pub path: Option<PathBuf>,
    #[serde(skip)]
    pub raw: BTreeMap<&'static str, Option<RawValue>>,
}

impl ServerSettings {
    pub fn log_dir(&self) -> PathBuf {
        let base = self.path.as_deref().and_then(|path| path.parent()?.parent());
        base.unwrap_or(Path::new("")).join(&self.logging.dir)
    }
}

#[derive(Debug)]
pub struct Settings<C> {
    pub server: ServerSettings,
    pub plcs: Plcs<C>,
}

#[derive(Debug)]
pub enum Plcs<C> {
    One(Box<PlcConfig<C>>),
    Many(BTreeMap<String, NamedPlc<C>>),
}

#[derive(Debug)]
pub struct NamedPlc<C> {
    pub config: PlcConfig<C>,
    pub raw: RawValue,
}

#[derive(Clone, PartialEq)]
pub struct RawValue(config::Value);

impl std::fmt::Debug for RawValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}

pub fn is_plc_name(name: &str) -> bool {
    let valid = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_';
    (1..=64).contains(&name.len()) && name.bytes().all(valid) && name != "api"
}

#[derive(Debug, Clone, Deserialize)]
pub struct PlcConfig<C> {
    pub connection: C,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
    #[serde(default)]
    pub time_sync: Option<TimeSyncConfig>,
}

fn default_timeout_ms() -> u64 {
    5000
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeSyncFieldConfig {
    #[serde(alias = "address", alias = "adddress", alias = "node_id")]
    pub device: String,
    #[serde(default = "default_count")]
    pub count: u16,
}

fn default_count() -> u16 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeSyncConfig {
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub offset_hours: Option<i32>,
    pub year: TimeSyncFieldConfig,
    pub month: TimeSyncFieldConfig,
    pub day: TimeSyncFieldConfig,
    pub hour: TimeSyncFieldConfig,
    pub minute: TimeSyncFieldConfig,
    pub second: TimeSyncFieldConfig,
    pub millisecond: TimeSyncFieldConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ApiConfig {
    pub host: String,
    #[serde(skip_serializing)]
    pub token: Option<ApiToken>,
}

#[derive(Clone, Deserialize)]
#[serde(try_from = "String")]
pub struct ApiToken(Arc<str>);

impl ApiToken {
    pub fn matches(&self, sent: &str) -> bool {
        self.0.len() == sent.len()
            && self.0.bytes().zip(sent.bytes()).fold(0, |diff, (a, b)| diff | (a ^ b)) == 0
    }
}

impl TryFrom<String> for ApiToken {
    type Error = &'static str;

    fn try_from(token: String) -> Result<Self, Self::Error> {
        if token.is_empty() {
            return Err("api.token is empty (remove it to turn authentication off)");
        }
        if !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("api.token must contain only letters, digits and symbols without spaces");
        }
        Ok(Self(token.into()))
    }
}

impl std::fmt::Debug for ApiToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    pub port: u16,
}

impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            host: "0.0.0.0".to_string(),
            token: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LoggingConfig {
    pub level: String,
    pub format: String,
    pub file: bool,
    pub dir: PathBuf,
    #[serde(deserialize_with = "keep_days")]
    pub keep_days: NonZeroU32,
}

fn keep_days<'de, D: Deserializer<'de>>(value: D) -> Result<NonZeroU32, D::Error> {
    NonZeroU32::new(u32::deserialize(value)?)
        .ok_or_else(|| D::Error::custom("logging.keep_days must be 1 or more"))
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level: "info".to_string(),
            format: "json".to_string(),
            file: false,
            dir: PathBuf::from("logs"),
            keep_days: NonZeroU32::new(30).unwrap(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ConfigFormat {
    pub section: &'static str,
    pub env: &'static [(&'static str, &'static str)],
    pub current_dir_first: bool,
}

const COMMON_ENV: [(&str, &str); 1] = [("API_TOKEN", "api.token")];

impl ConfigFormat {
    pub const STANDARD: Self = Self {
        section: "plc",
        env: &[
            ("PLC_HOST", "plc.connection.host"),
            ("PLC_PORT", "plc.connection.port"),
            ("PLC_TIMEOUT_MS", "plc.timeout_ms"),
            ("API_HOST", "api.host"),
            ("API_PORT", "server.port"),
            ("LOG_LEVEL", "logging.level"),
            ("LOG_FORMAT", "logging.format"),
        ],
        current_dir_first: false,
    };
}

impl<C: ConnectionConfig> PlcConfig<C> {
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.connection.timeout_ms().unwrap_or(self.timeout_ms))
    }
}

impl<C: ConnectionConfig> AppConfig<C> {
    pub fn timeout(&self) -> Duration {
        self.plc.timeout()
    }
}

impl<C: DeserializeOwned> AppConfig<C> {
    pub fn from_yaml(yaml: &str) -> Result<Self, ConfigError> {
        Self::from_yaml_with(yaml, &ConfigFormat::STANDARD, |_| None)
    }

    pub fn from_yaml_with(
        yaml: &str,
        format: &ConfigFormat,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, ConfigError> {
        let Settings { server, plcs } = Settings::from_yaml_with(yaml, format, env)?;
        match plcs {
            Plcs::One(plc) => Ok(Self { server: server.server, plc: *plc, api: server.api, logging: server.logging }),
            Plcs::Many(_) => Err(message(format!("`{}` is required", format.section))),
        }
    }
}

impl<C: DeserializeOwned> Settings<C> {
    pub fn load(format: &ConfigFormat) -> Result<Self, ConfigError> {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.to_path_buf()));
        let mut dirs = [exe_dir, std::env::current_dir().ok()];
        if format.current_dir_first {
            dirs.reverse();
        }
        let path = dirs
            .into_iter()
            .flatten()
            .map(|dir| dir.join("res").join("config.yml"))
            .find(|path| path.exists());

        let source = path.as_deref().map(config::File::from);
        let mut settings = Self::build(source, format, |name| std::env::var(name).ok())?;
        settings.server.path = path;
        Ok(settings)
    }

    pub fn from_yaml_with(
        yaml: &str,
        format: &ConfigFormat,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, ConfigError> {
        Self::build(Some(config::File::from_str(yaml, config::FileFormat::Yaml)), format, env)
    }

    fn build(
        source: Option<impl config::Source + Send + Sync + 'static>,
        format: &ConfigFormat,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, ConfigError> {
        let mut builder = config::Config::builder().set_default("server.port", 8000)?;
        if let Some(source) = source {
            check_same_names(source.collect()?)?;
            builder = builder.add_source(source);
        }
        let file: HashMap<String, config::Value> = builder.build_cloned()?.try_deserialize()?;
        let many = file.contains_key("plcs");
        if many && file.contains_key(format.section) {
            return Err(message(format!("use either `{}` or `plcs`, not both", format.section)));
        }

        for (name, key) in format.env.iter().chain(&COMMON_ENV) {
            let value = env(name).filter(|text| !text.is_empty()).map(env_value);
            let is_plc = key.split('.').next() == Some(format.section);
            if many && is_plc && value.is_some() {
                return Err(message(format!(
                    "{name} cannot be used with `plcs`: set it for each PLC in the config file"
                )));
            }
            builder = builder.set_override_option(*key, value)?;
        }

        let mut root: HashMap<String, config::Value> = builder.build()?.try_deserialize()?;
        let raw = ["server", "api", "logging"].map(|key| (key, root.get(key).cloned().map(RawValue))).into();
        let plcs = if many {
            Plcs::Many(named_plcs(root.remove("plcs").unwrap_or_default())?)
        } else {
            let plc = root
                .remove(format.section)
                .ok_or_else(|| ConfigError::NotFound(format.section.to_string()))?;
            #[derive(Deserialize)]
            #[serde(bound = "C: DeserializeOwned")]
            struct Section<C> {
                plc: PlcConfig<C>,
            }
            let section = config::Value::from(HashMap::from([("plc".to_string(), plc)]));
            Plcs::One(Box::new(Section::deserialize(section)?.plc))
        };
        let mut server = ServerSettings::deserialize(config::Value::from(root))?;
        server.raw = raw;
        Ok(Self { server, plcs })
    }
}

fn message(text: String) -> ConfigError {
    ConfigError::Message(text)
}

fn check_same_names(file: impl IntoIterator<Item = (String, config::Value)>) -> Result<(), ConfigError> {
    let mut names = HashSet::new();
    for (_, plcs) in file.into_iter().filter(|(key, _)| key.eq_ignore_ascii_case("plcs")) {
        for name in plcs.into_table().unwrap_or_default().into_keys() {
            let name = name.to_lowercase();
            if names.contains(&name) {
                return Err(message(format!("plcs.{name}: the same name is used twice (case is ignored)")));
            }
            names.insert(name);
        }
    }
    Ok(())
}

fn named_plcs<C: DeserializeOwned>(plcs: config::Value) -> Result<BTreeMap<String, NamedPlc<C>>, ConfigError> {
    let plcs = plcs
        .into_table()
        .map_err(|_| message("`plcs` must list each PLC under its own name".to_string()))?;
    if plcs.is_empty() {
        return Err(message("`plcs` is empty".to_string()));
    }

    let mut named = BTreeMap::new();
    for (name, raw) in plcs {
        if !is_plc_name(&name) {
            return Err(message(format!(
                "plcs.{name}: a name must be 1 to 64 English letters, digits, '-' or '_', and not \"api\""
            )));
        }
        let config = PlcConfig::deserialize(raw.clone()).map_err(|e| message(format!("plcs.{name}: {e}")))?;
        named.insert(name, NamedPlc { config, raw: RawValue(raw) });
    }

    let clocks: Vec<&str> =
        named.iter().filter(|(_, plc)| plc.config.time_sync.is_some()).map(|(name, _)| name.as_str()).collect();
    if clocks.len() > 1 {
        return Err(message(format!("only one PLC can have time_sync, found {}", clocks.join(", "))));
    }
    Ok(named)
}

fn env_value(text: String) -> config::Value {
    match text.parse::<i64>() {
        Ok(number) if number.to_string() == text => number.into(),
        _ => text.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Deserialize)]
    struct Connection {
        host: String,
        port: u16,
    }

    const YAML: &str = "{server: {port: 8000}, plc: {connection: {host: 10.0.0.1, port: 102}}}";

    #[test]
    fn env_overrides_file_and_empty_is_ignored() {
        let config = AppConfig::<Connection>::from_yaml_with(YAML, &ConfigFormat::STANDARD, |name| {
            match name {
                "PLC_HOST" => Some("10.0.0.5"),
                "PLC_PORT" => Some(""),
                "API_PORT" => Some("9000"),
                _ => None,
            }
            .map(String::from)
        })
        .unwrap();
        assert_eq!(config.plc.connection.host, "10.0.0.5");
        assert_eq!(config.plc.connection.port, 102);
        assert_eq!(config.server.port, 9000);
        assert_eq!(config.plc.timeout_ms, 5000);
    }

    impl ConnectionConfig for Connection {
        fn protocol(&self) -> &'static str {
            "TEST"
        }
        fn endpoint(&self) -> (&str, u16) {
            (&self.host, self.port)
        }
        fn driver(&self, _: Duration) -> crate::error::Result<Box<dyn PlcDriver>> {
            unimplemented!()
        }
    }

    fn settings(yaml: &str) -> Result<Settings<Connection>, String> {
        Settings::from_yaml_with(yaml, &ConfigFormat::STANDARD, |_| None).map_err(|e| e.to_string())
    }

    #[test]
    fn log_files_are_off_by_default() {
        let load = |logging: &str| {
            settings(&format!("{{plc: {{connection: {{host: h, port: 1}}}}, logging: {logging}}}")).map(|s| s.server)
        };
        let mut server = load("{level: warn}").unwrap();
        assert!(!server.logging.file);
        assert_eq!(server.logging.keep_days.get(), 30);
        assert_eq!(server.log_dir(), Path::new("logs"));
        server.path = Some(PathBuf::from("/plc/press1/res/config.yml"));
        assert_eq!(server.log_dir(), Path::new("/plc/press1/logs"));

        let mut server = load("{file: true, dir: /var/log/plc, keep_days: 7}").unwrap();
        server.path = Some(PathBuf::from("/plc/press1/res/config.yml"));
        assert!(server.logging.file);
        assert_eq!((server.log_dir().as_path(), server.logging.keep_days.get()), (Path::new("/var/log/plc"), 7));

        assert!(load("{keep_days: 0}").unwrap_err().contains("keep_days"));
    }

    #[test]
    fn reads_named_plcs() {
        let settings = settings(
            "{server: {port: 9000}, plcs: {
                Press1: {connection: {host: 10.0.0.1, port: 1}},
                line-2_b: {timeout_ms: 700, connection: {host: 10.0.0.1, port: 2}}}}",
        )
        .unwrap();
        assert_eq!(settings.server.server.port, 9000);
        let Plcs::Many(plcs) = settings.plcs else { panic!() };
        let found: Vec<_> = plcs
            .iter()
            .map(|(name, plc)| (name.as_str(), plc.config.connection.port, plc.config.timeout().as_millis()))
            .collect();
        assert_eq!(found, [("line-2_b", 2, 700), ("press1", 1, 5000)]);
    }

    #[test]
    fn rejects_wrong_plcs() {
        let clock = "time_sync: {year: {device: D0}, month: {device: D1}, day: {device: D2}, hour: {device: D3},
            minute: {device: D4}, second: {device: D5}, millisecond: {device: D6}}";
        for (yaml, expected) in [
            ("{plc: {connection: {host: h, port: 1}}, plcs: {a: {connection: {host: h, port: 1}}}}", "not both"),
            ("{plcs: {}}", "empty"),
            ("{plcs: }", "own name"),
            ("{plcs: [{connection: {host: h, port: 1}}]}", "own name"),
            ("{plcs: {press 1: {connection: {host: h, port: 1}}}}", "plcs.press 1: a name"),
            ("{plcs: {프레스: {connection: {host: h, port: 1}}}}", "a name"),
            ("{plcs: {api: {connection: {host: h, port: 1}}}}", "plcs.api: a name"),
            ("{plcs: {a/b: {connection: {host: h, port: 1}}}}", "a name"),
            ("{plcs: {a: {connection: {host: h, port: 1}}, a: {connection: {host: h, port: 2}}}}", "duplicate"),
            ("{plcs: {Press1: {connection: {host: h, port: 1}}, press1: {connection: {host: h, port: 2}}}}", "used twice"),
            ("{plcs: {a: {connection: {host: h, port: 1}}, b: {connection: {host: h}}}}", "plcs.b: missing field `port`"),
            (
                &format!("{{plcs: {{a: {{connection: {{host: h, port: 1}}, {clock}}}, b: {{connection: {{host: h, port: 1}}, {clock}}}}}}}"),
                "found a, b",
            ),
        ] {
            let error = settings(yaml).unwrap_err();
            assert!(error.contains(expected), "{yaml}: {error}");
        }
        let one = format!("{{plcs: {{a: {{connection: {{host: h, port: 1}}, {clock}}}, b: {{connection: {{host: h, port: 1}}}}}}}}");
        assert!(settings(&one).is_ok());
    }

    #[test]
    fn secrets_are_not_printed() {
        let settings = settings(
            "{api: {token: s3cret}, plcs: {a: {connection: {host: h, port: 1, password: s3cret}}}}",
        );
        assert!(!format!("{settings:?}").contains("s3cret"));
    }

    #[test]
    fn plc_env_cannot_be_used_with_plcs() {
        let load = |name: &'static str, value: &'static str| {
            let yaml = "{plcs: {a: {connection: {host: h, port: 1}}}}";
            Settings::<Connection>::from_yaml_with(yaml, &ConfigFormat::STANDARD, |env| {
                (env == name).then(|| value.to_string())
            })
        };
        for name in ["PLC_HOST", "PLC_PORT", "PLC_TIMEOUT_MS"] {
            assert!(load(name, "1").unwrap_err().to_string().contains(name));
            assert!(load(name, "").is_ok());
        }
        assert_eq!(load("API_PORT", "9001").unwrap().server.server.port, 9001);
    }

    #[derive(Deserialize)]
    #[serde(tag = "protocol", rename_all = "lowercase")]
    enum Tagged {
        Xgt(Connection),
    }

    #[test]
    fn numeric_env_overrides_tagged_connection() {
        let yaml = "{plc: {connection: {protocol: xgt, host: 10.0.0.1, port: 102}}}";
        let config = AppConfig::<Tagged>::from_yaml_with(yaml, &ConfigFormat::STANDARD, |name| {
            (name == "PLC_PORT").then(|| "2004".to_string())
        })
        .unwrap();
        let Tagged::Xgt(connection) = config.plc.connection;
        assert_eq!((connection.host.as_str(), connection.port), ("10.0.0.1", 2004));
        assert_eq!(config.server.port, 8000);
    }

    #[test]
    fn custom_section_and_env() {
        let format = ConfigFormat {
            section: "modbus",
            env: &[("MODBUS_HOST", "modbus.connection.host")],
            current_dir_first: true,
        };
        let yaml = "{plc: {other: 1}, modbus: {connection: {host: 10.0.0.1, port: 502}, time_sync: {
            year: {address: 1000}, month: {adddress: D1}, day: {device: D2}, hour: {node_id: 'ns=2;i=1'},
            minute: {address: 4, count: 2}, second: {address: 5}, millisecond: {address: 6}}}}";
        let config = AppConfig::<Connection>::from_yaml_with(yaml, &format, |name| match name {
            "MODBUS_HOST" => Some("007".to_string()),
            _ => Some("1".to_string()),
        })
        .unwrap();
        assert_eq!(config.plc.connection.host, "007");
        assert_eq!(config.plc.connection.port, 502);
        let time_sync = config.plc.time_sync.unwrap();
        assert_eq!((time_sync.year.device.as_str(), time_sync.year.count), ("1000", 1));
        assert_eq!(time_sync.month.device, "D1");
        assert_eq!(time_sync.hour.device, "ns=2;i=1");
        assert_eq!(time_sync.minute.count, 2);

        let error = AppConfig::<Connection>::from_yaml_with(YAML, &format, |_| None).unwrap_err();
        assert!(error.to_string().contains("modbus"), "{error}");
    }
}
