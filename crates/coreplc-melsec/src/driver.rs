use crate::address::DeviceAddress;
use coreplc::bits::{pack_bytes, unpack_bytes};
use coreplc::driver::bytes_to_string;
use coreplc::net::PlcStream;
use coreplc::time_sync::WindowsClock;
use coreplc::{async_trait, ConnectionConfig, Error, PlcDriver, Result};
use serde::Deserialize;
use std::time::Duration;

const REQUEST_HEADER: [u8; 7] = [0x50, 0x00, 0x00, 0xFF, 0xFF, 0x03, 0x00];
const RESPONSE_SUBHEADER: [u8; 2] = [0xD0, 0x00];
const RESPONSE_HEADER_LEN: usize = 9;
const MONITORING_TIMER: u16 = 4;

const CMD_BATCH_READ: u16 = 0x0401;
const CMD_BATCH_WRITE: u16 = 0x1401;
const SUBCOMMAND_WORD: u16 = 0x0000;
const SUBCOMMAND_WORD_IQ: u16 = 0x0002;

const MAX_WORDS: usize = 960;

#[derive(Debug, Clone, Deserialize)]
pub struct MelsecConnectionConfig {
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub plc_type: Option<String>,
}

fn default_port() -> u16 {
    1050
}

impl MelsecConnectionConfig {
    fn subcommand(&self) -> u16 {
        let series = self.plc_type.as_deref().and_then(|s| s.split_whitespace().next());
        match series {
            Some(s) if s.eq_ignore_ascii_case("iQ-R") || s.eq_ignore_ascii_case("iQ-L") => SUBCOMMAND_WORD_IQ,
            _ => SUBCOMMAND_WORD,
        }
    }
}

impl ConnectionConfig for MelsecConnectionConfig {
    fn protocol(&self) -> &'static str {
        "MELSEC"
    }

    fn endpoint(&self) -> (&str, u16) {
        (&self.host, self.port)
    }

    fn driver(&self, timeout: Duration) -> Result<Box<dyn PlcDriver>> {
        Ok(Box::new(MelsecDriver::new(self.clone(), timeout)))
    }

    fn windows_clock(&self) -> WindowsClock {
        WindowsClock::Local
    }
}

pub struct MelsecDriver {
    config: MelsecConnectionConfig,
    timeout: Duration,
    stream: Option<PlcStream>,
}

impl MelsecDriver {
    pub fn new(config: MelsecConnectionConfig, timeout: Duration) -> Self {
        Self { config, timeout, stream: None }
    }

    async fn request(&mut self, command: u16, device: [u8; 4], words: usize, data: &[u8]) -> Result<Vec<u8>> {
        let subcommand = self.config.subcommand();
        let stream = self
            .stream
            .as_mut()
            .ok_or_else(|| Error::Connection("PLC is not connected".to_string()))?;

        let mut frame = REQUEST_HEADER.to_vec();
        frame.extend((12 + data.len() as u16).to_le_bytes());
        frame.extend(MONITORING_TIMER.to_le_bytes());
        frame.extend(command.to_le_bytes());
        frame.extend(subcommand.to_le_bytes());
        frame.extend(device);
        frame.extend((words as u16).to_le_bytes());
        frame.extend(data);
        stream.send(&frame).await?;

        let header = stream.recv(RESPONSE_HEADER_LEN).await?;
        let length = usize::from(u16::from_le_bytes([header[7], header[8]]));
        if header[..2] != RESPONSE_SUBHEADER || length < 2 {
            return Err(Error::PlcCommunication(format!("Unexpected SLMP response header: {:02X?}", header)));
        }
        let mut body = stream.recv(length).await?;
        let end_code = u16::from_le_bytes([body[0], body[1]]);
        if end_code != 0 {
            return Err(Error::PlcResponse(format!("PLC returned error code: 0x{:04X}", end_code)));
        }
        Ok(body.split_off(2))
    }

    async fn read_bytes(&mut self, address: &DeviceAddress, words: usize) -> Result<Vec<u8>> {
        let mut bytes = Vec::with_capacity(words * 2);
        while bytes.len() < words * 2 {
            let done = bytes.len() / 2;
            let n = (words - done).min(MAX_WORDS);
            let data = self.request(CMD_BATCH_READ, address.wire(done)?, n, &[]).await?;
            if data.len() != n * 2 {
                return Err(Error::PlcCommunication(format!(
                    "PLC returned {} data bytes, expected {}",
                    data.len(),
                    n * 2
                )));
            }
            bytes.extend(data);
        }
        Ok(bytes)
    }

    async fn write_bytes(&mut self, address: &DeviceAddress, bytes: &[u8]) -> Result<()> {
        address.wire((bytes.len() / 2).saturating_sub(1))?;
        for (i, chunk) in bytes.chunks(MAX_WORDS * 2).enumerate() {
            self.request(CMD_BATCH_WRITE, address.wire(i * MAX_WORDS)?, chunk.len() / 2, chunk).await?;
        }
        Ok(())
    }
}

#[async_trait]
impl PlcDriver for MelsecDriver {
    async fn connect(&mut self) -> Result<()> {
        self.stream = Some(PlcStream::connect(&self.config.host, self.config.port, self.timeout).await?);
        Ok(())
    }

    async fn disconnect(&mut self) {
        self.stream = None;
    }

    async fn read_words(&mut self, device: &str, count: usize) -> Result<Vec<u16>> {
        let address = DeviceAddress::parse(device)?;
        let bytes = self.read_bytes(&address, count).await?;
        Ok(bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect())
    }

    async fn write_words(&mut self, device: &str, values: &[u16]) -> Result<()> {
        let address = DeviceAddress::parse(device)?;
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.write_bytes(&address, &bytes).await
    }

    async fn read_bits(&mut self, device: &str, count: usize) -> Result<Vec<bool>> {
        let address = DeviceAddress::parse(device)?;
        let bytes = self.read_bytes(&address, count.div_ceil(16)).await?;
        Ok(unpack_bytes(&bytes, 0, count))
    }

    async fn write_bits(&mut self, device: &str, values: &[bool]) -> Result<()> {
        let address = DeviceAddress::parse(device)?;
        let words = values.len().div_ceil(16);
        let mut bits = values.to_vec();
        if values.len() % 16 != 0 {
            let current = self.read_bytes(&address, words).await?;
            bits.extend(unpack_bytes(&current, values.len(), words * 16 - values.len()));
        }
        self.write_bytes(&address, &pack_bytes(&bits)).await
    }

    async fn read_string(&mut self, device: &str, count: usize) -> Result<String> {
        let address = DeviceAddress::parse(device)?;
        Ok(bytes_to_string(&self.read_bytes(&address, count).await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coreplc::testing::{hex, scripted_plc};
    use coreplc::AppConfig;
    use tokio::task::JoinHandle;

    const OK: &str = "D00000FFFF0300 0200 0000";

    async fn connect(script: &[(&str, &str)], plc_type: Option<&str>) -> (MelsecDriver, JoinHandle<()>) {
        let script = script.iter().map(|(req, res)| (hex(req), hex(res))).collect();
        let (port, plc) = scripted_plc(script).await;
        let config = MelsecConnectionConfig {
            host: "127.0.0.1".to_string(),
            port,
            plc_type: plc_type.map(String::from),
        };
        let mut driver = MelsecDriver::new(config, Duration::from_secs(2));
        driver.connect().await.unwrap();
        (driver, plc)
    }

    #[tokio::test]
    async fn reads_and_writes_words() {
        let script = [
            ("500000FFFF0300 0C00 0400 0104 0000 640000 A8 0300", "D00000FFFF0300 0800 0000 0100 FFFF 2C01"),
            ("500000FFFF0300 1000 0400 0114 0000 A08601 B0 0200 3412 0100", OK),
        ];
        let (mut driver, plc) = connect(&script, Some("Q")).await;
        assert_eq!(driver.read_words("D100", 3).await.unwrap(), [1, 65535, 300]);
        driver.write_words("ZR100000", &[0x1234, 1]).await.unwrap();
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn iq_series_uses_its_own_subcommand() {
        for (plc_type, subcommand) in [
            (Some("iQ-R"), "0200"),
            (Some("iq-l (L04HCPU)"), "0200"),
            (Some("Q"), "0000"),
            (None, "0000"),
        ] {
            let request = format!("500000FFFF0300 0C00 0400 0104 {subcommand} 640000 A8 0100");
            let script = [(request.as_str(), "D00000FFFF0300 0400 0000 0700")];
            let (mut driver, plc) = connect(&script, plc_type).await;
            assert_eq!(driver.read_words("D100", 1).await.unwrap(), [7]);
            plc.await.unwrap();
        }
    }

    #[tokio::test]
    async fn partial_bit_write_keeps_the_other_bits() {
        let script = [
            ("500000FFFF0300 0C00 0400 0104 0000 640000 90 0100", "D00000FFFF0300 0400 0000 F2FF"),
            ("500000FFFF0300 0E00 0400 0114 0000 640000 90 0100 F5FF", OK),
            ("500000FFFF0300 0E00 0400 0114 0000 1F0000 9D 0100 0180", OK),
        ];
        let (mut driver, plc) = connect(&script, None).await;
        driver.write_bits("M100", &[true, false, true]).await.unwrap();
        let mut bits = [false; 16];
        bits[0] = true;
        bits[15] = true;
        driver.write_bits("Y1F", &bits).await.unwrap();
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn reads_bits_strings_and_dwords() {
        let script = [
            ("500000FFFF0300 0C00 0400 0104 0000 100000 9C 0200", "D00000FFFF0300 0600 0000 0180 0200"),
            ("500000FFFF0300 0C00 0400 0104 0000 900100 A8 0300", "D00000FFFF0300 0800 0000 4845 4C4C 4F00"),
            ("500000FFFF0300 0C00 0400 0104 0000 2C0100 A8 0200", "D00000FFFF0300 0600 0000 7856 3412"),
        ];
        let (mut driver, plc) = connect(&script, None).await;
        let mut expected = vec![false; 20];
        for i in [0, 15, 17] {
            expected[i] = true;
        }
        assert_eq!(driver.read_bits("X10", 20).await.unwrap(), expected);
        assert_eq!(driver.read_string("D400", 3).await.unwrap(), "HELLO");
        assert_eq!(driver.read_dwords("D300", 1).await.unwrap(), [0x12345678]);
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn large_requests_are_split() {
        let block = |n: usize| format!("D00000FFFF0300 {:02X}{:02X} 0000 {}", (n * 2 + 2) & 0xFF, (n * 2 + 2) >> 8, "0100".repeat(n));
        let (first, second) = (block(960), block(40));
        let script = [
            ("500000FFFF0300 0C00 0400 0104 0000 000000 A8 C003", first.as_str()),
            ("500000FFFF0300 0C00 0400 0104 0000 C00300 A8 2800", second.as_str()),
        ];
        let (mut driver, plc) = connect(&script, None).await;
        assert_eq!(driver.read_words("D0", 1000).await.unwrap(), vec![1; 1000]);
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn end_code_is_reported_and_connection_stays_usable() {
        let script = [
            (
                "500000FFFF0300 0C00 0400 0104 0000 1F4E00 A8 0200",
                "D00000FFFF0300 0B00 56C0 00FFFF0300 0104 0000",
            ),
            ("500000FFFF0300 0C00 0400 0104 0000 640000 A8 0100", "D00000FFFF0300 0400 0000 0700"),
        ];
        let (mut driver, plc) = connect(&script, None).await;
        match driver.read_words("D19999", 2).await {
            Err(Error::PlcResponse(message)) => assert_eq!(message, "PLC returned error code: 0xC056"),
            other => panic!("unexpected: {other:?}"),
        }
        assert_eq!(driver.read_words("D100", 1).await.unwrap(), [7]);
        plc.await.unwrap();
    }

    #[test]
    fn existing_config_files_are_accepted() {
        let config = AppConfig::<MelsecConnectionConfig>::from_yaml(include_str!("../res/config.yml")).unwrap();
        assert_eq!(config.plc.connection.endpoint(), ("192.168.1.5", 1050));
        assert_eq!(config.plc.connection.subcommand(), SUBCOMMAND_WORD);
        assert_eq!(config.plc.time_sync.unwrap().year.device, "D1000");
        let yaml = "{api: {host: 0.0.0.0, port: 8080, cors_enabled: true}, server: {port: 8000}, plc: {
            protocol: tcp, connection: {host: h, port: 1, plc_type: iQ-L, note: x}}}";
        let config = AppConfig::<MelsecConnectionConfig>::from_yaml(yaml).unwrap();
        assert_eq!(config.plc.connection.subcommand(), SUBCOMMAND_WORD_IQ);
        assert_eq!(config.plc.connection.windows_clock(), WindowsClock::Local);
    }
}
