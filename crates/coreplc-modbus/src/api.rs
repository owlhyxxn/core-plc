use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use coreplc::api::handlers::{self, check_count, check_items, read_response, write_response, MAX_ITEMS};
use coreplc::api::models::{ReadResponse, WriteResponse};
use coreplc::queue::Operation;
use coreplc::{AppState, Result};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Deserialize)]
struct ReadRequest {
    address: u16,
    count: u16,
}

#[derive(Deserialize)]
struct WriteRequest {
    address: u16,
    values: Vec<u16>,
}

#[derive(Serialize)]
struct StatusResponse {
    connected: bool,
    host: String,
    port: u16,
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/modbus/status", get(status))
        .route("/api/v1/modbus/read", post(read))
        .route("/api/v1/modbus/write", post(write))
        .route("/api/v1/modbus/time_sync", post(handlers::time_sync))
}

async fn status(State(state): State<AppState>) -> Json<StatusResponse> {
    let (host, port) = state.endpoint();
    let connect = tokio::net::TcpStream::connect((host, port));
    let connected = matches!(tokio::time::timeout(Duration::from_secs(1), connect).await, Ok(Ok(_)));
    Json(StatusResponse { connected, host: host.to_string(), port })
}

async fn read(
    State(state): State<AppState>,
    Json(req): Json<ReadRequest>,
) -> Result<Json<ReadResponse<Vec<u16>>>> {
    let count = check_count(req.count, MAX_ITEMS)?;
    state
        .submit("read", &req.address.to_string(), count, |tx| Operation::ReadWords(count, tx))
        .await
        .map(read_response)
}

async fn write(State(state): State<AppState>, Json(req): Json<WriteRequest>) -> Result<Json<WriteResponse>> {
    let count = req.values.len();
    check_items("values", count, MAX_ITEMS)?;
    state
        .submit("write", &req.address.to_string(), count, |tx| Operation::WriteWords(req.values, tx))
        .await?;
    Ok(write_response())
}
