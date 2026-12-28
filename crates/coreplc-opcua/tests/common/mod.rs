use opcua::crypto::{CertificateStore, SecurityPolicy, Thumbprint, X509Data};
use opcua::nodes::{AccessLevel, ReferenceDirection};
use opcua::server::address_space::VariableBuilder;
use opcua::server::diagnostics::NamespaceMetadata;
use opcua::server::node_manager::memory::{simple_node_manager, SimpleNodeManager};
use opcua::server::authenticator::{AuthManager, UserToken};
use opcua::server::{ServerBuilder, ServerEndpoint, ServerHandle, ServerUserToken, ANONYMOUS_USER_TOKEN_ID};
use opcua::types::{
    Array, DataTypeId, DataValue, Error, MessageSecurityMode, NodeId, ObjectId, ReferenceTypeId, StatusCode,
    UserTokenPolicy, UserTokenType, Variant, VariantScalarTypeId,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::task::JoinHandle;

const NAMESPACE: &str = "urn:coreplc-opcua:test-server";
pub const USERNAME: &str = "operator";
pub const PASSWORD: &str = "operator-pw";

pub struct TestServer {
    pub port: u16,
    handle: ServerHandle,
    task: JoinHandle<()>,
}

impl TestServer {
    pub async fn start(port: u16, pki_dir: &Path, max_sessions: usize) -> Self {
        Self::start_with(port, pki_dir, max_sessions, |builder| builder).await
    }

    pub async fn start_with(
        port: u16,
        pki_dir: &Path,
        max_sessions: usize,
        customize: impl FnOnce(ServerBuilder) -> ServerBuilder,
    ) -> Self {
        let users = &[ANONYMOUS_USER_TOKEN_ID, "operator_token"] as &[&str];
        let mut builder = ServerBuilder::new()
            .application_name("coreplc-opcua Test Server")
            .application_uri("urn:coreplc-opcua-test-server")
            .product_uri("urn:coreplc-opcua-test-server")
            .host("127.0.0.1")
            .port(port)
            .pki_dir(pki_dir)
            .certificate_path("own/cert.der")
            .private_key_path("private/private.pem")
            .create_sample_keypair(true)
            .trust_client_certs(true)
            .max_sessions(max_sessions)
            .max_string_length(1_000_000)
            .add_user_token("operator_token", ServerUserToken::user_pass(USERNAME, PASSWORD))
            .add_endpoint("none", ("/", SecurityPolicy::None, MessageSecurityMode::None, users))
            .discovery_urls(vec!["/".to_string()])
            .with_node_manager(simple_node_manager(
                NamespaceMetadata {
                    namespace_uri: NAMESPACE.to_string(),
                    ..Default::default()
                },
                "plc",
            ));
        for (id, policy) in [
            ("basic256sha256", SecurityPolicy::Basic256Sha256),
            ("aes128", SecurityPolicy::Aes128Sha256RsaOaep),
            ("aes256", SecurityPolicy::Aes256Sha256RsaPss),
        ] {
            for mode in [MessageSecurityMode::Sign, MessageSecurityMode::SignAndEncrypt] {
                builder = builder.add_endpoint(format!("{id}-{mode}"), ("/", policy, mode, users));
            }
        }
        let (server, handle) = customize(builder).build().expect("test server config");

        let nodes = handle.node_managers().get_of_type::<SimpleNodeManager>().unwrap();
        let ns = handle.get_namespace_index(NAMESPACE).unwrap();
        assert_eq!(ns, 2, "the docs and examples use ns=2");

        let array = |values: Vec<Variant>| {
            Variant::from(Array::new(VariantScalarTypeId::Int16, values).unwrap())
        };
        add(&nodes, ns, "Line1.Word", DataTypeId::UInt16, Variant::from(100u16), true);
        add(&nodes, ns, "Line1.Bit", DataTypeId::Boolean, Variant::from(false), true);
        add(&nodes, ns, "Line1.DWord", DataTypeId::UInt32, Variant::from(12345678u32), true);
        add(&nodes, ns, "Line1.Temp", DataTypeId::Float, Variant::from(36.5f32), true);
        add(&nodes, ns, "Line1.Name", DataTypeId::String, Variant::from("LINE-1"), true);
        add(
            &nodes,
            ns,
            "Line1.Array",
            DataTypeId::Int16,
            array((1..=5i16).map(Variant::from).collect()),
            true,
        );
        add(&nodes, ns, "Line1.NoValue", DataTypeId::Int32, Variant::Empty, true);
        add(&nodes, ns, "Line1.ReadOnly", DataTypeId::UInt16, Variant::from(7u16), false);
        for (name, value) in [
            ("Year", 2026u16),
            ("Month", 2),
            ("Day", 11),
            ("Hour", 16),
            ("Minute", 55),
            ("Second", 30),
            ("Millisecond", 123),
        ] {
            add(&nodes, ns, &format!("Clock.{name}"), DataTypeId::UInt16, Variant::from(value), true);
        }

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .unwrap_or_else(|e| panic!("cannot start the server on port {port}: {e}"));
        let task = tokio::spawn(async move {
            if let Err(e) = server.run_with(listener).await {
                eprintln!("test server stopped: {e}");
            }
        });
        while handle.info().port.load(std::sync::atomic::Ordering::Relaxed) == 0 {
            assert!(!task.is_finished(), "the server on port {port} stopped while starting");
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        Self { port, handle, task }
    }

    pub fn endpoint_url(&self) -> String {
        format!("opc.tcp://127.0.0.1:{}", self.port)
    }

    #[allow(dead_code)]
    pub async fn stop(self) {
        self.handle.cancel();
        let _ = self.task.await;
    }
}

#[allow(dead_code)]
pub struct CertificateLogin {
    policy: SecurityPolicy,
    registered: Thumbprint,
}

#[allow(dead_code)]
impl CertificateLogin {
    pub fn new(policy: SecurityPolicy, user_certificate: &Path) -> Arc<Self> {
        let registered = CertificateStore::read_cert(user_certificate).unwrap().thumbprint();
        Arc::new(Self { policy, registered })
    }
}

#[async_trait::async_trait]
impl AuthManager for CertificateLogin {
    async fn authenticate_x509_identity_token(
        &self,
        _: &ServerEndpoint,
        user: &Thumbprint,
    ) -> Result<UserToken, Error> {
        if *user != self.registered {
            return Err(Error::new(StatusCode::BadIdentityTokenRejected, "unknown user certificate"));
        }
        Ok(UserToken("certificate-user".to_string()))
    }

    fn user_token_policies(&self, _: &ServerEndpoint) -> Vec<UserTokenPolicy> {
        vec![UserTokenPolicy {
            policy_id: "x509".into(),
            token_type: UserTokenType::Certificate,
            security_policy_uri: self.policy.to_uri().into(),
            ..Default::default()
        }]
    }
}

#[allow(dead_code)]
pub fn create_user_certificate(dir: &Path) -> (PathBuf, PathBuf) {
    std::fs::create_dir_all(dir).unwrap();
    let (cert, key) = (dir.join("user.der"), dir.join("user.pem"));
    CertificateStore::create_certificate_and_key(&X509Data::sample_cert(), true, &cert, &key).unwrap();
    (cert, key)
}

fn add(nodes: &SimpleNodeManager, ns: u16, name: &str, data_type: DataTypeId, value: Variant, writable: bool) {
    let id = NodeId::new(ns, name.to_string());
    let expected = value.scalar_type_id().or(match data_type {
        DataTypeId::Int32 => Some(VariantScalarTypeId::Int32),
        _ => None,
    });
    let is_array = matches!(value, Variant::Array(_));
    let access = if writable {
        AccessLevel::CURRENT_READ | AccessLevel::CURRENT_WRITE
    } else {
        AccessLevel::CURRENT_READ
    };

    {
        let space = nodes.address_space();
        let mut space = space.write();
        VariableBuilder::new(&id, name, name)
            .data_type(data_type)
            .value_rank(if is_array { 1 } else { -1 })
            .value(value.clone())
            .access_level(access)
            .user_access_level(access)
            .reference(ObjectId::ObjectsFolder, ReferenceTypeId::Organizes, ReferenceDirection::Inverse)
            .insert(&mut *space);
    }

    let store = Arc::new(Mutex::new(DataValue::new_now(value)));
    let read_store = store.clone();
    nodes
        .inner()
        .add_read_callback(id.clone(), move |_, _, _| Ok(read_store.lock().unwrap().clone()));
    nodes.inner().add_write_callback(id, move |dv, _| {
        let v = dv.value.unwrap_or(Variant::Empty);
        if v.scalar_type_id() != expected || matches!(v, Variant::Array(_)) != is_array {
            return StatusCode::BadTypeMismatch;
        }
        *store.lock().unwrap() = DataValue::new_now(v);
        StatusCode::Good
    });
}
