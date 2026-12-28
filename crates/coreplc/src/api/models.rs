use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Deserialize)]
pub struct ReadRequest {
    pub device: String,
    pub count: u16,
}

#[derive(Debug, Deserialize)]
pub struct ReadDwordRequest {
    pub device: String,
    #[serde(default = "default_count")]
    pub count: u16,
}

fn default_count() -> u16 {
    1
}

#[derive(Debug, Deserialize)]
pub struct WriteRequest<T> {
    pub device: String,
    pub values: Vec<T>,
}

#[derive(Debug, Serialize)]
pub struct ReadResponse<T> {
    pub success: bool,
    pub data: T,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct WriteResponse {
    pub success: bool,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct StatusResponse {
    pub connected: bool,
    pub protocol: &'static str,
    pub host: String,
    pub port: u16,
}

#[derive(Debug, Serialize)]
pub struct PlcsResponse {
    pub plcs: Vec<NamedStatus>,
}

#[derive(Debug, Serialize)]
pub struct NamedStatus {
    pub name: String,
    #[serde(flatten)]
    pub status: StatusResponse,
}

#[derive(Debug, Default, Serialize)]
pub struct ReloadResponse {
    pub success: bool,
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    pub unchanged: Vec<String>,
    pub restart_required: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct TimeSyncResponse {
    pub success: bool,
    pub timestamp: DateTime<Utc>,
    pub values: BTreeMap<&'static str, Vec<u16>>,
}
