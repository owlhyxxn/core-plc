use super::binary::Writer;
use super::certificate::{ClientCertificate, ServerCertificate, APPLICATION_URI};
use super::channel::{EndpointUrl, SecureChannel};
use super::node_id::NodeId;
use super::security::{random_nonce, SecurityMode, SecurityPolicy};
use super::service::{
    Endpoint, TokenPolicy, TokenType, ACTIVATE_SESSION, ANONYMOUS_TOKEN, CLOSE_SESSION, CREATE_SESSION,
    GET_ENDPOINTS, READ, USER_NAME_TOKEN, WRITE, X509_TOKEN,
};
use super::status::StatusCode;
use super::variant::{DataValue, Variant};
use crate::error::{Error, Result};
use std::time::Duration;
use tracing::warn;

const APPLICATION_NAME: &str = "coreplc-opcua";
const SESSION_TIMEOUT_MS: f64 = 30_000.0;
const MAX_READ_PER_CALL: usize = 100;

const SERVER_STATE: NodeId = NodeId::standard(2259);
const MAX_NODES_PER_READ: NodeId = NodeId::standard(11705);

#[derive(Debug, Clone, Copy)]
pub enum Attribute {
    Value = 13,
    DataType = 14,
    ValueRank = 15,
}

pub enum Credentials {
    Anonymous,
    Password { username: String, password: String },
    Certificate(Box<ClientCertificate>),
}

impl Credentials {
    pub fn token_type(&self) -> TokenType {
        match self {
            Self::Anonymous => TokenType::Anonymous,
            Self::Password { .. } => TokenType::UserName,
            Self::Certificate(_) => TokenType::Certificate,
        }
    }
}

struct Signature {
    algorithm: &'static str,
    value: Vec<u8>,
}

impl Signature {
    fn new(policy: SecurityPolicy, client: &ClientCertificate, server: &[u8], server_nonce: &[u8]) -> Result<Self> {
        Ok(Self {
            algorithm: policy.signature_algorithm(),
            value: policy.sign(&client.key, &[server, server_nonce].concat())?,
        })
    }
}

fn write_signature(signature: Option<&Signature>, w: &mut Writer) {
    match signature {
        Some(s) => {
            w.string(s.algorithm);
            w.byte_string(Some(&s.value));
        }
        None => {
            w.null();
            w.null();
        }
    }
}

struct IdentityToken {
    type_id: u32,
    body: Vec<u8>,
    signature: Option<Signature>,
}

pub async fn get_endpoints(channel: &mut SecureChannel, url: &EndpointUrl) -> Result<Vec<Endpoint>> {
    channel
        .call(
            &GET_ENDPOINTS,
            &NodeId::NULL,
            |w| {
                w.string(&url.url);
                w.null();
                w.null();
            },
            |r| r.array(Endpoint::read),
        )
        .await
}

pub struct Session {
    channel: SecureChannel,
    token: NodeId,
    timeout: Duration,
    max_read_per_call: usize,
}

impl Session {
    pub async fn open(
        mut channel: SecureChannel,
        url: &EndpointUrl,
        endpoint: &Endpoint,
        login: &TokenPolicy,
        credentials: &Credentials,
        timeout: Duration,
    ) -> Result<Self> {
        let (token, server_nonce) = create_session(&mut channel, url).await?;
        let mut session = Self {
            channel,
            token,
            timeout,
            max_read_per_call: MAX_READ_PER_CALL,
        };
        let ready = match session.activate(endpoint, login, credentials, &server_nonce).await {
            Ok(()) => session.limit_read_size().await,
            Err(e) => Err(e),
        };
        if let Err(e) = ready {
            session.close().await;
            return Err(e);
        }
        Ok(session)
    }

    async fn activate(
        &mut self,
        endpoint: &Endpoint,
        login: &TokenPolicy,
        credentials: &Credentials,
        server_nonce: &[u8],
    ) -> Result<()> {
        let identity = identity_token(&self.channel, endpoint, login, credentials, server_nonce)?;
        let signature = match self.channel.security() {
            Some(s) => Some(Signature::new(s.policy, &s.client, &s.server.der, server_nonce)?),
            None => None,
        };

        self.channel
            .call(
                &ACTIVATE_SESSION,
                &self.token,
                |w| {
                    write_signature(signature.as_ref(), w);
                    w.null();
                    w.null();
                    NodeId::standard(identity.type_id).write(w);
                    w.u8(1);
                    w.byte_string(Some(&identity.body));
                    write_signature(identity.signature.as_ref(), w);
                },
                |_| Ok(()),
            )
            .await
    }

    async fn limit_read_size(&mut self) -> Result<()> {
        let limit = self.read(&[(&MAX_NODES_PER_READ, Attribute::Value)]).await?;
        if let Some(Variant::UInt32(n @ 1..)) = limit.first().map(|v| &v.value) {
            self.max_read_per_call = MAX_READ_PER_CALL.min(*n as usize);
        }
        Ok(())
    }

    pub async fn keep_alive(&mut self) -> Result<()> {
        self.read(&[(&SERVER_STATE, Attribute::Value)]).await.map(|_| ())
    }

    pub async fn read(&mut self, items: &[(&NodeId, Attribute)]) -> Result<Vec<DataValue>> {
        let mut results = Vec::with_capacity(items.len());
        for chunk in items.chunks(self.max_read_per_call) {
            let call = self.channel.call(
                &READ,
                &self.token,
                |w| {
                    w.f64(0.0);
                    w.i32(0);
                    w.array(chunk, |w, (node, attribute)| {
                        node.write(w);
                        w.u32(*attribute as u32);
                        w.null();
                        w.u16(0);
                        w.null();
                    });
                },
                |r| r.array(DataValue::read),
            );
            let values = with_timeout(self.timeout, READ.name, call).await?;
            check_count(READ.name, values.len(), chunk.len())?;
            results.extend(values);
        }
        Ok(results)
    }

    pub async fn write(&mut self, values: &[(&NodeId, Variant)]) -> Result<Vec<StatusCode>> {
        let call = self.channel.call(
            &WRITE,
            &self.token,
            |w| {
                w.array(values, |w, (node, value)| {
                    node.write(w);
                    w.u32(Attribute::Value as u32);
                    w.null();
                    DataValue::write_value_only(value, w);
                });
            },
            |r| r.array(|r| r.u32().map(StatusCode)),
        );
        let results = with_timeout(self.timeout, WRITE.name, call).await?;
        check_count(WRITE.name, results.len(), values.len())?;
        Ok(results)
    }

    pub async fn close(mut self) {
        let closed = self
            .channel
            .call(&CLOSE_SESSION, &self.token, |w| w.bool(true), |_| Ok(()))
            .await;
        match closed {
            Ok(()) => self.channel.close().await,
            Err(e) => warn!("Failed to close OPC-UA session: {}", e),
        }
    }
}

async fn with_timeout<T>(
    limit: Duration,
    name: &str,
    call: impl std::future::Future<Output = Result<T>>,
) -> Result<T> {
    tokio::time::timeout(limit, call).await.unwrap_or_else(|_| {
        Err(Error::Timeout(format!(
            "OPC-UA {} failed: no response within {}ms",
            name,
            limit.as_millis()
        )))
    })
}

fn check_count(name: &str, actual: usize, expected: usize) -> Result<()> {
    if actual == expected {
        return Ok(());
    }
    Err(Error::PlcResponse(format!(
        "OPC-UA {} returned {} results, expected {}",
        name, actual, expected
    )))
}

async fn create_session(channel: &mut SecureChannel, url: &EndpointUrl) -> Result<(NodeId, Vec<u8>)> {
    let nonce = random_nonce();
    let client = channel.security().map(|s| s.client.clone());

    let (token, server_nonce, server_certificate, signature) = channel
        .call(
            &CREATE_SESSION,
            &NodeId::NULL,
            |w| {
                w.string(client.as_ref().map_or(APPLICATION_URI, |c| &c.application_uri));
                w.string(APPLICATION_URI);
                w.u8(0x02);
                w.string(APPLICATION_NAME);
                w.i32(1);
                w.null();
                w.null();
                w.null();

                w.null();
                w.string(&url.url);
                w.string(APPLICATION_NAME);
                w.byte_string(Some(&nonce));
                w.byte_string(client.as_ref().map(|c| c.der.as_slice()));
                w.f64(SESSION_TIMEOUT_MS);
                w.u32(0);
            },
            |r| {
                NodeId::read(r)?;
                let token = NodeId::read(r)?;
                r.f64()?;
                let nonce = r.byte_string()?;
                let certificate = r.byte_string()?;
                r.array(Endpoint::read)?;
                r.array(|r| Ok((r.byte_string()?, r.byte_string()?)))?;
                r.string()?;
                Ok((token, nonce, certificate, r.byte_string()?))
            },
        )
        .await?;

    if let Some(s) = channel.security() {
        if !server_certificate.starts_with(&s.server.der) {
            return Err(Error::Connection(
                "OPC-UA security check failed: the session uses a different server certificate".to_string(),
            ));
        }
        s.policy
            .verify(&s.server.key, &[&s.client.der[..], &nonce].concat(), &signature)?;
    }
    Ok((token, server_nonce))
}

pub fn login_policy(endpoint: &Endpoint, login: &TokenPolicy) -> Option<SecurityPolicy> {
    SecurityPolicy::from_uri(match login.security_policy_uri.as_str() {
        "" => &endpoint.security_policy_uri,
        uri => uri,
    })
}

fn identity_token(
    channel: &SecureChannel,
    endpoint: &Endpoint,
    login: &TokenPolicy,
    credentials: &Credentials,
    server_nonce: &[u8],
) -> Result<IdentityToken> {
    let policy = login_policy(endpoint, login).unwrap_or(SecurityPolicy::None);
    let mut w = Writer::new();
    w.string(&login.policy_id);

    let (type_id, signature) = match credentials {
        Credentials::Anonymous => (ANONYMOUS_TOKEN, None),
        Credentials::Password { username, password } => {
            w.string(username);
            if policy == SecurityPolicy::None {
                if channel.security().is_none_or(|s| s.mode != SecurityMode::SignAndEncrypt) {
                    warn!("The OPC-UA password is sent without encryption because the server does not offer it");
                }
                w.string(password);
                w.null();
            } else {
                let server = ServerCertificate::parse(&endpoint.server_certificate)?;
                w.byte_string(Some(&policy.encrypt_password(&server.key, password, server_nonce)?));
                w.string(policy.encryption_algorithm());
            }
            (USER_NAME_TOKEN, None)
        }
        Credentials::Certificate(user) => {
            w.byte_string(Some(&user.der));
            let server = ServerCertificate::parse(&endpoint.server_certificate)?;
            (X509_TOKEN, Some(Signature::new(policy, user, &server.der, server_nonce)?))
        }
    };
    Ok(IdentityToken {
        type_id,
        body: w.buf,
        signature,
    })
}
