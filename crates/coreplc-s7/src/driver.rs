use crate::address::{Area, Kind, S7Address};
use coreplc::bits::{pack_bytes, split_bit_write, unpack_bytes, BitWrite};
use coreplc::driver::bytes_to_string;
use coreplc::net::PlcStream;
use coreplc::{async_trait, ConnectionConfig, Error, PlcDriver, Result};
use serde::Deserialize;
use std::time::Duration;

const FUNC_READ: u8 = 0x04;
const FUNC_WRITE: u8 = 0x05;
const FUNC_SETUP: u8 = 0xF0;
const REQUESTED_PDU: u16 = 480;
const MIN_PDU: usize = 112;
const READ_OVERHEAD: usize = 18;
const WRITE_OVERHEAD: usize = 35;
const ITEM_OK: u8 = 0xFF;

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionType {
    #[default]
    Pg = 1,
    Op = 2,
    Basic = 3,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct S7ConnectionConfig {
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub rack: u8,
    #[serde(default = "default_slot")]
    pub slot: u8,
    #[serde(default)]
    pub connection_type: ConnectionType,
}

fn default_port() -> u16 {
    102
}

fn default_slot() -> u8 {
    1
}

impl ConnectionConfig for S7ConnectionConfig {
    fn protocol(&self) -> &'static str {
        "S7"
    }

    fn endpoint(&self) -> (&str, u16) {
        (&self.host, self.port)
    }

    fn driver(&self, timeout: Duration) -> Result<Box<dyn PlcDriver>> {
        Ok(Box::new(S7Driver::new(self.clone(), timeout)))
    }
}

pub struct S7Driver {
    config: S7ConnectionConfig,
    timeout: Duration,
    stream: Option<PlcStream>,
    sequence: u16,
    pdu_size: usize,
}

impl S7Driver {
    pub fn new(config: S7ConnectionConfig, timeout: Duration) -> Self {
        Self { config, timeout, stream: None, sequence: 0, pdu_size: 0 }
    }

    async fn open_transport(&self, stream: &mut PlcStream) -> Result<()> {
        let S7ConnectionConfig { rack, slot, connection_type, .. } = self.config;
        if rack > 7 || slot > 31 {
            return Err(Error::Config(format!("Invalid rack/slot: {}/{} (max 7/31)", rack, slot)));
        }
        let request = [
            0x11, 0xE0, 0x00, 0x00, 0x00, 0x01, 0x00,
            0xC1, 0x02, 0x01, 0x00,
            0xC2, 0x02, connection_type as u8, rack << 5 | slot,
            0xC0, 0x01, 0x0A,
        ];
        stream.send(&tpkt(&request)).await?;
        let response = recv_tpkt(stream).await.map_err(|e| {
            Error::Connection(format!("S7 connection refused, check rack/slot and free connections: {}", e))
        })?;
        if response.get(1) != Some(&0xD0) {
            return Err(Error::Connection(format!(
                "S7 connection refused, check rack/slot: {:02X?}",
                response
            )));
        }
        Ok(())
    }

    async fn request(&mut self, params: &[u8], data: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
        let stream = self
            .stream
            .as_mut()
            .ok_or_else(|| Error::Connection("PLC is not connected".to_string()))?;
        self.sequence = self.sequence.wrapping_add(1);

        let mut frame = vec![0x02, 0xF0, 0x80];
        frame.extend([0x32, 0x01, 0x00, 0x00]);
        frame.extend(self.sequence.to_be_bytes());
        frame.extend((params.len() as u16).to_be_bytes());
        frame.extend((data.len() as u16).to_be_bytes());
        frame.extend(params);
        frame.extend(data);
        stream.send(&tpkt(&frame)).await?;

        let pdu = recv_pdu(stream).await?;
        let unexpected =
            || Error::PlcCommunication(format!("Unexpected S7 response: {:02X?}", &pdu[..pdu.len().min(24)]));
        if pdu.len() < 12
            || pdu[0] != 0x32
            || !matches!(pdu[1], 0x02 | 0x03)
            || pdu[4..6] != self.sequence.to_be_bytes()
        {
            return Err(unexpected());
        }
        let code = u16::from_be_bytes([pdu[10], pdu[11]]);
        if code != 0 {
            return Err(Error::PlcResponse(format!(
                "PLC returned error code: 0x{:04X} ({})",
                code,
                describe_header_error(code)
            )));
        }
        let params_len = usize::from(u16::from_be_bytes([pdu[6], pdu[7]]));
        let data_len = usize::from(u16::from_be_bytes([pdu[8], pdu[9]]));
        if pdu.len() != 12 + params_len + data_len || pdu.get(12) != Some(&params[0]) {
            return Err(unexpected());
        }
        let data = pdu[12 + params_len..].to_vec();
        Ok((pdu[12..12 + params_len].to_vec(), data))
    }

    fn max_block(&self, overhead: usize) -> usize {
        self.pdu_size.saturating_sub(overhead).max(4) / 4 * 4
    }

    async fn read_bytes(&mut self, address: &S7Address, len: usize) -> Result<Vec<u8>> {
        address.check_range(len)?;
        let max = self.max_block(READ_OVERHEAD);
        let mut bytes = Vec::with_capacity(len);
        while bytes.len() < len {
            let n = (len - bytes.len()).min(max);
            let mut params = vec![FUNC_READ, 1];
            params.extend(item(address.area, false, (address.byte + bytes.len()) * 8, n));
            let (_, data) = self.request(&params, &[]).await?;
            check_item(data.first())?;
            if data.len() < 4 + n || usize::from(u16::from_be_bytes([data[2], data[3]])) != n * 8 {
                return Err(Error::PlcCommunication(format!(
                    "Unexpected S7 data length, expected {} bytes: {:02X?}",
                    n,
                    &data[..data.len().min(16)]
                )));
            }
            bytes.extend(&data[4..4 + n]);
        }
        Ok(bytes)
    }

    async fn write_bytes(&mut self, address: &S7Address, offset: usize, bytes: &[u8]) -> Result<()> {
        address.check_range(offset + bytes.len())?;
        let max = self.max_block(WRITE_OVERHEAD);
        for (i, chunk) in bytes.chunks(max).enumerate() {
            let start = (address.byte + offset + i * max) * 8;
            let mut params = vec![FUNC_WRITE, 1];
            params.extend(item(address.area, false, start, chunk.len()));
            let mut data = vec![0x00, 0x04];
            data.extend((chunk.len() as u16 * 8).to_be_bytes());
            data.extend(chunk);
            let (_, response) = self.request(&params, &data).await?;
            check_item(response.first())?;
        }
        Ok(())
    }

    async fn write_bit(&mut self, area: Area, bit_address: usize, on: bool) -> Result<()> {
        let mut params = vec![FUNC_WRITE, 1];
        params.extend(item(area, true, bit_address, 1));
        let data = [0x00, 0x03, 0x00, 0x01, u8::from(on)];
        let (_, response) = self.request(&params, &data).await?;
        check_item(response.first())
    }
}

#[async_trait]
impl PlcDriver for S7Driver {
    async fn connect(&mut self) -> Result<()> {
        self.stream = None;
        let mut stream = PlcStream::connect(&self.config.host, self.config.port, self.timeout).await?;
        self.open_transport(&mut stream).await?;
        self.stream = Some(stream);

        let mut setup = vec![FUNC_SETUP, 0, 0, 1, 0, 1];
        setup.extend(REQUESTED_PDU.to_be_bytes());
        let (params, _) = self.request(&setup, &[]).await?;
        let pdu_size = match params[..] {
            [_, _, _, _, _, _, high, low] => usize::from(u16::from_be_bytes([high, low])),
            _ => 0,
        };
        if pdu_size < MIN_PDU {
            return Err(Error::Connection(format!("Invalid S7 setup response: {:02X?}", params)));
        }
        self.pdu_size = pdu_size;
        Ok(())
    }

    async fn disconnect(&mut self) {
        self.stream = None;
    }

    async fn read_words(&mut self, device: &str, count: usize) -> Result<Vec<u16>> {
        let address = parse_as(device, Kind::Word)?;
        let bytes = self.read_bytes(&address, count * 2).await?;
        Ok(bytes.chunks_exact(2).map(|b| u16::from_be_bytes([b[0], b[1]])).collect())
    }

    async fn write_words(&mut self, device: &str, values: &[u16]) -> Result<()> {
        let address = parse_as(device, Kind::Word)?;
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_be_bytes()).collect();
        self.write_bytes(&address, 0, &bytes).await
    }

    async fn read_dwords(&mut self, device: &str, count: usize) -> Result<Vec<u32>> {
        let address = parse_as(device, Kind::Dword)?;
        let bytes = self.read_bytes(&address, count * 4).await?;
        Ok(bytes
            .chunks_exact(4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
            .collect())
    }

    async fn write_dwords(&mut self, device: &str, values: &[u32]) -> Result<()> {
        let address = parse_as(device, Kind::Dword)?;
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_be_bytes()).collect();
        self.write_bytes(&address, 0, &bytes).await
    }

    async fn read_bits(&mut self, device: &str, count: usize) -> Result<Vec<bool>> {
        let (address, bit) = parse_bit(device)?;
        let bytes = self.read_bytes(&address, (bit + count).div_ceil(8)).await?;
        Ok(unpack_bytes(&bytes, bit, count))
    }

    async fn write_bits(&mut self, device: &str, values: &[bool]) -> Result<()> {
        let (address, bit) = parse_bit(device)?;
        address.check_range((bit + values.len()).div_ceil(8))?;
        for step in split_bit_write(bit, values, 8) {
            match step {
                BitWrite::Partial { unit, bit, values } => {
                    let start = (address.byte + unit) * 8 + bit;
                    for (i, &on) in values.iter().enumerate() {
                        self.write_bit(address.area, start + i, on).await?;
                    }
                }
                BitWrite::Full { unit, values } => {
                    self.write_bytes(&address, unit, &pack_bytes(values)).await?;
                }
            }
        }
        Ok(())
    }

    async fn read_string(&mut self, device: &str, count: usize) -> Result<String> {
        let mut address = S7Address::parse(device)?;
        let mut len = count * 2;
        match address.kind {
            Kind::Byte => {}
            Kind::String => {
                let header = self.read_bytes(&address, 2).await?;
                let (max, current) = (usize::from(header[0]), usize::from(header[1]));
                if max > 254 || current > max {
                    return Err(Error::PlcResponse(format!(
                        "Not a valid S7 STRING at {}: max length {}, current length {}",
                        device, max, current
                    )));
                }
                address.byte += 2;
                len = len.min(current);
            }
            _ => {
                return Err(Error::InvalidRequest(format!(
                    "String access needs an address like DB1.STRING10 or DB1.DBB10: {}",
                    device
                )))
            }
        }
        Ok(bytes_to_string(&self.read_bytes(&address, len).await?))
    }
}

fn parse_as(device: &str, kind: Kind) -> Result<S7Address> {
    let address = S7Address::parse(device)?;
    if address.kind != kind {
        let example = if kind == Kind::Word { "DB1.DBW10 or MW10" } else { "DB1.DBD10 or MD10" };
        return Err(Error::InvalidRequest(format!("This request needs an address like {}: {}", example, device)));
    }
    Ok(address)
}

fn parse_bit(device: &str) -> Result<(S7Address, usize)> {
    let address = S7Address::parse(device)?;
    match address.kind {
        Kind::Bit(bit) => Ok((address, usize::from(bit))),
        _ => Err(Error::InvalidRequest(format!(
            "Bit access needs an address like DB1.DBX10.3 or M10.3: {}",
            device
        ))),
    }
}

fn item(area: Area, bit: bool, bit_address: usize, count: usize) -> [u8; 12] {
    let (area, db) = match area {
        Area::Input => (0x81, 0),
        Area::Output => (0x82, 0),
        Area::Memory => (0x83, 0),
        Area::Db(number) => (0x84, number),
    };
    let [count_h, count_l] = (count as u16).to_be_bytes();
    let [db_h, db_l] = db.to_be_bytes();
    let [_, a2, a1, a0] = (bit_address as u32).to_be_bytes();
    let transport = if bit { 0x01 } else { 0x02 };
    [0x12, 0x0A, 0x10, transport, count_h, count_l, db_h, db_l, area, a2, a1, a0]
}

fn tpkt(payload: &[u8]) -> Vec<u8> {
    let mut frame = vec![0x03, 0x00];
    frame.extend((payload.len() as u16 + 4).to_be_bytes());
    frame.extend(payload);
    frame
}

async fn recv_tpkt(stream: &mut PlcStream) -> Result<Vec<u8>> {
    let header = stream.recv(4).await?;
    let length = usize::from(u16::from_be_bytes([header[2], header[3]]));
    if header[0] != 0x03 || length < 7 {
        return Err(Error::PlcCommunication(format!("Unexpected TPKT header: {:02X?}", header)));
    }
    stream.recv(length - 4).await
}

async fn recv_pdu(stream: &mut PlcStream) -> Result<Vec<u8>> {
    let mut pdu = Vec::new();
    loop {
        let packet = recv_tpkt(stream).await?;
        if packet[0] != 0x02 || packet[1] != 0xF0 {
            return Err(Error::PlcCommunication(format!(
                "Unexpected COTP packet: {:02X?}",
                &packet[..packet.len().min(16)]
            )));
        }
        pdu.extend(&packet[3..]);
        if packet[2] & 0x80 != 0 {
            return Ok(pdu);
        }
        if pdu.len() > usize::from(u16::MAX) {
            return Err(Error::PlcCommunication("S7 response is too long".to_string()));
        }
    }
}

fn check_item(code: Option<&u8>) -> Result<()> {
    match code {
        Some(&ITEM_OK) => Ok(()),
        Some(&code) => Err(Error::PlcResponse(format!(
            "PLC returned item error code: 0x{:02X} ({})",
            code,
            describe_item_error(code)
        ))),
        None => Err(Error::PlcCommunication("S7 response has no item data".to_string())),
    }
}

fn describe_item_error(code: u8) -> &'static str {
    match code {
        0x01 => "hardware fault",
        0x03 => "access denied, check PUT/GET permission and protection level",
        0x05 => "address is out of range",
        0x06 => "data type not supported",
        0x07 => "data type inconsistent",
        0x0A => "DB does not exist, or it uses optimized block access",
        _ => "unknown",
    }
}

fn describe_header_error(code: u16) -> &'static str {
    match code {
        0x8104 => "function not available, check PUT/GET permission and protection level",
        0x8500 => "request is larger than the PDU size",
        0xD241 => "PLC password required, not supported",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coreplc::testing::{hex, scripted_plc};
    use tokio::task::JoinHandle;

    const CONNECT: &str = "03000016 11E00000000100 C1020100 C2020101 C0010A";
    const CONFIRM: &str = "03000016 11D00001000100 C0010A C1020100 C2020101";

    fn request(sequence: u16, params: &str, data: &str) -> Vec<u8> {
        frame(&[0x32, 0x01, 0, 0], sequence, params, data, &[])
    }

    fn response(sequence: u16, params: &str, data: &str) -> Vec<u8> {
        frame(&[0x32, 0x03, 0, 0], sequence, params, data, &[0, 0])
    }

    fn frame(head: &[u8], sequence: u16, params: &str, data: &str, error: &[u8]) -> Vec<u8> {
        let (params, data) = (hex(params), hex(data));
        let mut payload = vec![0x02, 0xF0, 0x80];
        payload.extend(head);
        payload.extend(sequence.to_be_bytes());
        payload.extend((params.len() as u16).to_be_bytes());
        payload.extend((data.len() as u16).to_be_bytes());
        payload.extend(error);
        payload.extend(params);
        payload.extend(data);
        tpkt(&payload)
    }

    async fn driver(script: Vec<(Vec<u8>, Vec<u8>)>) -> (S7Driver, JoinHandle<()>) {
        let mut full = vec![
            (hex(CONNECT), hex(CONFIRM)),
            (request(1, "F000 0001 0001 01E0", ""), response(1, "F000 0001 0001 00F0", "")),
        ];
        full.extend(script);
        let (port, plc) = scripted_plc(full).await;
        let config = coreplc::AppConfig::<S7ConnectionConfig>::from_yaml(include_str!("../res/config.yml")).unwrap();
        let connection = S7ConnectionConfig { host: "127.0.0.1".into(), port, ..config.plc.connection };
        let mut driver = S7Driver::new(connection, Duration::from_secs(2));
        driver.connect().await.unwrap();
        (driver, plc)
    }

    #[tokio::test]
    async fn reads_words_as_big_endian() {
        let (mut driver, plc) = driver(vec![(
            request(2, "0401 120A1002 0004 0001 84 000050", ""),
            response(2, "0401", "FF040020 1234 ABCD"),
        )])
        .await;
        assert_eq!(driver.read_words("DB1.DBW10", 2).await.unwrap(), [0x1234, 0xABCD]);
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn splits_reads_by_negotiated_pdu() {
        let (mut driver, plc) = driver(vec![
            (
                request(2, "0401 120A1002 00DC 0000 83 000000", ""),
                response(2, "0401", &format!("FF0406E0 {}", "0001".repeat(110))),
            ),
            (
                request(3, "0401 120A1002 0002 0000 83 0006E0", ""),
                response(3, "0401", "FF040010 0002"),
            ),
        ])
        .await;
        let mut expected = vec![1u16; 110];
        expected.push(2);
        assert_eq!(driver.read_words("MW0", 111).await.unwrap(), expected);
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn writes_dwords_and_bits() {
        let (mut driver, plc) = driver(vec![
            (
                request(2, "0501 120A1002 0004 0001 84 000020", "00040020 12345678"),
                response(2, "0501", "FF"),
            ),
            (
                request(3, "0501 120A1001 0001 0001 84 000007", "00030001 01"),
                response(3, "0501", "FF"),
            ),
            (
                request(4, "0501 120A1002 0001 0001 84 000008", "00040008 FF"),
                response(4, "0501", "FF"),
            ),
        ])
        .await;
        driver.write_dwords("DB1.DBD4", &[0x1234_5678]).await.unwrap();
        driver.write_bits("DB1.DBX0.7", &[true; 9]).await.unwrap();
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn reads_s7_string_by_current_length() {
        let (mut driver, plc) = driver(vec![
            (
                request(2, "0401 120A1002 0002 0001 84 000050", ""),
                response(2, "0401", "FF040010 1403"),
            ),
            (
                request(3, "0401 120A1002 0003 0001 84 000060", ""),
                response(3, "0401", "FF040018 414243"),
            ),
        ])
        .await;
        assert_eq!(driver.read_string("DB1.STRING10", 10).await.unwrap(), "ABC");
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn reports_plc_errors() {
        let (mut driver, plc) = driver(vec![
            (
                request(2, "0401 120A1002 0002 0009 84 000000", ""),
                response(2, "0401", "0A000000"),
            ),
            (
                request(3, "0401 120A1002 0002 0001 84 000000", ""),
                frame(&[0x32, 0x02, 0, 0], 3, "", "", &[0x81, 0x04]),
            ),
        ])
        .await;
        for (device, expected) in [("DB9.DBW0", "0x0A"), ("DB1.DBW0", "0x8104")] {
            match driver.read_words(device, 1).await {
                Err(Error::PlcResponse(message)) => assert!(message.contains(expected), "{message}"),
                other => panic!("unexpected: {other:?}"),
            }
        }
        plc.await.unwrap();

        for result in [
            driver.read_words("DB1.DBD0", 1).await.map(|_| ()),
            driver.read_dwords("MW0", 1).await.map(|_| ()),
            driver.read_bits("MW0", 1).await.map(|_| ()),
            driver.read_string("MW0", 1).await.map(|_| ()),
        ] {
            assert!(matches!(result, Err(Error::InvalidRequest(_))));
        }
    }
}
