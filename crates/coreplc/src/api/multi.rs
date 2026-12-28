use super::models::{NamedStatus, PlcsResponse, ReloadResponse};
use super::{health_route, require_token, AppState, PreparedPlc};
use crate::config::{ApiToken, ConnectionConfig, NamedPlc, Plcs, RawValue, ServerSettings, Settings};
use crate::error::{Error, Result};
use crate::logging;
use axum::extract::{Request, State};
use axum::http::uri::PathAndQuery;
use axum::http::Uri;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use tokio::sync::Mutex;
use tokio::task::JoinSet;
use tower::ServiceExt;
use tracing::info;

type Load<C> = Box<dyn Fn() -> std::result::Result<Settings<C>, String> + Send + Sync>;

pub struct PlcSet<C> {
    plcs: RwLock<BTreeMap<Arc<str>, Running>>,
    server: ServerSettings,
    load: Load<C>,
    changing: Mutex<()>,
}

struct Running {
    raw: RawValue,
    state: AppState,
    router: Router,
}

struct Prepared {
    name: Arc<str>,
    raw: RawValue,
    plc: PreparedPlc,
}

impl Prepared {
    fn new<C: ConnectionConfig>(name: String, plc: NamedPlc<C>, token: Option<ApiToken>) -> Result<Self> {
        let prepared = PreparedPlc::new(&plc.config, token)
            .map_err(|e| Error::Config(format!("plcs.{name}: {e}")))?;
        Ok(Self { name: name.into(), raw: plc.raw, plc: prepared })
    }

    fn start(self) -> (Arc<str>, Running) {
        info!("PLC configuration: {} = {} {}:{}", self.name, self.plc.protocol, self.plc.host, self.plc.port);
        let (state, router) = self.plc.start(Some(self.name.clone()));
        (self.name, Running { raw: self.raw, state, router })
    }
}

fn check_passwords<C: ConnectionConfig>(plcs: &BTreeMap<String, NamedPlc<C>>) -> Result<()> {
    let mut users: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (name, plc) in plcs {
        if let Some(env) = plc.config.connection.password_env() {
            users.entry(env).or_default().push(name);
        }
    }
    match users.into_iter().find(|(_, names)| names.len() > 1) {
        Some((env, names)) => Err(Error::Config(format!(
            "{env} cannot be shared by {}: set the password for each PLC in the config file",
            names.join(", ")
        ))),
        None => Ok(()),
    }
}

pub fn start<C: ConnectionConfig>(
    plcs: BTreeMap<String, NamedPlc<C>>,
    server: ServerSettings,
    load: Load<C>,
) -> Result<(Arc<PlcSet<C>>, Router)> {
    check_passwords(&plcs)?;
    let token = server.api.token.clone();
    let prepared = plcs
        .into_iter()
        .map(|(name, plc)| Prepared::new(name, plc, token.clone()))
        .collect::<Result<Vec<_>>>()?;
    let set = Arc::new(PlcSet {
        plcs: RwLock::new(prepared.into_iter().map(Prepared::start).collect()),
        server,
        load,
        changing: Mutex::new(()),
    });

    let routes = Router::new()
        .route("/api/v1/plcs", get(list::<C>))
        .route("/api/v1/reload", post(reload::<C>));
    let router = require_token(routes, token)
        .merge(health_route())
        .fallback(dispatch::<C>)
        .with_state(set.clone());
    Ok((set, router))
}

async fn list<C: ConnectionConfig>(State(set): State<Arc<PlcSet<C>>>) -> Json<PlcsResponse> {
    let plcs = set
        .read()
        .iter()
        .map(|(name, plc)| NamedStatus { name: name.to_string(), status: plc.state.status() })
        .collect();
    Json(PlcsResponse { plcs })
}

async fn reload<C: ConnectionConfig>(State(set): State<Arc<PlcSet<C>>>) -> Result<Json<ReloadResponse>> {
    tokio::spawn(async move { set.reload().await })
        .await
        .map_err(|e| Error::Internal(format!("Reload failed: {e}")))?
        .map(Json)
}

async fn dispatch<C: ConnectionConfig>(State(set): State<Arc<PlcSet<C>>>, mut request: Request) -> Response {
    let path = request.uri().path().trim_start_matches('/');
    let (name, rest) = path.split_once('/').unwrap_or((path, ""));
    let key = name.to_ascii_lowercase();
    let found = set.read().get_key_value(key.as_str()).map(|(name, plc)| (name.clone(), plc.router.clone()));
    let Some((name, router)) = found else {
        let message = match key.as_str() {
            "api" => "Put the PLC name first: /{name}/api/v1/... (see /api/v1/plcs)".to_string(),
            _ => format!("Unknown PLC: {name:?}"),
        };
        return Error::NotFound(message).into_response();
    };

    let query = request.uri().query().map(|query| format!("?{query}")).unwrap_or_default();
    let mut parts = request.uri().clone().into_parts();
    parts.path_and_query = PathAndQuery::try_from(format!("/{rest}{query}")).ok();
    let Ok(uri) = Uri::from_parts(parts) else {
        return Error::InvalidRequest("Invalid path".to_string()).into_response();
    };
    *request.uri_mut() = uri;
    match logging::for_plc(name, router.oneshot(request)).await {
        Ok(response) => response,
        Err(never) => match never {},
    }
}

struct Changes {
    prepared: Vec<Prepared>,
    response: ReloadResponse,
}

impl<C: ConnectionConfig> PlcSet<C> {
    fn read(&self) -> RwLockReadGuard<'_, BTreeMap<Arc<str>, Running>> {
        self.plcs.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, BTreeMap<Arc<str>, Running>> {
        self.plcs.write().unwrap_or_else(PoisonError::into_inner)
    }

    pub async fn shutdown(&self) {
        let _changing = self.changing.lock().await;
        let states: Vec<_> = self.read().values().map(|plc| plc.state.clone()).collect();
        shutdown_all(states).await;
    }

    async fn reload(self: Arc<Self>) -> Result<ReloadResponse> {
        let _changing = self.changing.lock().await;
        let set = self.clone();
        let Changes { prepared, response } = tokio::task::spawn_blocking(move || set.changes())
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
            .map_err(|e| Error::InvalidRequest(format!("The config was not applied: {e}")))?;

        let mut old = Vec::new();
        {
            let mut plcs = self.write();
            for name in &response.removed {
                old.extend(plcs.remove(name.as_str()).map(|plc| plc.state));
            }
            old.extend(prepared.iter().filter_map(|new| plcs.get(&new.name)).map(|plc| plc.state.clone()));
        }
        shutdown_all(old).await;
        for new in prepared {
            let (name, plc) = new.start();
            self.write().insert(name, plc);
        }
        info!(
            "Config reloaded: added={:?}, changed={:?}, removed={:?}, restart_required={:?}",
            response.added, response.changed, response.removed, response.restart_required
        );
        Ok(response)
    }

    fn changes(&self) -> std::result::Result<Changes, String> {
        let Settings { server, plcs } = (self.load)()?;
        let Plcs::Many(plcs) = plcs else {
            return Err("restart the program to stop using `plcs`".to_string());
        };

        check_passwords(&plcs).map_err(|e| e.to_string())?;

        let mut response = ReloadResponse { success: true, ..Default::default() };
        let mut prepared = Vec::new();
        response.removed =
            self.read().keys().filter(|name| !plcs.contains_key(&***name)).map(|name| name.to_string()).collect();
        for (name, plc) in plcs {
            let same = self.read().get(name.as_str()).map(|running| running.raw == plc.raw);
            match same {
                Some(true) => {
                    response.unchanged.push(name);
                    continue;
                }
                Some(false) => response.changed.push(name.clone()),
                None => response.added.push(name.clone()),
            }
            let token = self.server.api.token.clone();
            prepared.push(Prepared::new(name, plc, token).map_err(|e| e.to_string())?);
        }
        response.restart_required =
            server.raw.iter().filter(|(key, value)| self.server.raw.get(*key) != Some(value)).map(|(key, _)| *key).collect();
        Ok(Changes { prepared, response })
    }
}

async fn shutdown_all(states: Vec<AppState>) {
    let mut tasks = JoinSet::new();
    for state in states {
        tasks.spawn(async move { state.shutdown().await });
    }
    while tasks.join_next().await.is_some() {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ConfigFormat;
    use crate::driver::PlcDriver;
    use async_trait::async_trait;
    use axum::body::{to_bytes, Body};
    use axum::http::StatusCode;
    use serde_json::{json, Value};
    use std::sync::Mutex as StdMutex;
    use std::time::Duration;

    type Log = Arc<StdMutex<Vec<String>>>;

    #[derive(Debug, serde::Deserialize)]
    struct Connection {
        host: String,
        #[serde(default)]
        broken: bool,
        #[serde(default)]
        needs_password: bool,
    }

    struct Fake {
        host: String,
        log: Log,
    }

    #[async_trait]
    impl PlcDriver for Fake {
        async fn connect(&mut self) -> Result<()> {
            self.log.lock().unwrap().push(format!("+{}", self.host));
            Ok(())
        }
        async fn disconnect(&mut self) {
            self.log.lock().unwrap().push(format!("-{}", self.host));
        }
        async fn read_words(&mut self, device: &str, count: usize) -> Result<Vec<u16>> {
            match self.host.as_str() {
                "slow" => tokio::time::sleep(Duration::from_secs(60)).await,
                "crash" => panic!("bug"),
                _ => {}
            }
            Ok(vec![device.len() as u16; count])
        }
        async fn write_words(&mut self, _: &str, _: &[u16]) -> Result<()> {
            Ok(())
        }
        async fn read_bits(&mut self, _: &str, _: usize) -> Result<Vec<bool>> {
            Ok(Vec::new())
        }
        async fn write_bits(&mut self, _: &str, _: &[bool]) -> Result<()> {
            Ok(())
        }
        async fn read_string(&mut self, _: &str, _: usize) -> Result<String> {
            Ok(self.host.clone())
        }
    }

    impl ConnectionConfig for Connection {
        fn protocol(&self) -> &'static str {
            "FAKE"
        }
        fn endpoint(&self) -> (&str, u16) {
            (&self.host, 1)
        }
        fn password_env(&self) -> Option<&'static str> {
            self.needs_password.then_some("FAKE_PASSWORD")
        }
        fn driver(&self, _: Duration) -> Result<Box<dyn PlcDriver>> {
            if self.broken {
                return Err(Error::Config("broken setting".to_string()));
            }
            Ok(Box::new(Fake { host: self.host.clone(), log: DRIVER_LOG.lock().unwrap().clone() }))
        }
    }

    static DRIVER_LOG: std::sync::LazyLock<StdMutex<Log>> = std::sync::LazyLock::new(Default::default);
    static ONE_AT_A_TIME: Mutex<()> = Mutex::const_new(());

    struct Server {
        app: Router,
        set: Arc<PlcSet<Connection>>,
        file: Arc<StdMutex<String>>,
        log: Log,
        _guard: tokio::sync::MutexGuard<'static, ()>,
    }

    impl Server {
        async fn start(yaml: &str) -> Self {
            let guard = ONE_AT_A_TIME.lock().await;
            let log = Log::default();
            *DRIVER_LOG.lock().unwrap() = log.clone();
            let file = Arc::new(StdMutex::new(yaml.to_string()));
            let source = file.clone();
            let load = move || {
                let yaml = source.lock().unwrap().clone();
                Settings::<Connection>::from_yaml_with(&yaml, &ConfigFormat::STANDARD, |_| None)
                    .map_err(|e| e.to_string())
            };
            let Settings { server, plcs: Plcs::Many(plcs) } = load().unwrap() else { panic!() };
            let (set, app) = super::start(plcs, server, Box::new(load)).unwrap();
            let server = Self { app, set, file, log, _guard: guard };
            server.settle().await;
            server
        }

        async fn settle(&self) {
            while !self.set.read().values().all(|plc| plc.state.is_connected()) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        }

        async fn call(&self, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
            self.call_with(method, path, body, None).await
        }

        async fn call_with(&self, method: &str, path: &str, body: Value, token: Option<&str>) -> (StatusCode, Value) {
            let mut request =
                Request::builder().method(method).uri(path).header("content-type", "application/json");
            if let Some(token) = token {
                request = request.header("authorization", format!("Bearer {token}"));
            }
            let request = request.body(Body::from(body.to_string())).unwrap();
            let response = self.app.clone().oneshot(request).await.unwrap();
            let status = response.status();
            let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
        }

        async fn read_name(&self, path: &str) -> (StatusCode, Value) {
            let (status, body) = self.call("POST", path, json!({"device": "D0", "count": 1})).await;
            (status, body["data"].clone())
        }

        async fn reload(&self, yaml: &str) -> (StatusCode, Value) {
            *self.file.lock().unwrap() = yaml.to_string();
            self.log.lock().unwrap().clear();
            let result = self.call("POST", "/api/v1/reload", json!({})).await;
            self.settle().await;
            result
        }

        fn log(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
    }

    const TWO: &str = "{plcs: {press1: {connection: {host: a}}, line2: {connection: {host: b}}}}";

    #[tokio::test]
    async fn routes_requests_by_name() {
        let server = Server::start(TWO).await;
        for (path, expected) in [
            ("/press1/api/v1/plc/read/string", json!("a")),
            ("/line2/api/v1/plc/read/string", json!("b")),
            ("/Line2/api/v1/plc/read/string?x=1", json!("b")),
        ] {
            assert_eq!(server.read_name(path).await, (StatusCode::OK, expected), "{path}");
        }
        for path in ["/press9/api/v1/plc/read/string", "/api/v1/plc/read/string", "/"] {
            assert_eq!(server.read_name(path).await.0, StatusCode::NOT_FOUND, "{path}");
        }
        assert_eq!(server.call("GET", "/press1/api/v1/health", json!({})).await.0, StatusCode::OK);
        assert_eq!(server.call("GET", "/api/v1/health", json!({})).await.0, StatusCode::OK);

        let (_, body) = server.call("GET", "/api/v1/plcs", json!({})).await;
        assert_eq!(
            body,
            json!({"plcs": [
                {"name": "line2", "connected": true, "protocol": "FAKE", "host": "b", "port": 1},
                {"name": "press1", "connected": true, "protocol": "FAKE", "host": "a", "port": 1},
            ]})
        );
        server.set.shutdown().await;
        assert_eq!(server.log().iter().filter(|line| line.starts_with('-')).count(), 2);
        assert_eq!(server.read_name("/press1/api/v1/plc/read/string").await.0, StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[tokio::test]
    async fn plcs_do_not_affect_each_other() {
        let server = Server::start(
            "{plcs: {slow: {timeout_ms: 300, connection: {host: slow}}, crash: {connection: {host: crash}},
                good: {connection: {host: good}}}}",
        )
        .await;
        let started = std::time::Instant::now();
        let slow = server.read_name("/slow/api/v1/plc/read/word");
        let crash = server.read_name("/crash/api/v1/plc/read/word");
        let good = async {
            for _ in 0..100 {
                assert_eq!(server.read_name("/good/api/v1/plc/read/word").await.0, StatusCode::OK);
            }
            started.elapsed()
        };
        let (slow, crash, good) = tokio::join!(slow, crash, good);
        assert_eq!(slow.0, StatusCode::REQUEST_TIMEOUT);
        assert_eq!(crash.0, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(good < Duration::from_millis(250), "{good:?}");
    }

    #[tokio::test]
    async fn reload_reconnects_only_changed_plcs() {
        let server = Server::start(TWO).await;
        assert_eq!(server.log().len(), 2);

        let (status, body) = server.reload(TWO).await;
        assert_eq!((status, &body["unchanged"]), (StatusCode::OK, &json!(["line2", "press1"])));
        assert_eq!(server.log(), [""; 0]);

        let (_, body) = server
            .reload("{logging: {level: warn}, plcs: {press1: {connection: {host: a}},
                line2: {connection: {host: c}}, press3: {connection: {host: d}}}}")
            .await;
        assert_eq!(
            body,
            json!({"success": true, "added": ["press3"], "changed": ["line2"], "removed": [],
                "unchanged": ["press1"], "restart_required": ["logging"]})
        );
        let log = server.log();
        assert_eq!(log[0], "-b");
        assert_eq!(log.len(), 3, "{log:?}");
        assert_eq!(server.read_name("/line2/api/v1/plc/read/string").await.1, json!("c"));
        assert_eq!(server.read_name("/press3/api/v1/plc/read/string").await.1, json!("d"));

        let (_, body) = server.reload("{plcs: {press3: {connection: {host: d}}}}").await;
        assert_eq!(body["removed"], json!(["line2", "press1"]));
        assert_eq!(server.log().len(), 2);
        assert_eq!(server.read_name("/press1/api/v1/plc/read/string").await.0, StatusCode::NOT_FOUND);
        assert_eq!(server.read_name("/press3/api/v1/plc/read/string").await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn wrong_config_changes_nothing() {
        let server = Server::start(TWO).await;
        for (yaml, expected) in [
            ("{plcs: {press1: {connection: {host: z}}, line2: {connection: {}}}}", "plcs.line2: missing field `host`"),
            ("{plcs: {press1: {connection: {host: z}}, line2: {connection: {host: b, broken: true}}}}", "broken setting"),
            (
                "{plcs: {a: {connection: {host: z, needs_password: true}}, b: {connection: {host: y, needs_password: true}}}}",
                "FAKE_PASSWORD cannot be shared by a, b",
            ),
            ("{plc: {connection: {host: a}}}", "restart the program"),
            ("{plcs: {press1: ", "not applied"),
            ("{plcs: {}}", "empty"),
        ] {
            let (status, body) = server.reload(yaml).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{yaml}");
            assert!(body["error"].as_str().unwrap().contains(expected), "{yaml}: {body}");
            assert_eq!(server.log(), [""; 0], "{yaml}");
        }
        assert_eq!(server.read_name("/press1/api/v1/plc/read/string").await, (StatusCode::OK, json!("a")));
    }

    #[tokio::test]
    async fn token_is_required_everywhere() {
        let server = Server::start("{api: {token: s3cret}, plcs: {press1: {connection: {host: a}}}}").await;
        for (method, path) in [
            ("GET", "/api/v1/plcs"),
            ("POST", "/api/v1/reload"),
            ("GET", "/press1/api/v1/plc/status"),
            ("POST", "/press1/api/v1/plc/read/word"),
            ("POST", "/press1/api/v1/plc/write/word"),
            ("POST", "/press1/api/v1/plc/time_sync"),
        ] {
            let body = json!({"device": "D0", "count": 1, "values": [1]});
            for token in [None, Some("wrong")] {
                let (status, _) = server.call_with(method, path, body.clone(), token).await;
                assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
            }
            if !path.ends_with("time_sync") {
                let (status, _) = server.call_with(method, path, body, Some("s3cret")).await;
                assert_eq!(status, StatusCode::OK, "{path}");
            }
        }
        *server.file.lock().unwrap() =
            "{api: {token: s3cret}, plcs: {press1: {connection: {host: a}}, new: {connection: {host: n}}}}".to_string();
        let (status, body) = server.call_with("POST", "/api/v1/reload", json!({}), Some("s3cret")).await;
        assert_eq!((status, &body["added"]), (StatusCode::OK, &json!(["new"])));
        assert_eq!(server.call("GET", "/new/api/v1/plc/status", json!({})).await.0, StatusCode::UNAUTHORIZED);
    }
}
