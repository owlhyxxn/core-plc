use crate::cip::{self, describe_status, type_name};
use crate::tag::Tag;
use coreplc::bits::unpack_bytes;
use coreplc::driver::bytes_to_string;
use coreplc::net::PlcStream;
use coreplc::{async_trait, ConnectionConfig, Error, PlcDriver, Result};
use serde::Deserialize;
use std::time::Duration;

const REGISTER_SESSION: u16 = 0x65;
const SEND_RR_DATA: u16 = 0x6F;
const HEADER_LEN: usize = 24;
const MAX_BODY: usize = 4096;

const READ_TAG: u8 = 0x4C;
const WRITE_TAG: u8 = 0x4D;
const UNCONNECTED_SEND: u8 = 0x52;
const ITEM_UNCONNECTED: u16 = 0x00B2;

const MAX_MESSAGE: usize = 480;
const MAX_DATA: usize = 400;
const FIRST_READ: usize = MAX_DATA / 8;

const WORD_TYPES: &[u16] = &[cip::INT, cip::UINT, cip::WORD];
const DWORD_TYPES: &[u16] = &[cip::DINT, cip::UDINT, cip::REAL, cip::DWORD];
const LOGIX_STRING: u16 = 0x0FCE;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EipConnectionConfig {
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub slot: Option<u8>,
}

fn default_port() -> u16 {
    44818
}

impl ConnectionConfig for EipConnectionConfig {
    fn protocol(&self) -> &'static str {
        "EtherNet/IP"
    }

    fn endpoint(&self) -> (&str, u16) {
        (&self.host, self.port)
    }

    fn driver(&self, timeout: Duration) -> Result<Box<dyn PlcDriver>> {
        Ok(Box::new(EipDriver::new(self.clone(), timeout)))
    }
}

struct TagData {
    type_code: u16,
    handle: u16,
    bytes: Vec<u8>,
}

pub struct EipDriver {
    config: EipConnectionConfig,
    timeout: Duration,
    stream: Option<PlcStream>,
    session: u32,
    context: u64,
}

impl EipDriver {
    pub fn new(config: EipConnectionConfig, timeout: Duration) -> Self {
        Self { config, timeout, stream: None, session: 0, context: 0 }
    }

    async fn encapsulated(&mut self, command: u16, body: &[u8]) -> Result<(u32, Vec<u8>)> {
        let stream = self
            .stream
            .as_mut()
            .ok_or_else(|| Error::Connection("PLC is not connected".to_string()))?;
        self.context = self.context.wrapping_add(1);

        let mut frame = Vec::with_capacity(HEADER_LEN + body.len());
        frame.extend(command.to_le_bytes());
        frame.extend((body.len() as u16).to_le_bytes());
        frame.extend(self.session.to_le_bytes());
        frame.extend([0; 4]);
        frame.extend(self.context.to_le_bytes());
        frame.extend([0; 4]);
        frame.extend(body);
        stream.send(&frame).await?;

        let header = stream.recv(HEADER_LEN).await?;
        let length = usize::from(u16::from_le_bytes([header[2], header[3]]));
        if header[..2] != command.to_le_bytes() || header[12..20] != self.context.to_le_bytes() || length > MAX_BODY {
            return Err(Error::PlcCommunication(format!("Unexpected EtherNet/IP header: {:02X?}", header)));
        }
        let body = stream.recv(length).await?;
        let status = u32::from_le_bytes([header[8], header[9], header[10], header[11]]);
        if status != 0 {
            return Err(Error::PlcCommunication(format!("EtherNet/IP error status: 0x{:04X}", status)));
        }
        let session = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
        Ok((session, body))
    }

    async fn service(&mut self, service: u8, tag: &Tag, payload: &[u8]) -> Result<Vec<u8>> {
        let path = tag.path();
        let mut message = vec![service, (path.len() / 2) as u8];
        message.extend(path);
        message.extend(payload);
        if message.len() > MAX_MESSAGE {
            return Err(Error::InvalidRequest("Tag name is too long".to_string()));
        }
        let message = match self.config.slot {
            Some(slot) => route_to_slot(&message, slot),
            None => message,
        };

        let mut body = vec![0, 0, 0, 0, 10, 0, 2, 0, 0, 0, 0, 0];
        body.extend(ITEM_UNCONNECTED.to_le_bytes());
        body.extend((message.len() as u16).to_le_bytes());
        body.extend(message);
        let (_, body) = self.encapsulated(SEND_RR_DATA, &body).await?;

        let unexpected =
            || Error::PlcCommunication(format!("Unexpected CIP response: {:02X?}", &body[..body.len().min(32)]));
        let reply = unconnected_item(&body).filter(|r| r.len() >= 4).ok_or_else(unexpected)?;
        let status = reply[2];
        let extended = &reply[4..];
        let extended_len = usize::from(reply[3]) * 2;
        if extended.len() < extended_len {
            return Err(unexpected());
        }
        let (extended, data) = extended.split_at(extended_len);

        if reply[0] == UNCONNECTED_SEND | 0x80 && status != 0 {
            return Err(Error::PlcResponse(format!(
                "Could not reach the CPU, check the slot number: status 0x{:02X} {:02X?}",
                status, extended
            )));
        }
        if reply[0] != service | 0x80 {
            return Err(unexpected());
        }
        if status != 0 {
            let extended = extended.get(..2).map(|e| u16::from_le_bytes([e[0], e[1]]));
            return Err(Error::PlcResponse(format!(
                "PLC returned error code: 0x{:02X}{} ({})",
                status,
                extended.map(|e| format!("/0x{:04X}", e)).unwrap_or_default(),
                describe_status(status, extended)
            )));
        }
        Ok(data.to_vec())
    }

    async fn read_tag(&mut self, tag: &Tag, count: usize) -> Result<TagData> {
        let data = self.service(READ_TAG, tag, &(count as u16).to_le_bytes()).await?;
        let type_code = data.get(..2).map(|t| u16::from_le_bytes([t[0], t[1]]));
        match (type_code, data.get(2..4)) {
            (Some(cip::STRUCT), Some(handle)) => Ok(TagData {
                type_code: cip::STRUCT,
                handle: u16::from_le_bytes([handle[0], handle[1]]),
                bytes: data[4..].to_vec(),
            }),
            (Some(type_code), _) => Ok(TagData { type_code, handle: 0, bytes: data[2..].to_vec() }),
            _ => Err(Error::PlcCommunication(format!("Tag read response is too short: {:02X?}", data))),
        }
    }

    async fn read_elements(&mut self, device: &str, count: usize, types: &[u16], size: usize) -> Result<Vec<u8>> {
        let tag = Tag::parse(device)?;
        if count > FIRST_READ {
            tag.offset(1)?;
        }
        let mut bytes = Vec::with_capacity(count * size);
        while bytes.len() < count * size {
            let done = bytes.len() / size;
            let limit = if done == 0 { FIRST_READ } else { MAX_DATA / size };
            let n = (count - done).min(limit);
            let data = self.read_tag(&tag.offset(done)?, n).await?;
            check_type(device, data.type_code, types)?;
            if data.bytes.len() != n * size {
                return Err(Error::PlcCommunication(format!(
                    "Unexpected tag data length: expected {}, got {}",
                    n * size,
                    data.bytes.len()
                )));
            }
            bytes.extend(data.bytes);
        }
        Ok(bytes)
    }

    async fn write_elements(&mut self, device: &str, bytes: &[u8], types: &[u16], size: usize) -> Result<()> {
        let tag = Tag::parse(device)?;
        let limit = MAX_DATA.min(MAX_MESSAGE.saturating_sub(tag.path().len() + 16)) / size * size;
        if limit == 0 {
            return Err(Error::InvalidRequest("Tag name is too long".to_string()));
        }
        if bytes.len() > limit {
            tag.offset(1)?;
        }

        let type_code = self.read_tag(&tag, 1).await?.type_code;
        check_type(device, type_code, types)?;
        for (i, chunk) in bytes.chunks(limit).enumerate() {
            let tag = tag.offset(i * limit / size)?;
            self.write_tag(&tag, type_code, chunk.len() / size, chunk).await?;
        }
        Ok(())
    }

    async fn write_tag(&mut self, tag: &Tag, type_code: u16, count: usize, data: &[u8]) -> Result<()> {
        let mut payload = type_code.to_le_bytes().to_vec();
        payload.extend((count as u16).to_le_bytes());
        payload.extend(data);
        self.service(WRITE_TAG, tag, &payload).await.map(|_| ())
    }

    fn is_logix(&self) -> bool {
        self.config.slot.is_some()
    }
}

#[async_trait]
impl PlcDriver for EipDriver {
    async fn connect(&mut self) -> Result<()> {
        self.session = 0;
        self.stream = Some(PlcStream::connect(&self.config.host, self.config.port, self.timeout).await?);
        let (session, _) = self.encapsulated(REGISTER_SESSION, &[1, 0, 0, 0]).await?;
        if session == 0 {
            return Err(Error::Connection("PLC did not assign an EtherNet/IP session".to_string()));
        }
        self.session = session;
        Ok(())
    }

    async fn disconnect(&mut self) {
        self.stream = None;
    }

    async fn read_words(&mut self, device: &str, count: usize) -> Result<Vec<u16>> {
        let bytes = self.read_elements(device, count, WORD_TYPES, 2).await?;
        Ok(bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect())
    }

    async fn write_words(&mut self, device: &str, values: &[u16]) -> Result<()> {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.write_elements(device, &bytes, WORD_TYPES, 2).await
    }

    async fn read_dwords(&mut self, device: &str, count: usize) -> Result<Vec<u32>> {
        let bytes = self.read_elements(device, count, DWORD_TYPES, 4).await?;
        Ok(bytes
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect())
    }

    async fn write_dwords(&mut self, device: &str, values: &[u32]) -> Result<()> {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.write_elements(device, &bytes, DWORD_TYPES, 4).await
    }

    async fn read_bits(&mut self, device: &str, count: usize) -> Result<Vec<bool>> {
        let tag = Tag::parse(device)?;
        if count > 1 {
            tag.offset(1)?;
        }

        if let (true, Some(index)) = (self.is_logix(), tag.index()) {
            if self.read_tag(&tag.with_index(0), 1).await?.type_code == cip::DWORD {
                let first_bit = index as usize % 32;
                let dwords = (first_bit + count).div_ceil(32);
                let data = self.read_tag(&tag.with_index(index / 32), dwords).await?;
                if data.type_code != cip::DWORD || data.bytes.len() != dwords * 4 {
                    return Err(Error::PlcCommunication("Unexpected BOOL array response".to_string()));
                }
                return Ok(unpack_bytes(&data.bytes, first_bit, count));
            }
        }

        let mut bits = Vec::with_capacity(count);
        for i in 0..count {
            let data = self.read_tag(&tag.offset(i)?, 1).await?;
            check_type(device, data.type_code, &[cip::BOOL])?;
            bits.push(data.bytes.first().is_some_and(|&b| b != 0));
        }
        Ok(bits)
    }

    async fn write_bits(&mut self, device: &str, values: &[bool]) -> Result<()> {
        let tag = Tag::parse(device)?;
        if values.len() > 1 {
            tag.offset(1)?;
        }

        let current = self.read_tag(&tag, 1).await?;
        if self.is_logix() && current.type_code == cip::DWORD {
            return Err(Error::InvalidRequest(format!(
                "Writing a Logix BOOL array is not supported: {}",
                device
            )));
        }
        check_type(device, current.type_code, &[cip::BOOL])?;
        for (i, &on) in values.iter().enumerate() {
            let data: &[u8] = match (current.bytes.len(), on) {
                (2, true) => &[1, 0],
                (2, false) => &[0, 0],
                (_, true) => &[0xFF],
                (_, false) => &[0],
            };
            self.write_tag(&tag.offset(i)?, cip::BOOL, 1, data).await?;
        }
        Ok(())
    }

    async fn read_string(&mut self, device: &str, count: usize) -> Result<String> {
        let data = self.read_tag(&Tag::parse(device)?, 1).await?;
        let bytes = data.bytes.as_slice();
        let text = match (data.type_code, data.handle) {
            (cip::STRUCT, LOGIX_STRING) if bytes.len() >= 4 => {
                let len = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
                bytes[4..].get(..len)
            }
            (cip::STRING, _) if bytes.len() >= 2 => {
                bytes[2..].get(..usize::from(u16::from_le_bytes([bytes[0], bytes[1]])))
            }
            (cip::STRUCT, LOGIX_STRING) | (cip::STRING, _) => None,
            _ => {
                check_type(device, data.type_code, &[cip::STRING])?;
                None
            }
        };
        let text = text.ok_or_else(|| {
            Error::PlcResponse(format!("Unexpected string data: {:02X?}", &bytes[..bytes.len().min(16)]))
        })?;
        Ok(bytes_to_string(&text[..text.len().min(count * 2)]))
    }
}

fn route_to_slot(message: &[u8], slot: u8) -> Vec<u8> {
    let mut frame = vec![UNCONNECTED_SEND, 2, 0x20, 0x06, 0x24, 0x01, 0x0A, 0x05];
    frame.extend((message.len() as u16).to_le_bytes());
    frame.extend(message);
    if message.len() % 2 == 1 {
        frame.push(0);
    }
    frame.extend([1, 0, 1, slot]);
    frame
}

fn unconnected_item(body: &[u8]) -> Option<&[u8]> {
    let count = u16::from_le_bytes([*body.get(6)?, *body.get(7)?]);
    let mut rest = &body[8..];
    for _ in 0..count {
        let header = rest.get(..4)?;
        let length = usize::from(u16::from_le_bytes([header[2], header[3]]));
        let data = rest.get(4..4 + length)?;
        if u16::from_le_bytes([header[0], header[1]]) == ITEM_UNCONNECTED {
            return Some(data);
        }
        rest = &rest[4 + length..];
    }
    None
}

fn check_type(device: &str, actual: u16, allowed: &[u16]) -> Result<()> {
    if allowed.contains(&actual) {
        return Ok(());
    }
    let hint = match actual {
        cip::BOOL => ", use the bit API",
        t if WORD_TYPES.contains(&t) => ", use the word API",
        t if DWORD_TYPES.contains(&t) => ", use the dword API",
        cip::STRING => ", use the string API",
        _ => ", which is not supported",
    };
    Err(Error::InvalidRequest(format!("Tag {} is {}{}", device, type_name(actual), hint)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use coreplc::testing::{hex, scripted_plc};
    use tokio::task::JoinHandle;

    const SESSION: u32 = 0x1122_3344;

    fn frame(command: u16, session: u32, context: u64, body: &[u8]) -> Vec<u8> {
        let mut frame = command.to_le_bytes().to_vec();
        frame.extend((body.len() as u16).to_le_bytes());
        frame.extend(session.to_le_bytes());
        frame.extend([0; 4]);
        frame.extend(context.to_le_bytes());
        frame.extend([0; 4]);
        frame.extend(body);
        frame
    }

    fn message(context: u64, timeout: u8, cip: &[u8]) -> Vec<u8> {
        let mut body = vec![0, 0, 0, 0, timeout, 0, 2, 0, 0, 0, 0, 0, 0xB2, 0];
        body.extend((cip.len() as u16).to_le_bytes());
        body.extend(cip);
        frame(SEND_RR_DATA, SESSION, context, &body)
    }

    async fn driver(slot: Option<u8>, script: &[(&str, &str)]) -> (EipDriver, JoinHandle<()>) {
        let register = hex("0100 0000");
        let mut full = vec![(
            frame(REGISTER_SESSION, 0, 1, &register),
            frame(REGISTER_SESSION, SESSION, 1, &register),
        )];
        for (i, (request, response)) in script.iter().enumerate() {
            let context = i as u64 + 2;
            full.push((message(context, 10, &hex(request)), message(context, 0, &hex(response))));
        }
        let (port, plc) = scripted_plc(full).await;
        let config = EipConnectionConfig { host: "127.0.0.1".into(), port, slot };
        let mut driver = EipDriver::new(config, Duration::from_secs(2));
        driver.connect().await.unwrap();
        (driver, plc)
    }

    #[tokio::test]
    async fn reads_directly_and_through_slot() {
        let (mut direct, plc) = driver(None, &[("4C03 9103 546167 00 0200", "CC000000 C300 3412 CDAB")]).await;
        assert_eq!(direct.read_words("Tag", 2).await.unwrap(), [0x1234, 0xABCD]);
        plc.await.unwrap();

        let (mut routed, plc) = driver(
            Some(3),
            &[("52022006 2401 0A05 0A00 4C03 9103 546167 00 0100 0100 0103", "CC000000 CA00 0000C03F")],
        )
        .await;
        assert_eq!(routed.read_dwords("Tag", 1).await.unwrap(), [1.5f32.to_bits()]);
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn splits_large_arrays_by_index() {
        let first = format!("CC000000 C300 {}", "0100".repeat(50));
        let (mut driver, plc) = driver(
            None,
            &[
                ("4C03 9101 4100 2802 3200", &first),
                ("4C03 9101 4100 2834 0100", "CC000000 C300 0200"),
            ],
        )
        .await;
        let values = driver.read_words("A[2]", 51).await.unwrap();
        assert_eq!((values.len(), values[49], values[50]), (51, 1, 2));
        plc.await.unwrap();

        assert!(matches!(driver.read_words("A", 51).await, Err(Error::InvalidRequest(_))));
    }

    #[tokio::test]
    async fn writes_with_the_type_of_the_tag() {
        let (mut driver, plc) = driver(
            None,
            &[
                ("4C02 9101 4100 0100", "CC000000 C800 00000000"),
                ("4D02 9101 4100 C800 0100 78563412", "CD000000"),
                ("4C02 9101 4100 0100", "CC000000 C400 00000000"),
            ],
        )
        .await;
        driver.write_dwords("A", &[0x1234_5678]).await.unwrap();
        match driver.write_words("A", &[1]).await {
            Err(Error::InvalidRequest(message)) => assert!(message.contains("DINT"), "{message}"),
            other => panic!("unexpected: {other:?}"),
        }
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn bool_length_follows_the_plc() {
        let (mut omron, plc) = driver(
            None,
            &[
                ("4C02 9101 4200 0100", "CC000000 C100 0000"),
                ("4D02 9101 4200 C100 0100 0100", "CD000000"),
            ],
        )
        .await;
        omron.write_bits("B", &[true]).await.unwrap();
        plc.await.unwrap();

        let (mut logix, plc) = driver(
            Some(0),
            &[
                ("52022006 2401 0A05 0800 4C02 9101 4200 0100 0100 0100", "CC000000 C100 00"),
                ("52022006 2401 0A05 0B00 4D02 9101 4200 C100 0100 FF 00 0100 0100", "CD000000"),
            ],
        )
        .await;
        logix.write_bits("B", &[true]).await.unwrap();
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn reads_logix_bool_array_by_dword_index() {
        let (mut driver, plc) = driver(
            Some(0),
            &[
                ("52022006 2401 0A05 0A00 4C03 9101 4200 2800 0100 0100 0100", "CC000000 D300 00000000"),
                ("52022006 2401 0A05 0A00 4C03 9101 4200 2801 0100 0100 0100", "CC000000 D300 20000000"),
            ],
        )
        .await;
        assert_eq!(driver.read_bits("B[37]", 2).await.unwrap(), [true, false]);
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn reads_strings() {
        let (mut driver, plc) = driver(
            None,
            &[
                ("4C02 9101 5300 0100", "CC000000 A002 CE0F 03000000 414243 0000"),
                ("4C02 9101 5300 0100", "CC000000 D000 0300 414243"),
            ],
        )
        .await;
        assert_eq!(driver.read_string("S", 10).await.unwrap(), "ABC");
        assert_eq!(driver.read_string("S", 1).await.unwrap(), "AB");
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn reports_plc_errors() {
        let (mut driver, plc) = driver(
            Some(9),
            &[
                ("52022006 2401 0A05 0800 4C02 9101 4100 0100 0100 0109", "CC000401 0000"),
                ("52022006 2401 0A05 0800 4C02 9101 4100 0100 0100 0109", "D2000101 1203"),
            ],
        )
        .await;
        for expected in ["0x04", "slot"] {
            match driver.read_words("A", 1).await {
                Err(Error::PlcResponse(message)) => assert!(message.contains(expected), "{message}"),
                other => panic!("unexpected: {other:?}"),
            }
        }
        plc.await.unwrap();
    }

    #[test]
    fn sample_config_is_valid() {
        let config = coreplc::AppConfig::<EipConnectionConfig>::from_yaml(include_str!("../res/config.yml")).unwrap();
        assert_eq!(config.plc.connection.slot, Some(0));
    }
}
