use crate::address::DeviceAddress;
use coreplc::bits::{pack_bytes, split_bit_write, BitWrite};
use coreplc::driver::bytes_to_string;
use coreplc::net::PlcStream;
use coreplc::{async_trait, ConnectionConfig, Error, PlcDriver, Result};
use serde::Deserialize;
use std::time::Duration;
use tracing::{debug, info, warn};

const TCP_MAGIC: &[u8; 4] = b"FINS";
const TCP_LENGTH_BASE: usize = 8;
const MAX_FINS_FRAME: usize = 2012;

const TCP_CMD_CLIENT_NODE: u32 = 0;
const TCP_CMD_SERVER_NODE: u32 = 1;
const TCP_CMD_FRAME_SEND: u32 = 2;
const TCP_CMD_CONNECTION_CONFIRM: u32 = 6;

const FINS_HEADER_LEN: usize = 10;
const FINS_RESPONSE_MIN: usize = FINS_HEADER_LEN + 4;
const ICF_COMMAND: u8 = 0x80;
const ICF_RESPONSE_BIT: u8 = 0x40;

const CMD_MEMORY_READ: [u8; 2] = [0x01, 0x01];
const CMD_MEMORY_WRITE: [u8; 2] = [0x01, 0x02];

const MAX_READ_WORDS: usize = 999;
const MAX_WRITE_WORDS: usize = 996;

#[derive(Debug, Clone, Deserialize)]
pub struct OmronConnectionConfig {
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub client_node: u8,
}

fn default_port() -> u16 {
    9600
}

impl ConnectionConfig for OmronConnectionConfig {
    fn protocol(&self) -> &'static str {
        "FINS"
    }

    fn endpoint(&self) -> (&str, u16) {
        (&self.host, self.port)
    }

    fn driver(&self, timeout: Duration) -> Result<Box<dyn PlcDriver>> {
        Ok(Box::new(OmronDriver::new(self.clone(), timeout)))
    }
}

pub struct OmronDriver {
    config: OmronConnectionConfig,
    timeout: Duration,
    connection: Option<FinsConnection>,
}

impl OmronDriver {
    pub fn new(config: OmronConnectionConfig, timeout: Duration) -> Self {
        Self { config, timeout, connection: None }
    }

    fn connection(&mut self) -> Result<&mut FinsConnection> {
        self.connection
            .as_mut()
            .ok_or_else(|| Error::Connection("PLC is not connected".to_string()))
    }
}

#[async_trait]
impl PlcDriver for OmronDriver {
    async fn connect(&mut self) -> Result<()> {
        let stream = PlcStream::connect(&self.config.host, self.config.port, self.timeout).await?;
        self.connection = Some(FinsConnection::open(stream, self.config.client_node).await?);
        Ok(())
    }

    async fn disconnect(&mut self) {
        self.connection = None;
    }

    async fn read_words(&mut self, device: &str, count: usize) -> Result<Vec<u16>> {
        let address = DeviceAddress::parse_word(device)?;
        self.connection()?.read_words(&address, count).await
    }

    async fn write_words(&mut self, device: &str, values: &[u16]) -> Result<()> {
        let address = DeviceAddress::parse_word(device)?;
        self.connection()?.write_words(&address, values).await
    }

    async fn read_bits(&mut self, device: &str, count: usize) -> Result<Vec<bool>> {
        let address = DeviceAddress::parse(device)?;
        self.connection()?.read_bits(&address, count).await
    }

    async fn write_bits(&mut self, device: &str, values: &[bool]) -> Result<()> {
        let address = DeviceAddress::parse(device)?;
        self.connection()?.write_bits(&address, values).await
    }

    async fn read_string(&mut self, device: &str, count: usize) -> Result<String> {
        let words = self.read_words(device, count).await?;
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
        Ok(bytes_to_string(&bytes))
    }
}

struct FinsConnection {
    stream: PlcStream,
    client_node: u8,
    server_node: u8,
    sid: u8,
    cpu_error_flags: u8,
}

impl FinsConnection {
    async fn open(stream: PlcStream, client_node: u8) -> Result<Self> {
        let mut conn = Self {
            stream,
            client_node,
            server_node: 0,
            sid: 0,
            cpu_error_flags: 0,
        };
        conn.exchange_node_address().await?;
        Ok(conn)
    }

    async fn exchange_node_address(&mut self) -> Result<()> {
        let request = u32::from(self.client_node).to_be_bytes();
        self.send_tcp_frame(TCP_CMD_CLIENT_NODE, &request).await?;

        let (command, body) = self.receive_tcp_frame().await?;
        if command != TCP_CMD_SERVER_NODE || body.len() != 8 {
            return Err(Error::Connection(format!(
                "Unexpected FINS/TCP handshake response: command={}, len={}",
                command,
                body.len()
            )));
        }
        self.client_node = body[3];
        self.server_node = body[7];
        info!(
            "FINS node address assigned: client={}, server={}",
            self.client_node, self.server_node
        );
        Ok(())
    }

    async fn read_words(&mut self, address: &DeviceAddress, count: usize) -> Result<Vec<u16>> {
        address.ensure_range(count)?;

        let mut words = Vec::with_capacity(count);
        while words.len() < count {
            let n = (count - words.len()).min(MAX_READ_WORDS);
            let body = memory_params(address.area.word_code(), address.wire_word(words.len()), 0, n);
            let data = self.request(CMD_MEMORY_READ, &body).await?;
            ensure_data_len(&data, n * 2)?;
            words.extend(data.chunks_exact(2).map(|b| u16::from_be_bytes([b[0], b[1]])));
        }
        Ok(words)
    }

    async fn write_words(&mut self, address: &DeviceAddress, values: &[u16]) -> Result<()> {
        address.ensure_range(values.len())?;

        for (i, chunk) in values.chunks(MAX_WRITE_WORDS).enumerate() {
            let word = address.wire_word(i * MAX_WRITE_WORDS);
            let mut body = memory_params(address.area.word_code(), word, 0, chunk.len());
            body.extend(chunk.iter().flat_map(|v| v.to_be_bytes()));
            self.request(CMD_MEMORY_WRITE, &body).await?;
        }
        Ok(())
    }

    async fn read_bits(&mut self, address: &DeviceAddress, count: usize) -> Result<Vec<bool>> {
        if address.area.is_timer_counter() {
            address.ensure_range(count)?;
            let body = memory_params(address.area.bit_code(), address.wire_word(0), 0, count);
            let data = self.request(CMD_MEMORY_READ, &body).await?;
            ensure_data_len(&data, count)?;
            return Ok(data.iter().map(|b| b & 1 != 0).collect());
        }

        let first_bit = usize::from(address.bit.unwrap_or(0));
        let words = self.read_words(address, (first_bit + count).div_ceil(16)).await?;
        Ok((first_bit..first_bit + count)
            .map(|i| words[i / 16] & (1 << (i % 16)) != 0)
            .collect())
    }

    async fn write_bits(&mut self, address: &DeviceAddress, values: &[bool]) -> Result<()> {
        if address.area.is_timer_counter() {
            return Err(Error::InvalidRequest(
                "Timer/Counter completion flags are read-only".to_string(),
            ));
        }
        let first_bit = usize::from(address.bit.unwrap_or(0));
        address.ensure_range((first_bit + values.len()).div_ceil(16))?;

        for step in split_bit_write(first_bit, values, 16) {
            match step {
                BitWrite::Partial { unit, bit, values } => {
                    let word = address.wire_word(unit);
                    let mut body = memory_params(address.area.bit_code(), word, bit as u8, values.len());
                    body.extend(values.iter().map(|&v| u8::from(v)));
                    self.request(CMD_MEMORY_WRITE, &body).await?;
                }
                BitWrite::Full { unit, values } => {
                    let start = DeviceAddress {
                        area: address.area,
                        word: address.word + unit as u16,
                        bit: None,
                    };
                    let words: Vec<u16> = pack_bytes(values)
                        .chunks_exact(2)
                        .map(|b| u16::from_le_bytes([b[0], b[1]]))
                        .collect();
                    self.write_words(&start, &words).await?;
                }
            }
        }
        Ok(())
    }

    async fn request(&mut self, command: [u8; 2], body: &[u8]) -> Result<Vec<u8>> {
        self.sid = self.sid.wrapping_add(1);

        let mut frame = Vec::with_capacity(FINS_HEADER_LEN + command.len() + body.len());
        frame.extend([
            ICF_COMMAND,
            0x00,
            0x02,
            0x00,
            self.server_node,
            0x00,
            0x00,
            self.client_node,
            0x00,
            self.sid,
        ]);
        frame.extend(command);
        frame.extend(body);
        self.send_tcp_frame(TCP_CMD_FRAME_SEND, &frame).await?;

        let response = self.receive_fins_response().await?;
        if response[9] != self.sid || response[10..12] != command {
            return Err(Error::PlcCommunication(format!(
                "FINS response does not match the request: sid={} (expected {}), command={:02X}{:02X}",
                response[9], self.sid, response[10], response[11]
            )));
        }
        self.check_end_code(response[12], response[13])?;
        Ok(response[FINS_RESPONSE_MIN..].to_vec())
    }

    async fn receive_fins_response(&mut self) -> Result<Vec<u8>> {
        loop {
            let (command, frame) = self.receive_tcp_frame().await?;
            match command {
                TCP_CMD_CONNECTION_CONFIRM => continue,
                TCP_CMD_FRAME_SEND if frame.first().is_some_and(|icf| icf & ICF_RESPONSE_BIT == 0) => {
                    debug!("Ignoring FINS command frame sent by PLC");
                }
                TCP_CMD_FRAME_SEND if frame.len() >= FINS_RESPONSE_MIN => return Ok(frame),
                _ => {
                    return Err(Error::PlcCommunication(format!(
                        "Unexpected FINS/TCP frame: command={}, len={}",
                        command,
                        frame.len()
                    )))
                }
            }
        }
    }

    fn check_end_code(&mut self, main: u8, sub: u8) -> Result<()> {
        let flags = sub & 0xC0;
        if flags != self.cpu_error_flags {
            match flags {
                0 => info!("PLC CPU error flag cleared"),
                f if f & 0x80 != 0 => warn!("PLC reports a fatal CPU error"),
                _ => warn!("PLC reports a non-fatal CPU error"),
            }
            self.cpu_error_flags = flags;
        }

        let code = u16::from_be_bytes([main, sub & 0x3F]);
        if code != 0 {
            return Err(Error::PlcResponse(format!(
                "PLC returned error code: 0x{:04X} ({})",
                code,
                describe_end_code(code & 0x7FFF)
            )));
        }
        Ok(())
    }

    async fn send_tcp_frame(&mut self, command: u32, body: &[u8]) -> Result<()> {
        let mut frame = Vec::with_capacity(16 + body.len());
        frame.extend(TCP_MAGIC);
        frame.extend(((TCP_LENGTH_BASE + body.len()) as u32).to_be_bytes());
        frame.extend(command.to_be_bytes());
        frame.extend(0u32.to_be_bytes());
        frame.extend(body);
        self.stream.send(&frame).await
    }

    async fn receive_tcp_frame(&mut self) -> Result<(u32, Vec<u8>)> {
        let header = self.stream.recv(16).await?;
        let field = |i: usize| u32::from_be_bytes([header[i], header[i + 1], header[i + 2], header[i + 3]]);

        let length = field(4) as usize;
        if header[..4] != TCP_MAGIC[..]
            || !(TCP_LENGTH_BASE..=TCP_LENGTH_BASE + MAX_FINS_FRAME).contains(&length)
        {
            return Err(Error::PlcCommunication(format!(
                "Invalid FINS/TCP header: {:02X?}",
                header
            )));
        }

        let body = self.stream.recv(length - TCP_LENGTH_BASE).await?;

        let error = field(12);
        if error != 0 {
            return Err(Error::PlcCommunication(format!(
                "FINS/TCP error 0x{:08X} ({})",
                error,
                describe_tcp_error(error)
            )));
        }
        Ok((field(8), body))
    }
}

fn memory_params(code: u8, word: u16, bit: u8, count: usize) -> Vec<u8> {
    let [word_h, word_l] = word.to_be_bytes();
    let [count_h, count_l] = (count as u16).to_be_bytes();
    vec![code, word_h, word_l, bit, count_h, count_l]
}

fn ensure_data_len(data: &[u8], expected: usize) -> Result<()> {
    if data.len() != expected {
        return Err(Error::PlcCommunication(format!(
            "PLC returned {} data bytes, expected {}",
            data.len(),
            expected
        )));
    }
    Ok(())
}

fn describe_tcp_error(code: u32) -> &'static str {
    match code {
        0x01 => "header is not FINS",
        0x02 => "data length is too long",
        0x03 => "command is not supported",
        0x20 => "all connections are in use",
        0x21 => "the specified node is already connected",
        0x22 => "protected node accessed from an unspecified IP address",
        0x23 => "client FINS node address is out of range",
        0x24 => "client and server use the same FINS node address",
        0x25 => "no node address available for allocation",
        _ => "unknown",
    }
}

fn describe_end_code(code: u16) -> &'static str {
    match code {
        0x0101..=0x0106 => "local node error",
        0x0201..=0x0204 => "destination node error",
        0x0205 => "response timeout",
        0x0301..=0x0304 => "controller error",
        0x0401 => "undefined command",
        0x0402 => "command not supported by this model or version",
        0x0501..=0x0504 => "routing table error",
        0x1001 => "command too long",
        0x1002 => "command too short",
        0x1003 => "item count does not match the data",
        0x1004 => "command format error",
        0x1005 => "header error",
        0x1101 => "memory area not available",
        0x1102 => "access size error",
        0x1103 => "start address is out of range",
        0x1104 => "end address is out of range",
        0x110B => "response too long",
        0x110C => "parameter error",
        0x2002 | 0x2102 => "area is protected",
        0x2101 => "area is read-only",
        0x2108 => "data cannot be changed",
        0x2201..=0x2208 => "not allowed in the current PLC mode",
        _ => "see FINS end codes",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coreplc::testing::{hex, scripted_plc};
    use coreplc::{AppConfig, ConfigFormat};
    use tokio::task::JoinHandle;

    const HANDSHAKE_REQUEST: &str = "46494E53 0000000C 00000000 00000000 00000000";
    const HANDSHAKE_RESPONSE: &str = "46494E53 00000010 00000001 00000000 0000000A 00000001";

    async fn connect(script: &[(&str, &str)]) -> (Result<OmronDriver>, JoinHandle<()>) {
        let script = script.iter().map(|(req, res)| (hex(req), hex(res))).collect();
        let (port, plc) = scripted_plc(script).await;
        let config = OmronConnectionConfig { host: "127.0.0.1".to_string(), port, client_node: 0 };
        let mut driver = OmronDriver::new(config, Duration::from_secs(2));
        let result = driver.connect().await;
        (result.map(|_| driver), plc)
    }

    async fn connect_ok(script: &[(&str, &str)]) -> (OmronDriver, JoinHandle<()>) {
        let mut full = vec![(HANDSHAKE_REQUEST, HANDSHAKE_RESPONSE)];
        full.extend(script);
        let (driver, plc) = connect(&full).await;
        (driver.unwrap(), plc)
    }

    #[tokio::test]
    async fn reads_words_from_fragmented_response() {
        let (mut conn, plc) = connect_ok(&[(
            "46494E53 0000001A 00000002 00000000 80000200010000 0A0001 0101 82 0064 00 0002",
            "46494E53 0000001A 00000002 00000000 C00002000A0000 010001 0101 0000 1234 ABCD",
        )]).await;
        assert_eq!(conn.read_words("D100", 2).await.unwrap(), [0x1234, 0xABCD]);
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn writes_words_big_endian() {
        let (mut conn, plc) = connect_ok(&[(
            "46494E53 0000001E 00000002 00000000 80000200010000 0A0001 0102 B1 000A 00 0002 0001 1234",
            "46494E53 00000016 00000002 00000000 C00002000A0000 010001 0102 0000",
        )]).await;
        conn.write_words("W10", &[1, 0x1234]).await.unwrap();
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn reads_bits_across_word_boundary() {
        let (mut conn, plc) = connect_ok(&[(
            "46494E53 0000001A 00000002 00000000 80000200010000 0A0001 0101 B0 0000 00 0002",
            "46494E53 0000001A 00000002 00000000 C00002000A0000 010001 0101 0000 8000 0002",
        )]).await;
        assert_eq!(
            conn.read_bits("0.14", 4).await.unwrap(),
            [false, true, false, true]
        );
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn writes_only_requested_bits() {
        let (mut conn, plc) = connect_ok(&[(
            "46494E53 0000001D 00000002 00000000 80000200010000 0A0001 0102 31 000A 05 0003 010001",
            "46494E53 00000016 00000002 00000000 C00002000A0000 010001 0102 0000",
        )]).await;
        conn.write_bits("W10.05", &[true, false, true]).await.unwrap();
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn cpu_error_flag_does_not_fail_request_but_end_code_does() {
        let request = "46494E53 0000001A 00000002 00000000 80000200010000 0A0001 0101 82 0000 00 0001";
        let request2 = "46494E53 0000001A 00000002 00000000 80000200010000 0A0002 0101 82 0000 00 0001";
        let (mut conn, plc) = connect_ok(&[
            (
                request,
                "46494E53 00000018 00000002 00000000 C00002000A0000 010001 0101 0040 0007",
            ),
            (
                request2,
                "46494E53 00000016 00000002 00000000 C00002000A0000 010002 0101 1143",
            ),
        ]).await;
        assert_eq!(conn.read_words("D0", 1).await.unwrap(), [7]);
        match conn.read_words("D0", 1).await {
            Err(Error::PlcResponse(msg)) => assert!(msg.contains("0x1103"), "{msg}"),
            other => panic!("unexpected: {other:?}"),
        }
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn ignores_unsolicited_frames() {
        let (mut conn, plc) = connect_ok(&[(
            "46494E53 0000001A 00000002 00000000 80000200010000 0A0001 0101 82 0000 00 0001",
            "46494E53 00000008 00000006 00000000
             46494E53 00000016 00000002 00000000 800002000A0000 010009 0501 0000
             46494E53 00000018 00000002 00000000 C00002000A0000 010001 0101 0000 0007",
        )]).await;
        assert_eq!(conn.read_words("D0", 1).await.unwrap(), [7]);
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn mismatched_sid_is_a_communication_error() {
        let (mut conn, plc) = connect_ok(&[(
            "46494E53 0000001A 00000002 00000000 80000200010000 0A0001 0101 82 0000 00 0001",
            "46494E53 00000018 00000002 00000000 C00002000A0000 010063 0101 0000 0007",
        )]).await;
        assert!(matches!(
            conn.read_words("D0", 1).await,
            Err(Error::PlcCommunication(_))
        ));
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn handshake_rejection_is_reported() {
        let (conn, plc) = connect(&[(
            HANDSHAKE_REQUEST,
            "46494E53 00000010 00000001 00000020 00000000 00000000",
        )]).await;
        let message = conn.err().unwrap().to_string();
        assert!(message.contains("all connections are in use"), "{message}");
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn full_words_are_written_as_words() {
        let ok = |sid: u8, len: &str| format!("46494E53 {len} 00000002 00000000 C00002000A0000 0100{sid:02X} 0102 0000");
        let (first, second, third) = (ok(1, "00000016"), ok(2, "00000016"), ok(3, "00000016"));
        let (mut conn, plc) = connect_ok(&[
            ("46494E53 0000001E 00000002 00000000 80000200010000 0A0001 0102 31 0064 0C 0004 01010101", &first),
            ("46494E53 0000001C 00000002 00000000 80000200010000 0A0002 0102 B1 0065 00 0001 8001", &second),
            ("46494E53 0000001E 00000002 00000000 80000200010000 0A0003 0102 31 0066 00 0004 01010101", &third),
        ])
        .await;
        let mut values = [true; 24];
        values[5..19].fill(false);
        conn.write_bits("W100.12", &values).await.unwrap();
        plc.await.unwrap();
    }

    #[tokio::test]
    async fn timer_counter_flags_are_not_writable() {
        let (mut conn, plc) = connect_ok(&[]).await;
        assert!(matches!(
            conn.write_bits("T0", &[true]).await,
            Err(Error::InvalidRequest(_))
        ));
        plc.await.unwrap();
    }
    #[test]
    fn sample_config_and_node_env() {
        let sample = include_str!("../res/config.yml");
        let config = AppConfig::<OmronConnectionConfig>::from_yaml(sample).unwrap();
        assert_eq!(config.plc.connection.endpoint().1, 9600);
        assert_eq!(config.plc.time_sync.unwrap().year.device, "D1000");
        let config = AppConfig::<OmronConnectionConfig>::from_yaml_with(sample, &crate::CONFIG_FORMAT, |name| {
            (name == "PLC_CLIENT_NODE").then(|| "25".to_string())
        })
        .unwrap();
        assert_eq!(config.plc.connection.client_node, 25);
        assert_eq!(ConfigFormat::STANDARD.env[..], crate::CONFIG_FORMAT.env[..7]);
    }
}
