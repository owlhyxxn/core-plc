use crate::address::{Address, Table};
use crate::api;
use axum::Router;
use coreplc::driver::bytes_to_string;
use coreplc::time_sync::WindowsClock;
use coreplc::{async_trait, net, AppState, ConnectionConfig, Error, PlcDriver, Result};
use serde::Deserialize;
use std::future::Future;
use std::time::Duration;
use tokio_modbus::client::{tcp, Context, Reader, Writer};
use tokio_modbus::Slave;

const MAX_READ: usize = 125;
const MAX_WRITE: usize = 123;

#[derive(Debug, Clone, Deserialize)]
pub struct ModbusConnectionConfig {
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default = "default_slave_id")]
    pub slave_id: u8,
}

fn default_port() -> u16 {
    502
}

fn default_slave_id() -> u8 {
    1
}

impl ConnectionConfig for ModbusConnectionConfig {
    fn protocol(&self) -> &'static str {
        "Modbus TCP"
    }

    fn endpoint(&self) -> (&str, u16) {
        (&self.host, self.port)
    }

    fn driver(&self, timeout: Duration) -> Result<Box<dyn PlcDriver>> {
        Ok(Box::new(ModbusDriver::new(self.clone(), timeout)))
    }

    fn timeout_ms(&self) -> Option<u64> {
        self.timeout_ms
    }

    fn routes(&self) -> Router<AppState> {
        api::routes()
    }

    fn windows_clock(&self) -> WindowsClock {
        WindowsClock::Local
    }
}

pub struct ModbusDriver {
    config: ModbusConnectionConfig,
    timeout: Duration,
    context: Option<Context>,
}

impl ModbusDriver {
    pub fn new(config: ModbusConnectionConfig, timeout: Duration) -> Self {
        Self { config, timeout, context: None }
    }

    fn context(&mut self) -> Result<&mut Context> {
        self.context
            .as_mut()
            .ok_or_else(|| Error::Connection("MODBUS is not connected".to_string()))
    }

    async fn read_registers(&mut self, device: &str, count: usize, block: usize) -> Result<Vec<u16>> {
        let address = Address::parse(device)?;
        let start = address.checked_start(count)?;
        let timeout = self.timeout;
        let context = self.context()?;

        let mut words = Vec::with_capacity(count);
        while words.len() < count {
            let n = (count - words.len()).min(block) as u16;
            let at = start + words.len() as u16;
            let data = match address.table {
                Table::Holding => call("read", timeout, context.read_holding_registers(at, n)).await?,
                Table::Input => call("read", timeout, context.read_input_registers(at, n)).await?,
                _ => return Err(Error::InvalidRequest(format!("{} is not a word address", device))),
            };
            words.extend(data);
        }
        Ok(words)
    }

    async fn write_registers(&mut self, device: &str, values: &[u16], block: usize) -> Result<()> {
        let address = Address::parse(device)?;
        let start = address.checked_start(values.len())?;
        if address.table != Table::Holding {
            return Err(Error::InvalidRequest(format!("{} is not a writable word address", device)));
        }
        let timeout = self.timeout;
        let context = self.context()?;
        for (i, chunk) in values.chunks(block).enumerate() {
            let at = start + (i * block) as u16;
            call("write", timeout, context.write_multiple_registers(at, chunk)).await?;
        }
        Ok(())
    }
}

async fn call<T>(
    op: &str,
    timeout: Duration,
    request: impl Future<Output = tokio_modbus::Result<T>>,
) -> Result<T> {
    match tokio::time::timeout(timeout, request).await {
        Ok(Ok(Ok(data))) => Ok(data),
        Ok(Ok(Err(exception))) => Err(Error::PlcResponse(format!("MODBUS {} error: {:?}", op, exception))),
        Ok(Err(e)) => Err(Error::PlcCommunication(format!("MODBUS {} error: {}", op, e))),
        Err(_) => Err(Error::Timeout(format!("MODBUS {} timeout", op))),
    }
}

#[async_trait]
impl PlcDriver for ModbusDriver {
    async fn connect(&mut self) -> Result<()> {
        let stream = net::connect(&self.config.host, self.config.port, self.timeout).await?;
        self.context = Some(tcp::attach_slave(stream, Slave(self.config.slave_id)));
        Ok(())
    }

    async fn disconnect(&mut self) {
        self.context = None;
    }

    async fn read_words(&mut self, device: &str, count: usize) -> Result<Vec<u16>> {
        self.read_registers(device, count, MAX_READ).await
    }

    async fn write_words(&mut self, device: &str, values: &[u16]) -> Result<()> {
        self.write_registers(device, values, MAX_WRITE).await
    }

    async fn read_dwords(&mut self, device: &str, count: usize) -> Result<Vec<u32>> {
        let words = self.read_registers(device, count * 2, MAX_READ - 1).await?;
        Ok(words.chunks_exact(2).map(|w| u32::from(w[0]) | u32::from(w[1]) << 16).collect())
    }

    async fn write_dwords(&mut self, device: &str, values: &[u32]) -> Result<()> {
        let words: Vec<u16> = values.iter().flat_map(|&v| [v as u16, (v >> 16) as u16]).collect();
        self.write_registers(device, &words, MAX_WRITE - 1).await
    }

    async fn read_bits(&mut self, device: &str, count: usize) -> Result<Vec<bool>> {
        let address = Address::parse(device)?;
        let start = address.checked_start(count)?;
        let timeout = self.timeout;
        let context = self.context()?;
        match address.table {
            Table::Coil => call("read", timeout, context.read_coils(start, count as u16)).await,
            Table::Discrete => call("read", timeout, context.read_discrete_inputs(start, count as u16)).await,
            _ => Err(Error::InvalidRequest(format!("{} is not a bit address (use C or DI)", device))),
        }
    }

    async fn write_bits(&mut self, device: &str, values: &[bool]) -> Result<()> {
        let address = Address::parse(device)?;
        let start = address.checked_start(values.len())?;
        if address.table != Table::Coil {
            return Err(Error::InvalidRequest(format!("{} is not a writable bit address (use C)", device)));
        }
        let timeout = self.timeout;
        call("write", timeout, self.context()?.write_multiple_coils(start, values)).await
    }

    async fn read_string(&mut self, device: &str, count: usize) -> Result<String> {
        let words = self.read_words(device, count).await?;
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
        Ok(bytes_to_string(&bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coreplc::testing::{hex, scripted_plc};
    use coreplc::AppConfig;
    use tokio::task::JoinHandle;

    async fn connect(script: &[(&str, &str)]) -> (ModbusDriver, JoinHandle<()>) {
        let script = script.iter().map(|(req, res)| (hex(req), hex(res))).collect();
        let (port, plc) = scripted_plc(script).await;
        let config = ModbusConnectionConfig { host: "127.0.0.1".to_string(), port, timeout_ms: None, slave_id: 1 };
        let mut driver = ModbusDriver::new(config, Duration::from_secs(2));
        driver.connect().await.unwrap();
        (driver, plc)
    }

    #[tokio::test]
    async fn reads_and_writes_registers() {
        let (mut driver, plc) = connect(&[
            ("0000 0000 0006 01 03 0064 0002", "0000 0000 0007 01 03 04 0001 FFFF"),
            ("0001 0000 0006 01 04 0005 0001", "0001 0000 0005 01 04 02 000F"),
            ("0002 0000 000B 01 10 0064 0002 04 5678 1234", "0002 0000 0006 01 10 0064 0002"),
        ])
        .await;
        assert_eq!(driver.read_words("100", 2).await.unwrap(), [1, 65535]);
        assert_eq!(driver.read_words("IR5", 1).await.unwrap(), [15]);
        driver.write_dwords("HR100", &[0x12345678]).await.unwrap();
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn reads_and_writes_bits() {
        let (mut driver, plc) = connect(&[
            ("0000 0000 0006 01 01 0008 000A", "0000 0000 0005 01 01 02 0102"),
            ("0001 0000 0006 01 02 0000 0003", "0001 0000 0004 01 02 01 05"),
            ("0002 0000 0008 01 0F 0008 0003 01 05", "0002 0000 0006 01 0F 0008 0003"),
        ])
        .await;
        let bits = driver.read_bits("C8", 10).await.unwrap();
        assert_eq!(bits, [true, false, false, false, false, false, false, false, false, true]);
        assert_eq!(driver.read_bits("DI0", 3).await.unwrap(), [true, false, true]);
        driver.write_bits("C8", &[true, false, true]).await.unwrap();
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn rejected_write_is_an_error() {
        let (mut driver, plc) = connect(&[
            ("0000 0000 0009 01 10 270F 0001 02 0001", "0000 0000 0003 01 90 02"),
            ("0001 0000 0006 01 03 0064 0001", "0001 0000 0005 01 03 02 0007"),
        ])
        .await;
        match driver.write_words("9999", &[1]).await {
            Err(Error::PlcResponse(message)) => assert_eq!(message, "MODBUS write error: IllegalDataAddress"),
            other => panic!("unexpected: {other:?}"),
        }
        assert_eq!(driver.read_words("100", 1).await.unwrap(), [7]);
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn wrong_tables_are_rejected_without_a_request() {
        let (mut driver, plc) = connect(&[]).await;
        assert!(matches!(driver.read_words("C0", 1).await, Err(Error::InvalidRequest(_))));
        assert!(matches!(driver.write_words("IR0", &[1]).await, Err(Error::InvalidRequest(_))));
        assert!(matches!(driver.read_bits("100", 1).await, Err(Error::InvalidRequest(_))));
        assert!(matches!(driver.write_bits("DI0", &[true]).await, Err(Error::InvalidRequest(_))));
        assert!(matches!(driver.read_words("65535", 2).await, Err(Error::InvalidRequest(_))));
        plc.await.unwrap();
    }

    #[test]
    fn existing_config_file_is_accepted() {
        let sample = include_str!("../res/config.yml");
        let config =
            AppConfig::<ModbusConnectionConfig>::from_yaml_with(sample, &crate::CONFIG_FORMAT, |_| None).unwrap();
        assert_eq!(config.plc.connection.endpoint(), ("127.0.0.1", 502));
        assert_eq!(config.plc.connection.slave_id, 1);
        assert_eq!(config.timeout(), Duration::from_secs(5));
        assert_eq!(config.plc.time_sync.unwrap().year.device, "1000");

        let yaml = "{plc: {timeout_ms: 700, connection: {host: h}}}";
        let config = AppConfig::<ModbusConnectionConfig>::from_yaml(yaml).unwrap();
        assert_eq!(config.timeout(), Duration::from_millis(700));
    }
}
