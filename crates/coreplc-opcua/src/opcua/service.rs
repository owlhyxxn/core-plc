use super::binary::{Reader, Writer};
use super::node_id::NodeId;
use super::status::StatusCode;
use super::variant::{read_localized_text, skip_diagnostic_info, skip_extension_object, UaDateTime};
use crate::error::{Error, Result};
use chrono::Utc;

pub struct Service {
    pub name: &'static str,
    pub request: u32,
    pub response: u32,
}

const fn service(name: &'static str, request: u32, response: u32) -> Service {
    Service { name, request, response }
}

pub const GET_ENDPOINTS: Service = service("GetEndpoints", 428, 431);
pub const OPEN_SECURE_CHANNEL: Service = service("OpenSecureChannel", 446, 449);
pub const CLOSE_SECURE_CHANNEL: Service = service("CloseSecureChannel", 452, 455);
pub const CREATE_SESSION: Service = service("CreateSession", 461, 464);
pub const ACTIVATE_SESSION: Service = service("ActivateSession", 467, 470);
pub const CLOSE_SESSION: Service = service("CloseSession", 473, 476);
pub const READ: Service = service("Read", 631, 634);
pub const WRITE: Service = service("Write", 673, 676);

pub const ANONYMOUS_TOKEN: u32 = 321;
pub const USER_NAME_TOKEN: u32 = 324;
pub const X509_TOKEN: u32 = 327;

pub fn write_request_header(w: &mut Writer, service: &Service, session: &NodeId, handle: u32, timeout_ms: u32) {
    NodeId::standard(service.request).write(w);
    session.write(w);
    w.i64(UaDateTime::from(Utc::now()).0);
    w.u32(handle);
    w.u32(0);
    w.null();
    w.u32(timeout_ms);
    write_null_extension_object(w);
}

pub fn write_null_extension_object(w: &mut Writer) {
    NodeId::NULL.write(w);
    w.u8(0);
}

pub fn read_response_header(r: &mut Reader, service: &Service) -> Result<()> {
    let message = NodeId::read(r)?;
    r.i64()?;
    r.u32()?;
    let status = StatusCode(r.u32()?);
    skip_diagnostic_info(r)?;
    r.array(|r| r.string())?;
    skip_extension_object(r)?;

    if status.is_bad() {
        return Err(service_error(service, status));
    }
    if message != NodeId::standard(service.response) {
        return r.invalid(format_args!("unexpected message {} for {}", message, service.name));
    }
    Ok(())
}

fn service_error(service: &Service, status: StatusCode) -> Error {
    let msg = format!("OPC-UA {} failed: {}", service.name, status);
    match status.name() {
        Some("BadTimeout" | "BadRequestTimeout") => Error::Timeout(msg),
        Some(
            "BadCommunicationError"
            | "BadConnectionClosed"
            | "BadNoCommunication"
            | "BadNotConnected"
            | "BadSecureChannelClosed"
            | "BadSecureChannelIdInvalid"
            | "BadSecureChannelTokenUnknown"
            | "BadSecurityChecksFailed"
            | "BadServerHalted"
            | "BadServerNotConnected"
            | "BadSessionClosed"
            | "BadSessionIdInvalid"
            | "BadSessionNotActivated"
            | "BadShutdown"
            | "BadTcpSecureChannelUnknown",
        ) => Error::Connection(msg),
        _ => Error::PlcResponse(msg),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenType {
    Anonymous,
    UserName,
    Certificate,
    Other,
}

#[derive(Debug, Clone)]
pub struct TokenPolicy {
    pub policy_id: String,
    pub token_type: TokenType,
    pub security_policy_uri: String,
}

#[derive(Debug, Clone)]
pub struct Endpoint {
    pub server_certificate: Vec<u8>,
    pub security_mode: i32,
    pub security_policy_uri: String,
    pub tokens: Vec<TokenPolicy>,
    pub transport_profile_uri: String,
}

impl Endpoint {
    pub fn read(r: &mut Reader) -> Result<Self> {
        r.string()?;
        skip_application_description(r)?;
        let server_certificate = r.byte_string()?;
        let security_mode = r.i32()?;
        let security_policy_uri = r.string()?;
        let tokens = r.array(|r| {
            let policy_id = r.string()?;
            let token_type = match r.i32()? {
                0 => TokenType::Anonymous,
                1 => TokenType::UserName,
                2 => TokenType::Certificate,
                _ => TokenType::Other,
            };
            r.string()?;
            r.string()?;
            Ok(TokenPolicy {
                policy_id,
                token_type,
                security_policy_uri: r.string()?,
            })
        })?;
        let transport_profile_uri = r.string()?;
        r.u8()?;
        Ok(Self {
            server_certificate,
            security_mode,
            security_policy_uri,
            tokens,
            transport_profile_uri,
        })
    }
}

fn skip_application_description(r: &mut Reader) -> Result<()> {
    r.string()?;
    r.string()?;
    read_localized_text(r)?;
    r.i32()?;
    r.string()?;
    r.string()?;
    r.array(|r| r.string())?;
    Ok(())
}
