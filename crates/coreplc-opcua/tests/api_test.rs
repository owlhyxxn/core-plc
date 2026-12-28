mod common;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use common::{create_user_certificate, CertificateLogin, TestServer, PASSWORD, USERNAME};
use opcua::crypto::SecurityPolicy;
use coreplc::AppState;
use coreplc_opcua::OpcUaConnectionConfig;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use tower::ServiceExt;

type AppConfig = coreplc::AppConfig<OpcUaConnectionConfig>;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("coreplc-opcua-test-{}-{}", std::process::id(), n));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn server(&self) -> PathBuf {
        self.0.join("server")
    }

    fn client(&self) -> PathBuf {
        self.0.join("client")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn config(url: &str, dir: &TempDir) -> AppConfig {
    let clock = |name: &str| json!({ "node_id": format!("ns=2;s=Clock.{name}") });
    serde_json::from_value(json!({
        "server": { "port": 0 },
        "plc": {
            "connection": {
                "endpoint_url": url,
                "timeout_ms": 5000,
                "pki_dir": dir.client(),
            },
            "time_sync": {
                "year": clock("Year"), "month": clock("Month"), "day": clock("Day"),
                "hour": clock("Hour"), "minute": clock("Minute"), "second": clock("Second"),
                "millisecond": clock("Millisecond"),
            },
        },
    }))
    .unwrap()
}

async fn start(config: AppConfig) -> coreplc::Result<(AppState, Router)> {
    let (state, app) = coreplc::api::start(&config)?;
    tokio::time::sleep(Duration::from_millis(50)).await;
    read(&app, &["Line1.Word"]).await;
    Ok((state, app))
}

async fn call(app: &Router, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(format!("/api/v1/{path}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn read(app: &Router, nodes: &[&str]) -> (StatusCode, Value) {
    let nodes: Vec<_> = nodes.iter().map(|n| format!("ns=2;s={n}")).collect();
    call(app, "POST", "opcua/read", json!({ "nodes": nodes })).await
}

async fn write(app: &Router, values: &[(&str, Value)]) -> (StatusCode, Value) {
    let values: Vec<_> = values
        .iter()
        .map(|(n, v)| json!({ "node_id": format!("ns=2;s={n}"), "value": v }))
        .collect();
    call(app, "POST", "opcua/write", json!({ "values": values })).await
}

async fn connected(app: &Router) -> bool {
    call(app, "GET", "opcua/status", json!({})).await.1["connected"] == json!(true)
}

async fn wait_connected(app: &Router, expected: bool, limit: Duration) {
    let started = Instant::now();
    while connected(app).await != expected {
        assert!(started.elapsed() < limit, "connected != {expected} after {limit:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn setup() -> (TestServer, AppState, Router, TempDir) {
    let dir = TempDir::new();
    let server = TestServer::start(free_port(), &dir.server(), 20).await;
    let (state, app) = start(config(&server.endpoint_url(), &dir)).await.unwrap();
    assert!(connected(&app).await);
    (server, state, app, dir)
}

#[tokio::test]
async fn reads_each_data_type() {
    let (_server, _state, app, _dir) = setup().await;

    let (status, body) = read(
        &app,
        &["Line1.Word", "Line1.Bit", "Line1.DWord", "Line1.Temp", "Line1.Name", "Line1.Array"],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["success"], json!(true));
    let expected = [
        (json!(100), "UInt16"),
        (json!(0), "Boolean"),
        (json!(12345678), "UInt32"),
        (json!(36.5), "Float"),
        (json!("LINE-1"), "String"),
        (json!([1, 2, 3, 4, 5]), "Int16[]"),
    ];
    for (i, (value, ty)) in expected.iter().enumerate() {
        assert_eq!(&body["data"][i]["value"], value);
        assert_eq!(body["data"][i]["data_type"], json!(ty));
        assert_eq!(body["data"][i]["status"], json!("Good"));
        assert!(body["data"][i]["source_timestamp"].is_string());
    }
}

#[tokio::test]
async fn missing_node_does_not_hide_other_results() {
    let (_server, _state, app, _dir) = setup().await;

    let (status, body) = read(&app, &["Line1.Word", "Nope"]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["success"], json!(false));
    assert_eq!(body["data"][0]["value"], json!(100));
    assert_eq!(body["data"][1]["value"], Value::Null);
    assert_eq!(body["data"][1]["status"], json!("BadNodeIdUnknown"));
    assert!(connected(&app).await);
}

#[tokio::test]
async fn writes_are_read_back() {
    let (_server, _state, app, _dir) = setup().await;

    let values = [
        ("Line1.Word", json!(777)),
        ("Line1.Bit", json!(1)),
        ("Line1.DWord", json!(4_000_000_000u32)),
        ("Line1.Temp", json!(-1.5)),
        ("Line1.Name", json!("라인-2")),
        ("Line1.Array", json!([-1, 0, 32767])),
        ("Line1.NoValue", json!(-42)),
    ];
    let (status, body) = write(&app, &values).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["success"], json!(true), "{body}");

    let names: Vec<_> = values.iter().map(|(n, _)| *n).collect();
    let (_, body) = read(&app, &names).await;
    for (i, (name, value)) in values.iter().enumerate() {
        assert_eq!(&body["data"][i]["value"], value, "{name}");
    }

    assert_eq!(write(&app, &[("Line1.Bit", json!(false))]).await.1["success"], json!(true));
    assert_eq!(read(&app, &["Line1.Bit"]).await.1["data"][0]["value"], json!(0));
}

#[tokio::test]
async fn invalid_value_writes_nothing() {
    let (_server, _state, app, _dir) = setup().await;

    for bad in [
        ("Line1.Bit", json!(2)),
        ("Line1.Array", json!(1)),
        ("Line1.Temp", json!("hot")),
        ("Nope", json!(1)),
    ] {
        let (status, body) = write(&app, &[("Line1.Word", json!(1)), bad.clone()]).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(body["error"].as_str().unwrap().contains(bad.0), "{body}");
        assert_eq!(read(&app, &["Line1.Word"]).await.1["data"][0]["value"], json!(100));
    }
    let (status, _) = write(&app, &[("Line1.Word", json!(65536))]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn read_only_node_reports_status() {
    let (_server, _state, app, _dir) = setup().await;

    let (status, body) = write(&app, &[("Line1.ReadOnly", json!(8)), ("Line1.Word", json!(9))]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["success"], json!(false));
    assert!(body["data"][0]["status"].as_str().unwrap().starts_with("Bad"), "{body}");
    assert_eq!(body["data"][1]["status"], json!("Good"));
    let (_, body) = read(&app, &["Line1.ReadOnly", "Line1.Word"]).await;
    assert_eq!(body["data"][0]["value"], json!(7));
    assert_eq!(body["data"][1]["value"], json!(9));
}

#[tokio::test]
async fn request_validation() {
    let (_server, _state, app, _dir) = setup().await;

    for (path, body) in [
        ("opcua/read", json!({ "nodes": [] })),
        ("opcua/read", json!({ "nodes": ["D100"] })),
        ("opcua/read", json!({ "nodes": vec!["ns=2;s=Line1.Word"; 1001] })),
        ("opcua/write", json!({ "values": [] })),
        ("opcua/write", json!({ "values": [{ "node_id": "D100", "value": 1 }] })),
    ] {
        let (status, body) = call(&app, "POST", path, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
}

#[tokio::test]
async fn large_reads_are_split() {
    let (_server, _state, app, _dir) = setup().await;

    let mut nodes = vec!["Line1.Word"; 250];
    nodes[249] = "Line1.Name";
    let (_, body) = read(&app, &nodes).await;
    assert_eq!(body["success"], json!(true));
    assert_eq!(body["data"].as_array().unwrap().len(), 250);
    assert_eq!(body["data"][249]["value"], json!("LINE-1"));
}

#[tokio::test]
async fn reconnects_after_server_restart() {
    let (server, _state, app, dir) = setup().await;
    let port = server.port;

    server.stop().await;
    wait_connected(&app, false, Duration::from_secs(8)).await;
    let (status, _) = read(&app, &["Line1.Word"]).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);

    let _server = TestServer::start(port, &dir.server(), 20).await;
    wait_connected(&app, true, Duration::from_secs(12)).await;
    assert_eq!(read(&app, &["Line1.Word"]).await.1["data"][0]["value"], json!(100));
}

#[tokio::test]
async fn starts_without_server_and_connects_later() {
    let dir = TempDir::new();
    let port = free_port();
    let (_state, app) = start(config(&format!("opc.tcp://127.0.0.1:{port}"), &dir)).await.unwrap();
    assert!(!connected(&app).await);

    let _server = TestServer::start(port, &dir.server(), 20).await;
    wait_connected(&app, true, Duration::from_secs(12)).await;
}

#[tokio::test]
async fn username_login() {
    let dir = TempDir::new();
    let server = TestServer::start(free_port(), &dir.server(), 20).await;

    for (password, expected) in [(PASSWORD, true), ("wrong", false)] {
        let mut config = config(&server.endpoint_url(), &dir);
        config.plc.connection.username = Some(USERNAME.to_string());
        config.plc.connection.password = Some(password.to_string());
        let (state, app) = start(config).await.unwrap();
        assert_eq!(connected(&app).await, expected);
        state.shutdown().await;
    }
}

#[tokio::test]
async fn certificate_login() {
    let dir = TempDir::new();
    let registered = create_user_certificate(&dir.0.join("registered"));
    let unknown = create_user_certificate(&dir.0.join("unknown"));
    for login_policy in [
        SecurityPolicy::Basic256Sha256,
        SecurityPolicy::Aes128Sha256RsaOaep,
        SecurityPolicy::Aes256Sha256RsaPss,
    ] {
        let login = CertificateLogin::new(login_policy, &registered.0);
        let server =
            TestServer::start_with(free_port(), &dir.server(), 20, |builder| builder.with_authenticator(login)).await;
        for (policy, mode) in [("None", "None"), ("Basic256Sha256", "SignAndEncrypt")] {
            for ((cert, key), expected) in [(&registered, true), (&unknown, false)] {
                let mut config = config(&server.endpoint_url(), &dir);
                config.plc.connection.security_policy = policy.to_string();
                config.plc.connection.security_mode = mode.to_string();
                config.plc.connection.trust_server_cert = true;
                config.plc.connection.user_certificate = Some(cert.clone());
                config.plc.connection.user_private_key = Some(key.clone());
                let (state, app) = start(config).await.unwrap();
                assert_eq!(connected(&app).await, expected, "{login_policy} on {policy}/{mode}");
                if expected {
                    assert_eq!(write(&app, &[("Line1.Word", json!(77))]).await.1["success"], json!(true));
                    assert_eq!(read(&app, &["Line1.Word"]).await.1["data"][0]["value"], json!(77));
                }
                state.shutdown().await;
            }
        }
        server.stop().await;
    }
}

#[tokio::test]
async fn encrypted_connection_requires_trusted_certificate() {
    let dir = TempDir::new();
    let server = TestServer::start(free_port(), &dir.server(), 20).await;
    let mut config = config(&server.endpoint_url(), &dir);
    config.plc.connection.security_policy = "Basic256Sha256".to_string();
    config.plc.connection.security_mode = "SignAndEncrypt".to_string();

    let (state, app) = start(config.clone()).await.unwrap();
    assert!(!connected(&app).await);
    state.shutdown().await;
    let rejected = std::fs::read_dir(dir.client().join("rejected")).unwrap();
    let certs: Vec<_> = rejected.map(|e| e.unwrap().path()).collect();
    assert_eq!(certs.len(), 1);

    let trusted = dir.client().join("trusted").join(certs[0].file_name().unwrap());
    std::fs::rename(&certs[0], trusted).unwrap();
    let (_state, app) = start(config).await.unwrap();
    assert!(connected(&app).await);
    assert_eq!(write(&app, &[("Line1.Word", json!(5))]).await.1["success"], json!(true));
    assert_eq!(read(&app, &["Line1.Word"]).await.1["data"][0]["value"], json!(5));
}

#[tokio::test]
async fn every_security_policy_and_mode() {
    let dir = TempDir::new();
    let server = TestServer::start(free_port(), &dir.server(), 20).await;
    for policy in ["Basic256Sha256", "Aes128-Sha256-RsaOaep", "Aes256-Sha256-RsaPss"] {
        for mode in ["Sign", "SignAndEncrypt"] {
            let mut config = config(&server.endpoint_url(), &dir);
            config.plc.connection.security_policy = policy.to_string();
            config.plc.connection.security_mode = mode.to_string();
            config.plc.connection.trust_server_cert = true;
            config.plc.connection.username = Some(USERNAME.to_string());
            config.plc.connection.password = Some(PASSWORD.to_string());
            let (state, app) = start(config).await.unwrap();
            assert!(connected(&app).await, "{policy}/{mode}");

            let text = format!("{policy}/{mode} {}", "가나다".repeat(20_000));
            let (_, body) = write(&app, &[("Line1.Name", json!(text))]).await;
            assert_eq!(body["success"], json!(true), "{policy}/{mode}: {body}");
            let (_, body) = read(&app, &["Line1.Name"]).await;
            assert!(body["data"][0]["value"] == json!(text), "{policy}/{mode}");
            state.shutdown().await;
        }
    }
}

#[tokio::test]
async fn channel_keys_are_renewed() {
    let dir = TempDir::new();
    let server = TestServer::start_with(free_port(), &dir.server(), 20, |builder| {
        builder.max_secure_channel_token_lifetime_ms(1000)
    })
    .await;
    let mut config = config(&server.endpoint_url(), &dir);
    config.plc.connection.security_policy = "Basic256Sha256".to_string();
    config.plc.connection.security_mode = "SignAndEncrypt".to_string();
    config.plc.connection.trust_server_cert = true;
    let (_state, app) = start(config).await.unwrap();

    let started = Instant::now();
    let mut n = 0;
    while started.elapsed() < Duration::from_secs(4) {
        n += 1;
        let (_, body) = write(&app, &[("Line1.Word", json!(n))]).await;
        assert_eq!(body["success"], json!(true), "{body}");
        assert_eq!(read(&app, &["Line1.Word"]).await.1["data"][0]["value"], json!(n));
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(connected(&app).await);
}

#[tokio::test]
async fn oversized_request_is_rejected_locally() {
    let dir = TempDir::new();
    let server = TestServer::start_with(free_port(), &dir.server(), 20, |builder| {
        builder.max_message_size(100_000)
    })
    .await;
    let (_state, app) = start(config(&server.endpoint_url(), &dir)).await.unwrap();
    let (status, body) = write(&app, &[("Line1.Name", json!("x".repeat(200_000)))]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(connected(&app).await);
    assert_eq!(read(&app, &["Line1.Name"]).await.1["data"][0]["value"], json!("LINE-1"));
}

#[tokio::test]
async fn failed_login_releases_server_session() {
    let dir = TempDir::new();
    let server = TestServer::start(free_port(), &dir.server(), 1).await;
    for password in ["wrong", "wrong", PASSWORD] {
        let mut config = config(&server.endpoint_url(), &dir);
        config.plc.connection.username = Some(USERNAME.to_string());
        config.plc.connection.password = Some(password.to_string());
        let (state, app) = start(config).await.unwrap();
        assert_eq!(connected(&app).await, password == PASSWORD);
        state.shutdown().await;
    }
}

#[tokio::test]
async fn shutdown_releases_server_session() {
    let dir = TempDir::new();
    let server = TestServer::start(free_port(), &dir.server(), 1).await;
    for _ in 0..3 {
        let (state, app) = start(config(&server.endpoint_url(), &dir)).await.unwrap();
        assert!(connected(&app).await);
        state.shutdown().await;
    }
}

#[tokio::test]
async fn invalid_security_settings_fail_at_startup() {
    let dir = TempDir::new();
    for (policy, mode) in [("Basic256Sha256", "None"), ("None", "Sign"), ("Foo", "None"), ("None", "Foo")] {
        let mut config = config("opc.tcp://127.0.0.1:1", &dir);
        config.plc.connection.security_policy = policy.to_string();
        config.plc.connection.security_mode = mode.to_string();
        assert!(coreplc::api::start(&config).is_err(), "{policy}/{mode}");
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
#[tokio::test]
async fn time_sync_reads_clock_nodes() {
    let (_server, _state, app, _dir) = setup().await;

    let (status, body) = call(&app, "POST", "opcua/time_sync", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["timestamp"], json!("2026-02-11T07:55:30.123Z"));
    assert_eq!(body["values"]["year"], json!([2026]));

    write(&app, &[("Clock.Month", json!(13))]).await;
    let (status, _) = call(&app, "POST", "opcua/time_sync", json!({})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn common_plc_api() {
    let (_server, _state, app, _dir) = setup().await;
    let node = |name: &str| format!("ns=2;s={name}");
    let read = |kind: &'static str, name: &'static str, count: u32| {
        let body = json!({ "device": node(name), "count": count });
        let app = app.clone();
        async move { call(&app, "POST", &format!("plc/read/{kind}"), body).await }
    };
    let write = |kind: &'static str, name: &'static str, values: Value| {
        let body = json!({ "device": node(name), "values": values });
        let app = app.clone();
        async move { call(&app, "POST", &format!("plc/write/{kind}"), body).await }
    };

    for (kind, name, count, expected) in [
        ("word", "Line1.Word", 1, json!([100])),
        ("word", "Line1.Array", 3, json!([1, 2, 3])),
        ("dword", "Line1.DWord", 1, json!([12345678])),
        ("bit", "Line1.Bit", 1, json!([0])),
        ("string", "Line1.Name", 10, json!("LINE-1")),
        ("string", "Line1.Name", 2, json!("LINE")),
    ] {
        let (status, body) = read(kind, name, count).await;
        assert_eq!((status, &body["data"]), (StatusCode::OK, &expected), "{kind} {name}: {body}");
    }

    for (kind, name, values) in [
        ("word", "Line1.Word", json!([65535])),
        ("word", "Line1.Array", json!([65535, 1, 32768, 3, 4])),
        ("dword", "Line1.DWord", json!([4_000_000_000u32])),
        ("dword", "Line1.NoValue", json!([4_294_967_254u32])),
        ("bit", "Line1.Bit", json!([1])),
    ] {
        let (status, body) = write(kind, name, values.clone()).await;
        assert_eq!(status, StatusCode::OK, "{kind} {name}: {body}");
        let (_, body) = read(kind, name, values.as_array().unwrap().len() as u32).await;
        assert_eq!(body["data"], values, "{kind} {name}: {body}");
    }
    let (_, body) = call(&app, "POST", "opcua/read", json!({ "nodes": [node("Line1.Array"), node("Line1.NoValue")] })).await;
    assert_eq!(body["data"][0]["value"], json!([-1, 1, -32768, 3, 4]));
    assert_eq!(body["data"][1]["value"], json!(-42));

    for (kind, name, count) in [
        ("word", "Line1.Temp", 1),
        ("word", "Line1.DWord", 1),
        ("word", "Line1.Bit", 1),
        ("word", "Line1.Word", 2),
        ("bit", "Line1.Word", 1),
        ("string", "Line1.Word", 1),
    ] {
        let (status, body) = read(kind, name, count).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{kind} {name}: {body}");
    }
    assert_eq!(write("word", "Line1.Array", json!([1, 2])).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(write("word", "Line1.ReadOnly", json!([1])).await.0, StatusCode::BAD_GATEWAY);
    assert_eq!(read("word", "Nope", 1).await.0, StatusCode::BAD_GATEWAY);
    let (_, body) = call(&app, "GET", "plc/status", json!({})).await;
    assert_eq!((&body["connected"], &body["protocol"]), (&json!(true), &json!("OPC UA")));
}
