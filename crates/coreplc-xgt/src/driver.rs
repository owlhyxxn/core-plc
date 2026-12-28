use crate::address::DeviceAddress;
use coreplc::bits::{pack_bytes, split_bit_write, unpack_bytes, BitWrite};
use coreplc::driver::bytes_to_string;
use coreplc::net::PlcStream;
use coreplc::{async_trait, ConnectionConfig, Error, PlcDriver, Result};
use serde::Deserialize;
use std::time::Duration;

const COMPANY_ID: &[u8; 10] = b"LSIS-XGT\0\0";
const HEADER_LEN: usize = 20;
const CPU_INFO: u8 = 0xA0;
const FROM_CLIENT: u8 = 0x33;
const FROM_SERVER: u8 = 0x11;

const CMD_READ: u16 = 0x0054;
const CMD_WRITE: u16 = 0x0058;
const TYPE_BIT: u16 = 0x0000;
const TYPE_CONTINUOUS: u16 = 0x0014;

const MAX_BLOCK_BYTES: usize = 448;
const MAX_BIT_BLOCKS: usize = 16;
const MAX_RESPONSE_BODY: usize = 2048;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct XgtConnectionConfig {
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub hex_bit_address: bool,
}

fn default_port() -> u16 {
    2004
}

impl ConnectionConfig for XgtConnectionConfig {
    fn protocol(&self) -> &'static str {
        "XGT"
    }

    fn endpoint(&self) -> (&str, u16) {
        (&self.host, self.port)
    }

    fn driver(&self, timeout: Duration) -> Result<Box<dyn PlcDriver>> {
        Ok(Box::new(XgtDriver::new(self.clone(), timeout)))
    }
}

pub struct XgtDriver {
    config: XgtConnectionConfig,
    timeout: Duration,
    stream: Option<PlcStream>,
    invoke_id: u16,
}

impl XgtDriver {
    pub fn new(config: XgtConnectionConfig, timeout: Duration) -> Self {
        Self { config, timeout, stream: None, invoke_id: 0 }
    }

    async fn request(&mut self, command: u16, data_type: u16, blocks: usize, params: &[u8]) -> Result<Vec<u8>> {
        let stream = self
            .stream
            .as_mut()
            .ok_or_else(|| Error::Connection("PLC is not connected".to_string()))?;
        self.invoke_id = self.invoke_id.wrapping_add(1);

        let mut body = Vec::with_capacity(8 + params.len());
        body.extend(command.to_le_bytes());
        body.extend(data_type.to_le_bytes());
        body.extend([0, 0]);
        body.extend((blocks as u16).to_le_bytes());
        body.extend(params);
        stream.send(&build_frame(self.invoke_id, &body)).await?;

        let header = stream.recv(HEADER_LEN).await?;
        let invoke_id = u16::from_le_bytes([header[14], header[15]]);
        let length = usize::from(u16::from_le_bytes([header[16], header[17]]));
        if &header[..8] != b"LSIS-XGT"
            || header[13] != FROM_SERVER
            || invoke_id != self.invoke_id
            || !(10..=MAX_RESPONSE_BODY).contains(&length)
        {
            return Err(Error::PlcCommunication(format!("Unexpected XGT response header: {:02X?}", header)));
        }

        let body = stream.recv(length).await?;
        let field = |i: usize| u16::from_le_bytes([body[i], body[i + 1]]);
        if field(0) != command + 1 {
            return Err(Error::PlcCommunication(format!("Unexpected XGT response command: 0x{:04X}", field(0))));
        }
        if field(6) != 0 {
            return Err(Error::PlcResponse(format!(
                "PLC returned error code: 0x{:04X} ({})",
                field(8),
                describe_error(field(8))
            )));
        }
        Ok(body[10..].to_vec())
    }

    async fn read_bytes(&mut self, address: &DeviceAddress, count: usize) -> Result<Vec<u8>> {
        let mut bytes = Vec::with_capacity(count);
        while bytes.len() < count {
            let n = (count - bytes.len()).min(MAX_BLOCK_BYTES);
            let mut params = variable(&address.byte_variable(bytes.len()));
            params.extend((n as u16).to_le_bytes());
            let data = self.request(CMD_READ, TYPE_CONTINUOUS, 1, &params).await?;
            bytes.extend(take_block(&mut data.as_slice(), n)?);
        }
        Ok(bytes)
    }

    async fn write_bytes(&mut self, address: &DeviceAddress, offset: usize, bytes: &[u8]) -> Result<()> {
        for (i, chunk) in bytes.chunks(MAX_BLOCK_BYTES).enumerate() {
            let mut params = variable(&address.byte_variable(offset + i * MAX_BLOCK_BYTES));
            params.extend((chunk.len() as u16).to_le_bytes());
            params.extend(chunk);
            self.request(CMD_WRITE, TYPE_CONTINUOUS, 1, &params).await?;
        }
        Ok(())
    }

    async fn read_contacts(&mut self, address: &DeviceAddress, count: usize) -> Result<Vec<bool>> {
        let numbers: Vec<usize> = (0..count).map(|i| address.word as usize + i).collect();
        let mut bits = Vec::with_capacity(count);
        for chunk in numbers.chunks(MAX_BIT_BLOCKS) {
            let params: Vec<u8> = chunk
                .iter()
                .flat_map(|n| variable(&format!("%{}X{}", address.area, n)))
                .collect();
            let data = self.request(CMD_READ, TYPE_BIT, chunk.len(), &params).await?;
            let mut data = data.as_slice();
            for _ in chunk {
                bits.push(take_block(&mut data, 1)?[0] & 1 != 0);
            }
        }
        Ok(bits)
    }
}

#[async_trait]
impl PlcDriver for XgtDriver {
    async fn connect(&mut self) -> Result<()> {
        self.stream = Some(PlcStream::connect(&self.config.host, self.config.port, self.timeout).await?);
        Ok(())
    }

    async fn disconnect(&mut self) {
        self.stream = None;
    }

    async fn read_words(&mut self, device: &str, count: usize) -> Result<Vec<u16>> {
        let address = DeviceAddress::parse_word(device)?;
        let bytes = self.read_bytes(&address, count * 2).await?;
        Ok(bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect())
    }

    async fn write_words(&mut self, device: &str, values: &[u16]) -> Result<()> {
        let address = DeviceAddress::parse_word(device)?;
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.write_bytes(&address, 0, &bytes).await
    }

    async fn read_bits(&mut self, device: &str, count: usize) -> Result<Vec<bool>> {
        let address = DeviceAddress::parse(device)?;
        if address.is_timer_counter() {
            return self.read_contacts(&address, count).await;
        }
        let first_bit = usize::from(address.bit.unwrap_or(0));
        let words = (first_bit + count).div_ceil(16);
        let bytes = self.read_bytes(&address, words * 2).await?;
        Ok(unpack_bytes(&bytes, first_bit, count))
    }

    async fn write_bits(&mut self, device: &str, values: &[bool]) -> Result<()> {
        let address = DeviceAddress::parse(device)?;
        if !matches!(address.area, 'P' | 'M' | 'L' | 'K') {
            return Err(Error::InvalidRequest(format!(
                "Bit write is supported only for P, M, L, K: {}",
                device
            )));
        }

        let first_bit = usize::from(address.bit.unwrap_or(0));
        for step in split_bit_write(first_bit, values, 16) {
            match step {
                BitWrite::Partial { unit, bit, values } => {
                    let hex_bit = self.config.hex_bit_address;
                    let mut params: Vec<u8> = (0..values.len())
                        .flat_map(|i| variable(&address.bit_variable(unit * 16 + bit + i, hex_bit)))
                        .collect();
                    params.extend(values.iter().flat_map(|&on| [1, 0, u8::from(on)]));
                    self.request(CMD_WRITE, TYPE_BIT, values.len(), &params).await?;
                }
                BitWrite::Full { unit, values } => {
                    self.write_bytes(&address, unit * 2, &pack_bytes(values)).await?;
                }
            }
        }
        Ok(())
    }

    async fn read_string(&mut self, device: &str, count: usize) -> Result<String> {
        let address = DeviceAddress::parse_word(device)?;
        Ok(bytes_to_string(&self.read_bytes(&address, count * 2).await?))
    }
}

fn build_frame(invoke_id: u16, body: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(HEADER_LEN + body.len());
    frame.extend(COMPANY_ID);
    frame.extend([0, 0]);
    frame.push(CPU_INFO);
    frame.push(FROM_CLIENT);
    frame.extend(invoke_id.to_le_bytes());
    frame.extend((body.len() as u16).to_le_bytes());
    frame.push(0);
    frame.push(frame.iter().fold(0u8, |sum, &b| sum.wrapping_add(b)));
    frame.extend(body);
    frame
}

fn variable(name: &str) -> Vec<u8> {
    let mut block = (name.len() as u16).to_le_bytes().to_vec();
    block.extend(name.as_bytes());
    block
}

fn take_block<'a>(data: &mut &'a [u8], expected: usize) -> Result<&'a [u8]> {
    let rest = *data;
    if rest.len() < 2 + expected || usize::from(u16::from_le_bytes([rest[0], rest[1]])) != expected {
        return Err(Error::PlcCommunication(format!(
            "Unexpected XGT data block, expected {} bytes: {:02X?}",
            expected,
            &rest[..rest.len().min(16)]
        )));
    }
    let (block, rest) = rest[2..].split_at(expected);
    *data = rest;
    Ok(block)
}

fn describe_error(code: u16) -> &'static str {
    match code {
        0x0001 => "too many blocks (max 16)",
        0x0002 => "data type error",
        0x0003 => "device not supported by this PLC",
        0x0004 => "device address is out of range",
        0x0005 | 0x0006 => "data is too long",
        0x0075 => "invalid company ID",
        0x0076 => "invalid frame length or checksum",
        0x0077 => "invalid command",
        _ => "see the XGT FEnet manual",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coreplc::testing::{hex, scripted_plc};
    use tokio::task::JoinHandle;

    async fn driver(script: Vec<(Vec<u8>, Vec<u8>)>, invoke_id: u16) -> (XgtDriver, JoinHandle<()>) {
        let (port, plc) = scripted_plc(script).await;
        let config = XgtConnectionConfig { host: "127.0.0.1".into(), port, hex_bit_address: false };
        let mut driver = XgtDriver::new(config, Duration::from_secs(2));
        driver.connect().await.unwrap();
        driver.invoke_id = invoke_id;
        (driver, plc)
    }

    fn response(invoke_id: u16, body: &str) -> Vec<u8> {
        let mut frame = build_frame(invoke_id, &hex(body));
        frame[13] = FROM_SERVER;
        frame
    }

    #[tokio::test]
    async fn matches_ls_manual_examples() {
        let individual_read = "4C5349532D5847540000 0000 A0 33 0000 0E00 00 3C 5400 0200 0000 0100 0400 254D5730";
        assert_eq!(
            build_frame(0, &hex("5400 0200 0000 0100 0400 254D5730")),
            hex(individual_read)
        );

        let (mut driver, plc) = driver(
            vec![(
                hex("4C5349532D5847540000 0000 A0 33 0001 1000 00 3F 5400 1400 0000 0100 0400 254D4230 0200"),
                hex("4C5349532D5847540000 0208 A0 11 0001 0E00 01 26 5500 1400 0000 0000 0100 0200 0000"),
            )],
            0x00FF,
        )
        .await;
        assert_eq!(driver.read_words("M0", 1).await.unwrap(), [0]);
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn splits_large_reads() {
        let mut first = hex("5500 1400 0000 0000 0100 C001");
        first.extend((0..224u16).flat_map(|v| v.to_le_bytes()));
        let mut first_frame = build_frame(1, &first);
        first_frame[13] = FROM_SERVER;
        let (mut driver, plc) = driver(
            vec![
                (build_frame(1, &hex("5400 1400 0000 0100 0600 254442323030 C001")), first_frame),
                (
                    build_frame(2, &hex("5400 1400 0000 0100 0600 254442363438 0200")),
                    response(2, "5500 1400 0000 0000 0100 0200 E000"),
                ),
            ],
            0,
        )
        .await;
        let expected: Vec<u16> = (0..225).collect();
        assert_eq!(driver.read_words("D100", 225).await.unwrap(), expected);
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn writes_bits_individually() {
        let (mut driver, plc) = driver(
            vec![(
                build_frame(1, &hex("5800 0000 0000 0200 0700 254D5832373636 0700 254D5832373637 0100 01 0100 00")),
                response(1, "5900 0000 0000 0000 0200"),
            )],
            0,
        )
        .await;
        driver.write_bits("M172.E", &[true, false]).await.unwrap();
        plc.await.unwrap();

        assert!(matches!(driver.write_bits("D0.0", &[true]).await, Err(Error::InvalidRequest(_))));
    }

    #[tokio::test]
    async fn reports_plc_error_without_dropping_connection() {
        let (mut driver, plc) = driver(
            vec![(
                build_frame(1, &hex("5400 1400 0000 0100 0400 25444230 0200")),
                response(1, "5500 1400 0000 FFFF 0400"),
            )],
            0,
        )
        .await;
        match driver.read_words("D0", 1).await {
            Err(Error::PlcResponse(message)) => assert!(message.contains("0x0004"), "{message}"),
            other => panic!("unexpected: {other:?}"),
        }
        plc.await.unwrap();
    }

    #[test]
    fn sample_config_is_valid() {
        let config = coreplc::AppConfig::<XgtConnectionConfig>::from_yaml(include_str!("../res/config.yml")).unwrap();
        assert_eq!(config.plc.connection.port, 2004);
        assert!(!config.plc.connection.hex_bit_address);
    }
}
