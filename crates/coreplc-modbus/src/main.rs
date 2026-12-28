use coreplc::Result;
use coreplc_modbus::{ModbusConnectionConfig, CONFIG_FORMAT};

#[tokio::main]
async fn main() -> Result<()> {
    coreplc::run_with::<ModbusConnectionConfig>("coreplc-modbus", &CONFIG_FORMAT).await
}
