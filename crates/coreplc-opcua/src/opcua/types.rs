use super::node_id::NodeId;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct NodeValue {
    pub node_id: String,
    pub value: Value,
    pub data_type: Option<String>,
    pub status: String,
    pub source_timestamp: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip)]
    pub ok: bool,
}

#[derive(Debug, Clone)]
pub struct NodeWrite {
    pub node_id: NodeId,
    pub value: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct NodeWriteResult {
    pub node_id: String,
    pub status: String,
    #[serde(skip)]
    pub ok: bool,
}
