use super::binary::{Reader, Writer};
use super::certificate::{thumbprint, ClientCertificate, ServerCertificate};
use super::node_id::NodeId;
use super::security::{random_nonce, ChannelKeys, Protection, SecurityMode, SecurityPolicy, NONCE_SIZE};
use super::service::{
    read_response_header, write_request_header, Service, CLOSE_SECURE_CHANNEL, OPEN_SECURE_CHANNEL,
};
use super::status::StatusCode;
use crate::error::{Error, Result};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tracing::debug;

const DEFAULT_PORT: u16 = 4840;
const BUFFER_SIZE: u32 = 65_536;
const MAX_MESSAGE_SIZE: usize = 16 * 1024 * 1024;
const TOKEN_LIFETIME_MS: u32 = 3_600_000;
const SEQUENCE_WRAP: u32 = u32::MAX - 1024;

const HEADER_SIZE: usize = 12;
const SEQUENCE_HEADER_SIZE: usize = 8;

fn lost(what: impl std::fmt::Display) -> Error {
    Error::Connection(format!("OPC-UA connection failed: {}", what))
}

#[derive(Debug, Clone)]
pub struct EndpointUrl {
    pub url: String,
    host: String,
    port: u16,
}

impl EndpointUrl {
    pub fn parse(url: &str) -> Option<Self> {
        let (host, port) = Self::host_port(url)?;
        Some(Self { url: url.to_string(), host: host.to_string(), port })
    }

    pub fn host_port(url: &str) -> Option<(&str, u16)> {
        let authority = url.strip_prefix("opc.tcp://")?.split('/').next()?;
        let (host, port) = match authority.strip_prefix('[') {
            Some(rest) => {
                let (host, port) = rest.split_once(']')?;
                match port {
                    "" => (host, None),
                    _ => (host, Some(port.strip_prefix(':')?)),
                }
            }
            None => match authority.split_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (authority, None),
            },
        };
        let port = match port {
            Some(port) => port.parse().ok().filter(|p| *p != 0)?,
            None => DEFAULT_PORT,
        };
        (!host.is_empty()).then_some((host, port))
    }
}

pub struct ChannelSecurity {
    pub policy: SecurityPolicy,
    pub mode: SecurityMode,
    pub client: Arc<ClientCertificate>,
    pub server: ServerCertificate,
}

impl ChannelSecurity {
    fn asymmetric(&self) -> Protection<'_> {
        Protection::Asymmetric {
            policy: self.policy,
            own_key: &self.client.key,
            peer_key: &self.server.key,
        }
    }
}

struct Token {
    id: u32,
    renew_at: Instant,
    keys: Option<(ChannelKeys, ChannelKeys)>,
}

struct SendLimits {
    chunk_size: usize,
    message_size: usize,
    chunk_count: usize,
}

pub struct SecureChannel {
    stream: TcpStream,
    received: Vec<u8>,
    limits: SendLimits,
    security: Option<ChannelSecurity>,
    timeout: Duration,
    id: u32,
    token: Option<Token>,
    previous_token: Option<Token>,
    sequence_number: u32,
    received_sequence: Option<u32>,
    request_id: u32,
    write_interrupted: bool,
}

impl SecureChannel {
    pub async fn open(url: &EndpointUrl, security: Option<ChannelSecurity>, timeout: Duration) -> Result<Self> {
        let stream = TcpStream::connect((url.host.as_str(), url.port))
            .await
            .map_err(|e| lost(format_args!("{}: {}", url.url, e)))?;
        let _ = stream.set_nodelay(true);

        let mut channel = Self {
            stream,
            received: Vec::new(),
            limits: SendLimits {
                chunk_size: 0,
                message_size: 0,
                chunk_count: 0,
            },
            security,
            timeout,
            id: 0,
            token: None,
            previous_token: None,
            sequence_number: 0,
            received_sequence: None,
            request_id: 0,
            write_interrupted: false,
        };
        channel.hello(&url.url).await?;
        channel.request_token().await?;
        Ok(channel)
    }

    pub fn security(&self) -> Option<&ChannelSecurity> {
        self.security.as_ref()
    }

    async fn hello(&mut self, url: &str) -> Result<()> {
        let mut w = Writer::new();
        w.bytes(b"HELF");
        w.u32(0);
        w.u32(0);
        w.u32(BUFFER_SIZE);
        w.u32(BUFFER_SIZE);
        w.u32(MAX_MESSAGE_SIZE as u32);
        w.u32(0);
        w.string(url);
        let size = w.buf.len() as u32;
        w.buf[4..8].copy_from_slice(&size.to_le_bytes());
        self.write(&w.buf).await?;

        let reply = self.read_chunk().await?;
        if &reply[..3] != b"ACK" {
            return Err(lost("the server did not acknowledge the connection"));
        }
        let mut r = Reader::new(&reply[8..]);
        r.u32()?;
        let server_receive_buffer = r.u32()?;
        r.u32()?;
        self.limits = SendLimits {
            chunk_size: server_receive_buffer.min(BUFFER_SIZE) as usize,
            message_size: r.u32()? as usize,
            chunk_count: r.u32()? as usize,
        };
        if self.limits.chunk_size < 1024 {
            return Err(lost(format_args!("invalid server buffer size {}", server_receive_buffer)));
        }
        Ok(())
    }

    async fn request_token(&mut self) -> Result<()> {
        let renew = self.token.is_some();
        let mode = self.security.as_ref().map_or(SecurityMode::None, |s| s.mode);
        let nonce = self.security.as_ref().map(|_| random_nonce());

        let (id, token_id, lifetime, server_nonce) = self
            .exchange(
                b"OPN",
                &OPEN_SECURE_CHANNEL,
                &NodeId::NULL,
                |w| {
                    w.u32(0);
                    w.i32(renew.into());
                    w.i32(mode as i32);
                    w.byte_string(nonce.as_deref());
                    w.u32(TOKEN_LIFETIME_MS);
                },
                |r| {
                    r.u32()?;
                    let (id, token_id) = (r.u32()?, r.u32()?);
                    r.i64()?;
                    Ok((id, token_id, r.u32()?, r.byte_string()?))
                },
            )
            .await?;

        let keys = match (&self.security, &nonce) {
            (Some(security), Some(nonce)) => {
                if server_nonce.len() < NONCE_SIZE {
                    return Err(lost("the server nonce is too short"));
                }
                Some((
                    security.policy.derive_keys(&server_nonce, nonce),
                    security.policy.derive_keys(nonce, &server_nonce),
                ))
            }
            _ => None,
        };
        self.id = id;
        self.previous_token = self.token.take();
        self.token = Some(Token {
            id: token_id,
            renew_at: Instant::now() + Duration::from_millis(u64::from(lifetime.max(1000)) * 3 / 4),
            keys,
        });
        debug!("OPC-UA channel token issued: channel={}, token={}, lifetime={}ms", id, token_id, lifetime);
        Ok(())
    }

    pub async fn call<T>(
        &mut self,
        service: &Service,
        session: &NodeId,
        write: impl FnOnce(&mut Writer),
        read: impl FnOnce(&mut Reader) -> Result<T>,
    ) -> Result<T> {
        if self.token.as_ref().is_some_and(|t| Instant::now() >= t.renew_at) {
            self.request_token().await?;
        }
        self.exchange(b"MSG", service, session, write, read).await
    }

    async fn exchange<T>(
        &mut self,
        kind: &[u8; 3],
        service: &Service,
        session: &NodeId,
        write: impl FnOnce(&mut Writer),
        read: impl FnOnce(&mut Reader) -> Result<T>,
    ) -> Result<T> {
        let request_id = self.send(kind, service, session, write).await?;
        let response = self.receive(request_id).await?;
        let mut r = Reader::new(&response);
        read_response_header(&mut r, service)?;
        read(&mut r)
    }

    async fn send(
        &mut self,
        kind: &[u8; 3],
        service: &Service,
        session: &NodeId,
        write: impl FnOnce(&mut Writer),
    ) -> Result<u32> {
        self.request_id = self.request_id.wrapping_add(1).max(1);
        let mut w = Writer::new();
        write_request_header(&mut w, service, session, self.request_id, self.timeout.as_millis() as u32);
        write(&mut w);
        let chunks = self.split_and_seal(kind, &w.buf)?;
        self.write(&chunks).await?;
        Ok(self.request_id)
    }

    fn split_and_seal(&mut self, kind: &[u8; 3], body: &[u8]) -> Result<Vec<u8>> {
        let mut header = Writer::new();
        header.bytes(kind);
        header.u8(b'F');
        header.u32(0);
        header.u32(self.id);
        let protection = if kind == b"OPN" {
            match &self.security {
                Some(security) => {
                    header.string(&security.policy.uri());
                    header.byte_string(Some(&security.client.der));
                    header.byte_string(Some(&thumbprint(&security.server.der)));
                    security.asymmetric()
                }
                None => {
                    header.string(&SecurityPolicy::None.uri());
                    header.null();
                    header.null();
                    Protection::None
                }
            }
        } else {
            let token = self.token.as_ref().ok_or_else(|| lost("the channel is not open"))?;
            header.u32(token.id);
            symmetric(&self.security, token.keys.as_ref().map(|(send, _)| send))
        };

        let max_body = protection
            .max_payload(self.limits.chunk_size - header.buf.len().min(self.limits.chunk_size))
            .saturating_sub(SEQUENCE_HEADER_SIZE);
        let count = body.len().div_ceil(max_body.max(1));
        let limits = &self.limits;
        if max_body == 0
            || (limits.message_size != 0 && body.len() > limits.message_size)
            || (limits.chunk_count != 0 && count > limits.chunk_count)
        {
            return Err(Error::InvalidRequest(format!(
                "the request is too large for the OPC-UA server ({} bytes)",
                body.len()
            )));
        }

        let mut out = Vec::with_capacity(body.len() + count * 128);
        for (i, part) in body.chunks(max_body).enumerate() {
            self.sequence_number = if self.sequence_number >= SEQUENCE_WRAP { 1 } else { self.sequence_number + 1 };
            let mut payload = Writer::new();
            payload.u32(self.sequence_number);
            payload.u32(self.request_id);
            payload.bytes(part);
            header.buf[3] = if i + 1 == count { b'F' } else { b'C' };
            out.extend(protection.seal(&header.buf, &payload.buf)?);
        }
        Ok(out)
    }

    async fn write(&mut self, data: &[u8]) -> Result<()> {
        if self.write_interrupted {
            return Err(lost("the previous request was interrupted"));
        }
        self.write_interrupted = true;
        self.stream.write_all(data).await.map_err(lost)?;
        self.write_interrupted = false;
        Ok(())
    }

    async fn receive(&mut self, request_id: u32) -> Result<Vec<u8>> {
        let mut message = Vec::new();
        loop {
            let chunk = self.read_chunk().await?;
            let chunk_type = chunk[3];
            let payload = self.open_chunk(chunk)?;
            let mut r = Reader::new(&payload);
            let sequence = r.u32()?;
            let id = r.u32()?;
            self.check_sequence(sequence)?;
            if id != request_id {
                debug!("Ignoring OPC-UA response for request {}", id);
                continue;
            }
            match chunk_type {
                b'C' | b'F' => {
                    message.extend_from_slice(r.rest());
                    if message.len() > MAX_MESSAGE_SIZE {
                        return Err(lost("the response is too large"));
                    }
                    if chunk_type == b'F' {
                        return Ok(message);
                    }
                }
                b'A' => {
                    let (status, reason) = (StatusCode(r.u32()?), r.string()?);
                    return Err(Error::PlcResponse(format!(
                        "OPC-UA server aborted the response: {} {}",
                        status, reason
                    )));
                }
                _ => return Err(lost("unknown chunk type")),
            }
        }
    }

    fn open_chunk(&self, chunk: Vec<u8>) -> Result<Vec<u8>> {
        let mut r = Reader::new(&chunk[8..]);
        let channel_id = r.u32()?;
        match &chunk[..3] {
            b"OPN" => {
                let policy_uri = r.string()?;
                let certificate = r.byte_string()?;
                let receiver = r.byte_string()?;
                let header_size = chunk.len() - r.rest().len();
                match &self.security {
                    Some(s) => {
                        if policy_uri != s.policy.uri()
                            || !certificate.starts_with(&s.server.der)
                            || receiver != thumbprint(&s.client.der)
                        {
                            return Err(lost("the server answered with a different certificate or policy"));
                        }
                        s.asymmetric().open(chunk, header_size)
                    }
                    None => Protection::None.open(chunk, header_size),
                }
            }
            b"MSG" => {
                let token_id = r.u32()?;
                let token = [&self.token, &self.previous_token]
                    .into_iter()
                    .flatten()
                    .find(|t| t.id == token_id)
                    .filter(|_| channel_id == self.id)
                    .ok_or_else(|| lost("unknown channel or token in the response"))?;
                symmetric(&self.security, token.keys.as_ref().map(|(_, receive)| receive))
                    .open(chunk, HEADER_SIZE + 4)
            }
            _ => Err(lost("unexpected message type")),
        }
    }

    fn check_sequence(&mut self, sequence: u32) -> Result<()> {
        if let (Some(_), Some(last)) = (&self.security, self.received_sequence) {
            let wrapped = last >= SEQUENCE_WRAP && sequence < 1024;
            if sequence != last.wrapping_add(1) && !wrapped {
                return Err(lost("messages are out of sequence"));
            }
        }
        self.received_sequence = Some(sequence);
        Ok(())
    }

    async fn read_chunk(&mut self) -> Result<Vec<u8>> {
        loop {
            if let Some(size) = self.received.get(4..8) {
                let size = u32::from_le_bytes([size[0], size[1], size[2], size[3]]);
                if !(HEADER_SIZE as u32..=BUFFER_SIZE).contains(&size) {
                    return Err(lost(format_args!("invalid message size {}", size)));
                }
                let size = size as usize;
                if self.received.len() >= size {
                    let rest = self.received.split_off(size);
                    let chunk = std::mem::replace(&mut self.received, rest);
                    if &chunk[..3] == b"ERR" {
                        return Err(server_error(&chunk[8..]));
                    }
                    return Ok(chunk);
                }
            }
            if self.stream.read_buf(&mut self.received).await.map_err(lost)? == 0 {
                return Err(lost("closed by the server"));
            }
        }
    }

    pub async fn close(mut self) {
        if self.send(b"CLO", &CLOSE_SECURE_CHANNEL, &NodeId::NULL, |_| {}).await.is_ok() {
            let _ = self.stream.shutdown().await;
        }
    }
}

fn symmetric<'a>(security: &Option<ChannelSecurity>, keys: Option<&'a ChannelKeys>) -> Protection<'a> {
    match (security, keys) {
        (Some(security), Some(keys)) => Protection::Symmetric {
            keys,
            encrypt: security.mode == SecurityMode::SignAndEncrypt,
        },
        _ => Protection::None,
    }
}

fn server_error(body: &[u8]) -> Error {
    let mut r = Reader::new(body);
    match (r.u32(), r.string()) {
        (Ok(status), Ok(reason)) if !reason.is_empty() => lost(format_args!("{} ({})", StatusCode(status), reason)),
        (Ok(status), _) => lost(StatusCode(status)),
        _ => lost("unknown server error"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn endpoint_urls() {
        let parse = |s: &str| EndpointUrl::parse(s).map(|u| (u.host, u.port));
        assert_eq!(parse("opc.tcp://192.168.1.100:4841"), Some(("192.168.1.100".into(), 4841)));
        assert_eq!(parse("opc.tcp://plc/path/x"), Some(("plc".into(), 4840)));
        assert_eq!(parse("opc.tcp://[::1]:1/"), Some(("::1".into(), 1)));
        assert_eq!(parse("opc.tcp://[::1]"), Some(("::1".into(), 4840)));
        for bad in ["", "http://a", "opc.tcp://", "opc.tcp://:4840", "opc.tcp://a:x", "opc.tcp://a:0", "opc.tcp://[::1"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    async fn open_against(reply: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("opc.tcp://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let _ = socket.set_nodelay(true);
            let mut hello = [0; 32];
            let _ = socket.read(&mut hello).await;
            for byte in reply {
                let _ = socket.write_all(&[byte]).await;
            }
            let _ = socket.shutdown().await;
            let mut rest = Vec::new();
            let _ = socket.read_to_end(&mut rest).await;
        });
        let url = EndpointUrl::parse(&url).unwrap();
        let opening = SecureChannel::open(&url, None, Duration::from_secs(1));
        match tokio::time::timeout(Duration::from_secs(5), opening).await {
            Ok(Ok(_)) => panic!("opened"),
            Ok(Err(e)) => e.to_string(),
            Err(_) => panic!("timed out"),
        }
    }

    #[tokio::test]
    async fn malformed_servers_are_errors() {
        let ack = {
            let mut w = Writer::new();
            w.bytes(b"ACKF");
            w.u32(28);
            for v in [0, 65536, 65536, 0, 0] {
                w.u32(v);
            }
            w.buf
        };
        let mut error = Writer::new();
        error.bytes(b"ERRF");
        error.u32(8 + 4 + 4 + 2);
        error.u32(0x8083_0000);
        error.string("no");

        for (reply, expected) in [
            (vec![], "closed by the server"),
            (b"HTTP/1.1 400 Bad Request\r\n".to_vec(), "invalid message size"),
            (error.buf, "BadTcpEndpointUrlInvalid (no)"),
            (ack.clone(), "closed by the server"),
            ([&ack[..], b"OPNF\x0c\0\0\0\0\0\0\0"].concat(), "0 left"),
            ([&ack[..], b"XXXF\x0c\0\0\0\0\0\0\0"].concat(), "unexpected message type"),
            ([&ack[..], b"MSGF\x10\0\0\0\0\0\0\0\0\0\0\0"].concat(), "unknown channel or token"),
        ] {
            let e = open_against(reply).await;
            assert!(e.contains(expected), "{e:?} should contain {expected:?}");
        }
    }
}
