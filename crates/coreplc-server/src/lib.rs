use axum::Router;
use coreplc::time_sync::WindowsClock;
use coreplc::{AppState, ConnectionConfig, PlcDriver, Result};
use coreplc_ethernetip::EipConnectionConfig;
use coreplc_melsec::MelsecConnectionConfig;
use coreplc_modbus::ModbusConnectionConfig;
use coreplc_omron::OmronConnectionConfig;
use coreplc_opcua::OpcUaConnectionConfig;
use coreplc_s7::S7ConnectionConfig;
use coreplc_xgt::XgtConnectionConfig;
use serde::Deserialize;
use std::time::Duration;

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "protocol", rename_all = "lowercase")]
pub enum Connection {
    Melsec(MelsecConnectionConfig),
    Omron(OmronConnectionConfig),
    Xgt(XgtConnectionConfig),
    S7(S7ConnectionConfig),
    Eip(EipConnectionConfig),
    Modbus(ModbusConnectionConfig),
    OpcUa(OpcUaConnectionConfig),
}

impl Connection {
    fn config(&self) -> &dyn ConnectionConfig {
        match self {
            Connection::Melsec(config) => config,
            Connection::Omron(config) => config,
            Connection::Xgt(config) => config,
            Connection::S7(config) => config,
            Connection::Eip(config) => config,
            Connection::Modbus(config) => config,
            Connection::OpcUa(config) => config,
        }
    }
}

impl ConnectionConfig for Connection {
    fn protocol(&self) -> &'static str {
        self.config().protocol()
    }

    fn endpoint(&self) -> (&str, u16) {
        self.config().endpoint()
    }

    fn driver(&self, timeout: Duration) -> Result<Box<dyn PlcDriver>> {
        self.config().driver(timeout)
    }

    fn timeout_ms(&self) -> Option<u64> {
        self.config().timeout_ms()
    }

    fn password_env(&self) -> Option<&'static str> {
        self.config().password_env()
    }

    fn routes(&self) -> Router<AppState> {
        self.config().routes()
    }

    fn windows_clock(&self) -> WindowsClock {
        self.config().windows_clock()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coreplc::config::{Plcs, Settings};
    use coreplc::{AppConfig, ConfigFormat};

    fn parse(connection: &str) -> std::result::Result<Connection, String> {
        AppConfig::<Connection>::from_yaml(&format!(
            "{{server: {{port: 8000}}, plc: {{connection: {{{connection}}}}}}}"
        ))
        .map(|config| config.plc.connection)
        .map_err(|e| e.to_string())
    }

    #[test]
    fn selects_driver_by_protocol() {
        for (yaml, protocol, port) in [
            ("protocol: melsec, host: h, plc_type: iQ-R", "MELSEC", 1050),
            ("protocol: omron, host: h, client_node: 5", "FINS", 9600),
            ("protocol: xgt, host: h", "XGT", 2004),
            ("protocol: s7, host: h, rack: 0, slot: 2", "S7", 102),
            ("protocol: eip, host: h, port: 44819", "EtherNet/IP", 44819),
            ("protocol: modbus, host: h, slave_id: 3", "Modbus TCP", 502),
            ("protocol: opcua, endpoint_url: 'opc.tcp://h:4841'", "OPC UA", 4841),
        ] {
            let connection = parse(yaml).unwrap();
            assert_eq!(connection.protocol(), protocol);
            assert_eq!(connection.endpoint(), ("h", port));
        }
    }

    #[test]
    fn rejects_wrong_settings() {
        for (yaml, expected) in [
            ("host: h", "protocol"),
            ("protocol: mewtocol, host: h", "mewtocol"),
            ("protocol: xgt", "host"),
            ("protocol: opcua, host: h", "endpoint_url"),
            ("protocol: xgt, host: h, rack: 0", "rack"),
            ("protocol: xgt, host: h, hex_bit_adress: true", "hex_bit_adress"),
        ] {
            let error = parse(yaml).unwrap_err();
            assert!(error.contains(expected), "{yaml}: {error}");
        }
    }

    #[test]
    fn driver_specific_behavior_is_kept() {
        for (yaml, timeout_ms, clock) in [
            ("protocol: melsec, host: h", None, WindowsClock::Local),
            ("protocol: modbus, host: h, timeout_ms: 300", Some(300), WindowsClock::Local),
            ("protocol: omron, host: h", None, WindowsClock::Utc),
            ("protocol: opcua, endpoint_url: 'opc.tcp://h', timeout_ms: 400", Some(400), WindowsClock::Utc),
            ("protocol: xgt, host: h", None, WindowsClock::Utc),
        ] {
            let connection = parse(yaml).unwrap();
            assert_eq!((connection.timeout_ms(), connection.windows_clock()), (timeout_ms, clock), "{yaml}");
        }
        for (login, expected) in [("username: u", Some("OPCUA_PASSWORD")), ("username: u, password: p", None)] {
            let yaml = format!("protocol: opcua, endpoint_url: 'opc.tcp://h', {login}");
            assert_eq!(parse(&yaml).unwrap().password_env(), expected);
        }
    }

    #[test]
    fn sample_config_works_for_every_protocol() {
        let (sample, _) = include_str!("../res/config.yml").split_once("# plcs:").unwrap();
        for (key, protocol) in [
            ("melsec", "MELSEC"),
            ("omron", "FINS"),
            ("xgt", "XGT"),
            ("s7", "S7"),
            ("eip", "EtherNet/IP"),
            ("modbus", "Modbus TCP"),
            ("opcua", "OPC UA"),
        ] {
            let mut section = "";
            let yaml: Vec<String> = sample
                .lines()
                .map(|line| {
                    let text = line.trim_start_matches([' ', '#']);
                    if let Some(title) = text.strip_prefix("--- ") {
                        section = title.split(':').next().unwrap();
                    } else if text.is_empty() || text == "time_sync:" {
                        section = "";
                    }
                    if text.starts_with("protocol:") {
                        return format!("    protocol: {key}");
                    }
                    let is_setting = text.split_once(": ").is_some_and(|(name, _)| {
                        name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                    });
                    match (section, is_setting) {
                        ("", _) | (_, false) => line.to_string(),
                        (current, true) if current == key => format!("    {text}"),
                        _ => String::new(),
                    }
                })
                .collect();
            let config = AppConfig::<Connection>::from_yaml(&yaml.join("\n")).unwrap();
            assert_eq!(config.plc.connection.protocol(), protocol);
            assert!(config.plc.connection.driver(config.timeout()).is_ok(), "{key}");
        }
        let config = AppConfig::<Connection>::from_yaml(sample).unwrap();
        assert_eq!(config.plc.connection.protocol(), "XGT");
    }

    #[test]
    fn sample_plcs_work() {
        let sample = include_str!("../res/config.yml");
        let start = sample.find("# plcs:").unwrap();
        let yaml: String = sample[start..].lines().map(|line| line.replacen("# ", "", 1) + "\n").collect();
        let settings = Settings::<Connection>::from_yaml_with(&yaml, &ConfigFormat::STANDARD, |_| None).unwrap();
        let Plcs::Many(plcs) = settings.plcs else { panic!() };
        let found: Vec<_> = plcs.iter().map(|(name, plc)| (name.as_str(), plc.config.connection.protocol())).collect();
        assert_eq!(found, [("line2", "S7"), ("press1", "MELSEC"), ("press2", "MELSEC")]);
    }
}
