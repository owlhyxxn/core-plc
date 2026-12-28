pub mod auth;
pub mod handlers;
pub mod models;
pub mod multi;

use crate::config::{ApiToken, AppConfig, ConnectionConfig, PlcConfig, TimeSyncConfig};
use crate::driver::PlcDriver;
use crate::error::{Error, Result};
use crate::queue::{Operation, PlcQueue, PlcRequest, Responder};
use crate::time_sync::WindowsClock;
use axum::{
    middleware,
    routing::{get, post},
    Router,
};
use models::StatusResponse;
use std::any::Any;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;
use tracing::{info, warn};

#[derive(Clone)]
pub struct AppState {
    queue: PlcQueue,
    protocol: &'static str,
    host: Arc<str>,
    port: u16,
    timeout: Duration,
    time_sync: Option<Arc<TimeSyncConfig>>,
    windows_clock: WindowsClock,
}

pub fn start<C: ConnectionConfig>(config: &AppConfig<C>) -> Result<(AppState, Router)> {
    Ok(PreparedPlc::new(&config.plc, config.api.token.clone())?.start(None))
}

pub struct PreparedPlc {
    driver: Box<dyn PlcDriver>,
    protocol: &'static str,
    host: Arc<str>,
    port: u16,
    timeout: Duration,
    time_sync: Option<Arc<TimeSyncConfig>>,
    windows_clock: WindowsClock,
    routes: Router<AppState>,
}

impl PreparedPlc {
    pub fn new<C: ConnectionConfig>(plc: &PlcConfig<C>, token: Option<ApiToken>) -> Result<Self> {
        let connection = &plc.connection;
        let (host, port) = connection.endpoint();
        let routes = require_token(common_routes().merge(connection.routes()), token);
        Ok(Self {
            driver: connection.driver(plc.timeout())?,
            protocol: connection.protocol(),
            host: host.into(),
            port,
            timeout: plc.timeout(),
            time_sync: plc.time_sync.clone().map(Arc::new),
            windows_clock: connection.windows_clock(),
            routes: routes.merge(health_route()),
        })
    }

    pub fn start(self, name: Option<Arc<str>>) -> (AppState, Router) {
        let state = AppState {
            queue: PlcQueue::start(self.driver, name),
            protocol: self.protocol,
            host: self.host,
            port: self.port,
            timeout: self.timeout,
            time_sync: self.time_sync,
            windows_clock: self.windows_clock,
        };
        (state.clone(), self.routes.with_state(state))
    }
}

fn require_token<S: Clone + Send + Sync + 'static>(routes: Router<S>, token: Option<ApiToken>) -> Router<S> {
    match token {
        Some(token) => routes.route_layer(middleware::from_fn_with_state(token, auth::require_token)),
        None => routes,
    }
}

fn health_route<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route("/api/v1/health", get(handlers::health))
}

fn common_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/plc/status", get(handlers::status))
        .route("/api/v1/plc/read/word", post(handlers::read_words))
        .route("/api/v1/plc/read/bit", post(handlers::read_bits))
        .route("/api/v1/plc/read/dword", post(handlers::read_dwords))
        .route("/api/v1/plc/read/string", post(handlers::read_string))
        .route("/api/v1/plc/write/word", post(handlers::write_words))
        .route("/api/v1/plc/write/bit", post(handlers::write_bits))
        .route("/api/v1/plc/write/dword", post(handlers::write_dwords))
        .route("/api/v1/plc/time_sync", post(handlers::time_sync))
}

impl AppState {
    pub fn is_connected(&self) -> bool {
        self.queue.is_connected()
    }

    fn status(&self) -> StatusResponse {
        StatusResponse {
            connected: self.is_connected(),
            protocol: self.protocol,
            host: self.host.to_string(),
            port: self.port,
        }
    }

    pub fn endpoint(&self) -> (&str, u16) {
        (&self.host, self.port)
    }

    pub async fn shutdown(&self) {
        self.queue.shutdown().await;
    }

    pub async fn submit<T>(
        &self,
        op: &'static str,
        device: &str,
        count: usize,
        operation: impl FnOnce(Responder<T>) -> Operation,
    ) -> Result<T> {
        let started = Instant::now();
        let (tx, rx) = oneshot::channel();
        let sent = self.queue.try_send(PlcRequest {
            device: device.to_string(),
            operation: operation(tx),
        });
        let queue_pending = self.queue.pending();

        let result = match sent {
            Err(e) => Err(e),
            Ok(()) => match tokio::time::timeout(self.timeout, rx).await {
                Ok(Ok(result)) => result,
                Ok(Err(_)) => Err(Error::Internal("Response channel error".to_string())),
                Err(_) => Err(Error::Timeout("Request timeout".to_string())),
            },
        };

        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        match &result {
            Ok(_) => info!(op, device, count, elapsed_ms, queue_pending, "PLC takt"),
            Err(e) => warn!(op, device, count, elapsed_ms, queue_pending, error = %e, "PLC takt"),
        }
        result
    }

    pub async fn custom<T: 'static>(
        &self,
        op: &'static str,
        device: &str,
        count: usize,
        request: impl Any + Send,
    ) -> Result<T> {
        let response = self
            .submit(op, device, count, |tx| Operation::Custom(Box::new(request), tx))
            .await?;
        match response.downcast::<T>() {
            Ok(response) => Ok(*response),
            Err(_) => Err(Error::Internal("Unexpected driver response type".to_string())),
        }
    }
}
