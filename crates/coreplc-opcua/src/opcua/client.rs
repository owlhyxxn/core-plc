use super::certificate::{ClientCertificate, ServerCertificate};
use super::channel::{ChannelSecurity, EndpointUrl, SecureChannel};
use super::node_id::{Identifier, NodeId};
use super::security::{SecurityMode, SecurityPolicy};
use super::service::{Endpoint, TokenPolicy, TokenType};
use super::session::{get_endpoints, login_policy, Attribute, Credentials, Session};
use super::types::{NodeValue, NodeWrite, NodeWriteResult};
use super::value::{json_to_variant, type_name, variant_to_json, Shape, TargetType};
use super::variant::{BuiltinType, DataValue, Variant};
use crate::config::OpcUaConnectionConfig;
use crate::error::{Error, Result};
use std::sync::Arc;
use std::time::Duration;
use tracing::{info, warn};

pub struct OpcUaClient {
    config: OpcUaConnectionConfig,
    url: EndpointUrl,
    policy: SecurityPolicy,
    mode: SecurityMode,
    certificate: Option<Arc<ClientCertificate>>,
    credentials: Credentials,
    timeout: Duration,
    session: Option<Session>,
}

impl OpcUaClient {
    pub fn new(config: OpcUaConnectionConfig, timeout: Duration) -> Result<Self> {
        let url = EndpointUrl::parse(&config.endpoint_url).ok_or_else(|| {
            Error::Config(format!(
                "Invalid endpoint_url: {} (expected opc.tcp://host:port)",
                config.endpoint_url
            ))
        })?;
        let policy = SecurityPolicy::from_name(&config.security_policy)
            .ok_or_else(|| Error::Config(format!("Unsupported security_policy: {}", config.security_policy)))?;
        let mode = SecurityMode::from_name(&config.security_mode)
            .ok_or_else(|| Error::Config(format!("Unsupported security_mode: {}", config.security_mode)))?;
        if (policy == SecurityPolicy::None) != (mode == SecurityMode::None) {
            return Err(Error::Config(format!(
                "security_policy {} cannot be used with security_mode {}",
                config.security_policy, config.security_mode
            )));
        }
        let credentials = credentials(&config)?;
        let certificate = match policy {
            SecurityPolicy::None => None,
            _ => Some(Arc::new(ClientCertificate::load_or_create(&config.pki_dir)?)),
        };

        Ok(Self {
            url,
            policy,
            mode,
            certificate,
            credentials,
            timeout,
            session: None,
            config,
        })
    }

    pub async fn connect(&mut self) -> Result<()> {
        info!(
            "Attempting to connect to OPC-UA server: {} (policy={}, mode={})",
            self.config.endpoint_url, self.config.security_policy, self.config.security_mode
        );
        self.close_session().await;

        let result = match tokio::time::timeout(self.timeout, self.open_session()).await {
            Ok(result) => result,
            Err(_) => Err(Error::Timeout(format!(
                "Connection timeout to OPC-UA server {}",
                self.config.endpoint_url
            ))),
        };

        match &result {
            Ok(()) => info!("OPC-UA connection established: {}", self.config.endpoint_url),
            Err(_) => self.close_session().await,
        }
        result
    }

    async fn open_session(&mut self) -> Result<()> {
        let mut channel = SecureChannel::open(&self.url, None, self.timeout).await?;
        let endpoints = get_endpoints(&mut channel, &self.url).await?;
        let (endpoint, login) = self.select_endpoint(&endpoints)?;

        if let Some(client) = &self.certificate {
            channel.close().await;
            let server = ServerCertificate::parse(&endpoint.server_certificate)?;
            server.check_trust(&self.config.pki_dir, self.config.trust_server_cert)?;
            let security = ChannelSecurity {
                policy: self.policy,
                mode: self.mode,
                client: client.clone(),
                server,
            };
            channel = SecureChannel::open(&self.url, Some(security), self.timeout).await?;
        }

        let session = Session::open(
            channel,
            &self.url,
            endpoint,
            login,
            &self.credentials,
            self.timeout,
        )
        .await?;
        self.session = Some(session);
        Ok(())
    }

    fn select_endpoint<'a>(&self, endpoints: &'a [Endpoint]) -> Result<(&'a Endpoint, &'a TokenPolicy)> {
        let token_type = self.credentials.token_type();
        let policy_uri = self.policy.uri();

        endpoints
            .iter()
            .filter(|e| e.transport_profile_uri.is_empty() || e.transport_profile_uri.contains("uatcp"))
            .filter(|e| e.security_mode == self.mode as i32 && e.security_policy_uri == policy_uri)
            .flat_map(|e| e.tokens.iter().map(move |t| (e, t)))
            .filter(|(_, t)| t.token_type == token_type)
            .filter(|(e, t)| match self.credentials {
                Credentials::Anonymous => true,
                Credentials::Password { .. } => login_policy(e, t).is_some(),
                Credentials::Certificate(_) => login_policy(e, t).is_some_and(|p| p != SecurityPolicy::None),
            })
            .min_by_key(|(e, t)| login_policy(e, t) == Some(SecurityPolicy::None))
            .ok_or_else(|| {
                Error::Connection(format!(
                    "Server has no endpoint for {}/{} with {:?} login. Available: [{}]",
                    self.config.security_policy,
                    self.config.security_mode,
                    token_type,
                    describe(endpoints)
                ))
            })
    }

    pub async fn close_session(&mut self) {
        if let Some(session) = self.session.take() {
            info!("Closing OPC-UA session: {}", self.config.endpoint_url);
            if tokio::time::timeout(Duration::from_secs(1), session.close()).await.is_err() {
                warn!("OPC-UA session close timed out");
            }
        }
    }

    fn session(&mut self) -> Result<&mut Session> {
        self.session
            .as_mut()
            .ok_or_else(|| Error::Connection("OPC-UA server is not connected".to_string()))
    }

    pub async fn read(&mut self, nodes: &[NodeId]) -> Result<Vec<NodeValue>> {
        info!("Reading from OPC-UA: nodes={}", nodes.len());

        let items: Vec<_> = nodes.iter().map(|n| (n, Attribute::Value)).collect();
        let values = self.session()?.read(&items).await?;
        let results: Vec<_> = nodes.iter().zip(&values).map(|(n, v)| node_value(n, v)).collect();

        info!(
            "OPC-UA read completed: nodes={}, failed={}",
            results.len(),
            results.iter().filter(|r| !r.ok).count()
        );
        Ok(results)
    }

    pub async fn write(&mut self, writes: &[NodeWrite]) -> Result<Vec<NodeWriteResult>> {
        info!("Writing to OPC-UA: nodes={}", writes.len());

        let items: Vec<_> = writes
            .iter()
            .flat_map(|w| {
                [Attribute::Value, Attribute::DataType, Attribute::ValueRank].map(|a| (&w.node_id, a))
            })
            .collect();
        let attributes = self.session()?.read(&items).await?;

        let mut errors = Vec::new();
        let mut to_write = Vec::with_capacity(writes.len());
        for (w, attrs) in writes.iter().zip(attributes.chunks_exact(3)) {
            let converted = target_type(&attrs[0], &attrs[1], &attrs[2])
                .and_then(|target| json_to_variant(&w.value, target));
            match converted {
                Ok(v) => to_write.push((&w.node_id, v)),
                Err(e) => errors.push(format!("{}: {}", w.node_id, e)),
            }
        }
        if !errors.is_empty() {
            return Err(Error::InvalidRequest(format!(
                "nothing was written: {}",
                errors.join("; ")
            )));
        }

        let statuses = self.session()?.write(&to_write).await?;
        let results: Vec<_> = writes
            .iter()
            .zip(statuses)
            .map(|(w, s)| NodeWriteResult {
                node_id: w.node_id.to_string(),
                status: s.to_string(),
                ok: s.is_good(),
            })
            .collect();
        info!(
            "OPC-UA write completed: nodes={}, failed={}",
            results.len(),
            results.iter().filter(|r| !r.ok).count()
        );
        Ok(results)
    }

    pub async fn keep_alive(&mut self) -> Result<()> {
        self.session()?.keep_alive().await
    }
}

fn credentials(config: &OpcUaConnectionConfig) -> Result<Credentials> {
    let error = |msg: &str| Err(Error::Config(msg.to_string()));
    match (
        &config.username,
        &config.password,
        &config.user_certificate,
        &config.user_private_key,
    ) {
        (None, None, None, None) => Ok(Credentials::Anonymous),
        (Some(username), password, None, None) => Ok(Credentials::Password {
            username: username.clone(),
            password: password.clone().unwrap_or_default(),
        }),
        (None, None, Some(cert), Some(key)) => {
            Ok(Credentials::Certificate(Box::new(ClientCertificate::load(cert, key)?)))
        }
        (None, Some(_), None, None) => error("password is set without username"),
        (None, None, _, _) => error("both user_certificate and user_private_key are required"),
        _ => error("username/password and user_certificate/user_private_key cannot be used together"),
    }
}

fn describe(endpoints: &[Endpoint]) -> String {
    fn policy_name(uri: &str) -> &str {
        uri.rsplit('#').next().unwrap_or_default()
    }
    let describe_login = |t: &TokenPolicy| match t.security_policy_uri.as_str() {
        uri if t.token_type != TokenType::Anonymous && !uri.is_empty() => {
            format!("{:?}:{}", t.token_type, policy_name(uri))
        }
        _ => format!("{:?}", t.token_type),
    };
    let describe_one = |e: &Endpoint| {
        let policy = policy_name(&e.security_policy_uri);
        let mode = match e.security_mode {
            1 => "None",
            2 => "Sign",
            3 => "SignAndEncrypt",
            _ => "Invalid",
        };
        let mut logins: Vec<String> = Vec::new();
        for login in e.tokens.iter().map(describe_login) {
            if !logins.contains(&login) {
                logins.push(login);
            }
        }
        format!("{}/{}({})", policy, mode, logins.join(","))
    };
    endpoints.iter().map(describe_one).collect::<Vec<_>>().join(", ")
}

fn node_value(node: &NodeId, dv: &DataValue) -> NodeValue {
    let (value, error) = match variant_to_json(&dv.value) {
        Ok(value) => (value, None),
        Err(e) => (serde_json::Value::Null, Some(e)),
    };
    NodeValue {
        node_id: node.to_string(),
        value,
        data_type: type_name(&dv.value),
        status: dv.status.to_string(),
        source_timestamp: dv.source_timestamp.map(Into::into),
        ok: dv.status.is_good() && error.is_none(),
        error,
    }
}

fn target_type(
    value: &DataValue,
    data_type: &DataValue,
    value_rank: &DataValue,
) -> std::result::Result<TargetType, String> {
    let rank = match value_rank.value {
        Variant::Int32(n) => n,
        _ => -2,
    };
    if rank > 1 {
        return Err("writing multi-dimensional arrays is not supported".to_string());
    }
    let shape = match rank {
        -1 => Shape::Scalar,
        0 | 1 => Shape::Array,
        _ => Shape::Any,
    };

    if let Some(scalar) = value.value.builtin_type() {
        return Ok(TargetType { scalar, shape });
    }

    if data_type.status.is_bad() {
        return Err(data_type.status.to_string());
    }
    let builtin = match &data_type.value {
        Variant::NodeId(NodeId {
            namespace: 0,
            identifier: Identifier::Numeric(n),
        }) => BuiltinType::from_id(*n),
        _ => None,
    };
    builtin
        .map(|scalar| TargetType { scalar, shape })
        .ok_or_else(|| "cannot determine the data type of the node".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn client(connection: serde_json::Value) -> OpcUaClient {
        try_client(connection).unwrap()
    }

    fn try_client(connection: serde_json::Value) -> Result<OpcUaClient> {
        let mut config = json!({ "endpoint_url": "opc.tcp://127.0.0.1" });
        config.as_object_mut().unwrap().extend(connection.as_object().unwrap().clone());
        OpcUaClient::new(serde_json::from_value(config).unwrap(), Duration::from_secs(5))
    }

    fn login(policy_id: &str, token_type: TokenType, policy: &str) -> TokenPolicy {
        TokenPolicy {
            policy_id: policy_id.to_string(),
            token_type,
            security_policy_uri: match policy {
                "" => String::new(),
                _ => format!("http://opcfoundation.org/UA/SecurityPolicy#{policy}"),
            },
        }
    }

    fn endpoint(mode: i32, policy: &str, tokens: Vec<TokenPolicy>) -> Endpoint {
        Endpoint {
            server_certificate: Vec::new(),
            security_mode: mode,
            security_policy_uri: format!("http://opcfoundation.org/UA/SecurityPolicy#{policy}"),
            tokens,
            transport_profile_uri: "http://opcfoundation.org/UA-Profile/Transport/uatcp-uasc-uabinary".to_string(),
        }
    }

    #[test]
    fn password_encryption_is_preferred() {
        let endpoints = [
            endpoint(3, "Basic256Sha256", vec![login("secure", TokenType::UserName, "")]),
            endpoint(
                1,
                "None",
                vec![
                    login("anonymous", TokenType::Anonymous, ""),
                    login("plain", TokenType::UserName, ""),
                    login("old", TokenType::UserName, "Basic128Rsa15"),
                    login("encrypted", TokenType::UserName, "Basic256Sha256"),
                ],
            ),
        ];
        let user = client(json!({ "username": "u", "password": "p" }));
        assert_eq!(user.select_endpoint(&endpoints).unwrap().1.policy_id, "encrypted");
        let anonymous = client(json!({}));
        assert_eq!(anonymous.select_endpoint(&endpoints).unwrap().1.policy_id, "anonymous");
    }

    #[test]
    fn unavailable_login_lists_what_the_server_offers() {
        let endpoints = [
            endpoint(1, "None", vec![login("a", TokenType::Anonymous, "None")]),
            endpoint(
                2,
                "Basic256Sha256",
                vec![
                    login("u", TokenType::UserName, ""),
                    login("c", TokenType::Certificate, "Basic128Rsa15"),
                    login("u2", TokenType::UserName, ""),
                ],
            ),
        ];
        let e = client(json!({ "username": "u" })).select_endpoint(&endpoints).unwrap_err().to_string();
        assert!(
            e.contains("None/None(Anonymous), Basic256Sha256/Sign(UserName,Certificate:Basic128Rsa15)"),
            "{e}"
        );
    }

    #[test]
    fn certificate_login_settings() {
        let dir = std::env::temp_dir().join(format!("coreplc-opcua-user-{}", std::process::id()));
        ClientCertificate::load_or_create(&dir).unwrap();
        let (cert, key) = (dir.join("own/cert.der"), dir.join("private/private.pem"));
        let user = client(json!({ "user_certificate": cert, "user_private_key": key }));

        let mut endpoints = [endpoint(
            1,
            "None",
            vec![
                login("unsigned", TokenType::Certificate, ""),
                login("old", TokenType::Certificate, "Basic128Rsa15"),
                login("signed", TokenType::Certificate, "Basic256Sha256"),
            ],
        )];
        assert_eq!(user.select_endpoint(&endpoints).unwrap().1.policy_id, "signed");
        endpoints[0].tokens.pop();
        assert!(user.select_endpoint(&endpoints).is_err());

        for (connection, message) in [
            (json!({ "user_certificate": cert }), "both user_certificate and user_private_key"),
            (json!({ "user_private_key": key }), "both user_certificate and user_private_key"),
            (
                json!({ "username": "u", "user_certificate": cert, "user_private_key": key }),
                "cannot be used together",
            ),
            (json!({ "password": "p" }), "without username"),
            (
                json!({ "user_certificate": dir.join("none.der"), "user_private_key": key }),
                "none.der",
            ),
        ] {
            let e = try_client(connection).err().unwrap().to_string();
            assert!(e.contains(message), "{e}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
