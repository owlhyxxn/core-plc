pub mod address;
pub mod api;
pub mod driver;

pub use driver::{ModbusConnectionConfig, ModbusDriver};

use coreplc::ConfigFormat;

pub const CONFIG_FORMAT: ConfigFormat = ConfigFormat {
    section: "modbus",
    env: &[],
    current_dir_first: true,
};
