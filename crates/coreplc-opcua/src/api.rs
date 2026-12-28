use crate::driver::{parse_node_id, NodeRequest};
use crate::opcua::{NodeValue, NodeWrite, NodeWriteResult};
use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use coreplc::api::handlers::{check_items, time_sync};
use coreplc::{AppState, Result};
use serde::{Deserialize, Serialize};

const MAX_READ_NODES: usize = 1000;
const MAX_WRITE_NODES: usize = 100;

#[derive(Deserialize)]
struct ReadRequest {
    nodes: Vec<String>,
}

#[derive(Deserialize)]
struct WriteRequest {
    values: Vec<WriteItem>,
}

#[derive(Deserialize)]
struct WriteItem {
    node_id: String,
    value: serde_json::Value,
}

#[derive(Serialize)]
struct NodesResponse<T> {
    success: bool,
    data: Vec<T>,
    timestamp: DateTime<Utc>,
}

#[derive(Serialize)]
struct StatusResponse {
    connected: bool,
    endpoint_url: String,
}

pub fn routes(endpoint_url: String) -> Router<AppState> {
    let status = |State(state): State<AppState>| async move {
        Json(StatusResponse { connected: state.is_connected(), endpoint_url })
    };
    Router::new()
        .route("/api/v1/opcua/status", get(status))
        .route("/api/v1/opcua/read", post(read))
        .route("/api/v1/opcua/write", post(write))
        .route("/api/v1/opcua/time_sync", post(time_sync))
}

async fn read(
    State(state): State<AppState>,
    Json(req): Json<ReadRequest>,
) -> Result<Json<NodesResponse<NodeValue>>> {
    let count = req.nodes.len();
    check_items("nodes", count, MAX_READ_NODES)?;
    let nodes = req.nodes.iter().map(|n| parse_node_id(n)).collect::<Result<Vec<_>>>()?;

    let data: Vec<NodeValue> = state.custom("read", &req.nodes[0], count, NodeRequest::Read(nodes)).await?;
    Ok(Json(NodesResponse { success: data.iter().all(|v| v.ok), data, timestamp: Utc::now() }))
}

async fn write(
    State(state): State<AppState>,
    Json(req): Json<WriteRequest>,
) -> Result<Json<NodesResponse<NodeWriteResult>>> {
    let count = req.values.len();
    check_items("values", count, MAX_WRITE_NODES)?;
    let first = req.values[0].node_id.clone();
    let values = req
        .values
        .into_iter()
        .map(|item| Ok(NodeWrite { node_id: parse_node_id(&item.node_id)?, value: item.value }))
        .collect::<Result<Vec<_>>>()?;

    let data: Vec<NodeWriteResult> = state.custom("write", &first, count, NodeRequest::Write(values)).await?;
    Ok(Json(NodesResponse { success: data.iter().all(|v| v.ok), data, timestamp: Utc::now() }))
}
