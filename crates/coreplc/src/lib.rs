pub mod api;
pub mod bits;
pub mod config;
pub mod driver;
pub mod error;
pub mod logging;
pub mod net;
pub mod queue;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod time_sync;

pub use crate::config::{AppConfig, ConfigFormat, ConnectionConfig};
pub use api::AppState;
pub use async_trait::async_trait;
pub use driver::PlcDriver;
pub use error::{Error, Result};

use crate::config::{Plcs, ServerSettings, Settings};
use api::{multi, PreparedPlc};
use axum::Router;
use serde::de::DeserializeOwned;
use tokio::net::TcpListener;
use tracing::{info, warn};

pub async fn run<C: ConnectionConfig + DeserializeOwned>(name: &str) -> Result<()> {
    run_with::<C>(name, &ConfigFormat::STANDARD).await
}

pub async fn run_with<C>(name: &str, format: &ConfigFormat) -> Result<()>
where
    C: ConnectionConfig + DeserializeOwned,
{
    let settings = Settings::<C>::load(format).map_err(|e| Error::Config(e.to_string()))?;
    let server = settings.server;
    let (log_dir, log_name) = (server.log_dir(), name.to_lowercase());
    logging::init_logging(&server.logging, &log_dir, &log_name)
        .map_err(|e| Error::Config(format!("Cannot write log files to {}: {}", log_dir.display(), e)))?;

    info!("Starting {} server", name);
    match &server.path {
        Some(path) => info!("Loaded config from: {}", path.display()),
        None => info!("Config file not found, using environment variables"),
    }
    if server.logging.file {
        info!("Writing log files to: {}", log_dir.display());
    }
    logging::start_cleanup(log_dir, log_name, server.logging.keep_days);

    match settings.plcs {
        Plcs::One(plc) => {
            let (host, port) = plc.connection.endpoint();
            info!("PLC configuration: {} {}:{}", plc.connection.protocol(), host, port);
            let (state, app) = PreparedPlc::new(&plc, server.api.token.clone())?.start(None);
            let result = serve(&server, app).await;
            state.shutdown().await;
            result
        }
        Plcs::Many(plcs) => {
            let format = *format;
            let load = move || Settings::<C>::load(&format).map_err(|e| e.to_string());
            let (plcs, app) = multi::start(plcs, server.clone(), Box::new(load))?;
            let result = serve(&server, app).await;
            plcs.shutdown().await;
            result
        }
    }
}

async fn serve(server: &ServerSettings, app: Router) -> Result<()> {
    let addr = format!("{}:{}", server.api.host, server.server.port);
    let listener = TcpListener::bind(&addr)
        .await
        .map_err(|e| Error::Internal(format!("Failed to bind {}: {}", addr, e)))?;
    info!("Server starting at http://{}", addr);
    if server.api.token.is_none() && !is_loopback(&server.api.host) {
        warn!("API authentication is off: anyone who can reach this server can write to the PLC (set api.token to require a token)");
    }

    tokio::select! {
        result = async { axum::serve(listener, app).await } => {
            result.map_err(|e| Error::Internal(e.to_string()))
        }
        _ = shutdown_signal() => {
            info!("Shutdown signal received");
            Ok(())
        }
    }
}

fn is_loopback(host: &str) -> bool {
    host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
