pub mod address;
pub mod driver;

pub use driver::{OmronConnectionConfig, OmronDriver};

use coreplc::ConfigFormat;

pub const CONFIG_FORMAT: ConfigFormat = ConfigFormat {
    env: &[
        ("PLC_HOST", "plc.connection.host"),
        ("PLC_PORT", "plc.connection.port"),
        ("PLC_TIMEOUT_MS", "plc.timeout_ms"),
        ("API_HOST", "api.host"),
        ("API_PORT", "server.port"),
        ("LOG_LEVEL", "logging.level"),
        ("LOG_FORMAT", "logging.format"),
        ("PLC_CLIENT_NODE", "plc.connection.client_node"),
    ],
    ..ConfigFormat::STANDARD
};
