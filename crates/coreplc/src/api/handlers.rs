use super::models::*;
use super::AppState;
use crate::error::{Error, Result};
use crate::queue::Operation;
use crate::time_sync;
use axum::{extract::State, Json};
use chrono::Utc;

pub const MAX_ITEMS: usize = 1000;
pub const MAX_DWORDS: usize = 500;

fn check_range(count: usize, max: usize, message: impl FnOnce() -> String) -> Result<()> {
    if (1..=max).contains(&count) {
        return Ok(());
    }
    Err(Error::InvalidRequest(message()))
}

pub fn check_count(count: u16, max: usize) -> Result<usize> {
    let count = usize::from(count);
    check_range(count, max, || format!("count must be between 1 and {}", max))?;
    Ok(count)
}

pub fn check_items(name: &str, count: usize, max: usize) -> Result<()> {
    check_range(count, max, || format!("{} must be between 1 and {} items", name, max))
}

pub fn read_response<T>(data: T) -> Json<ReadResponse<T>> {
    Json(ReadResponse { success: true, data, timestamp: Utc::now() })
}

pub fn write_response() -> Json<WriteResponse> {
    Json(WriteResponse { success: true, timestamp: Utc::now() })
}

pub async fn health() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok", timestamp: Utc::now() })
}

pub async fn status(State(state): State<AppState>) -> Json<StatusResponse> {
    Json(state.status())
}

pub async fn read_words(
    State(state): State<AppState>,
    Json(req): Json<ReadRequest>,
) -> Result<Json<ReadResponse<Vec<u16>>>> {
    let count = check_count(req.count, MAX_ITEMS)?;
    state
        .submit("read", &req.device, count, |tx| Operation::ReadWords(count, tx))
        .await
        .map(read_response)
}

pub async fn read_bits(
    State(state): State<AppState>,
    Json(req): Json<ReadRequest>,
) -> Result<Json<ReadResponse<Vec<u8>>>> {
    let count = check_count(req.count, MAX_ITEMS)?;
    state
        .submit("read_bits", &req.device, count, |tx| Operation::ReadBits(count, tx))
        .await
        .map(|bits| read_response(bits.into_iter().map(u8::from).collect()))
}

pub async fn read_dwords(
    State(state): State<AppState>,
    Json(req): Json<ReadDwordRequest>,
) -> Result<Json<ReadResponse<Vec<u32>>>> {
    let count = check_count(req.count, MAX_DWORDS)?;
    state
        .submit("read_dword", &req.device, count, |tx| Operation::ReadDwords(count, tx))
        .await
        .map(read_response)
}

pub async fn read_string(
    State(state): State<AppState>,
    Json(req): Json<ReadRequest>,
) -> Result<Json<ReadResponse<String>>> {
    let count = check_count(req.count, MAX_ITEMS)?;
    state
        .submit("read_string", &req.device, count, |tx| Operation::ReadString(count, tx))
        .await
        .map(read_response)
}

pub async fn write_words(
    State(state): State<AppState>,
    Json(req): Json<WriteRequest<u16>>,
) -> Result<Json<WriteResponse>> {
    let count = req.values.len();
    check_items("values", count, MAX_ITEMS)?;
    state
        .submit("write", &req.device, count, |tx| Operation::WriteWords(req.values, tx))
        .await?;
    Ok(write_response())
}

pub async fn write_bits(
    State(state): State<AppState>,
    Json(req): Json<WriteRequest<u8>>,
) -> Result<Json<WriteResponse>> {
    let count = req.values.len();
    check_items("values", count, MAX_ITEMS)?;
    if req.values.iter().any(|&v| v > 1) {
        return Err(Error::InvalidRequest("values must be 0 or 1 only".to_string()));
    }
    let values = req.values.iter().map(|&v| v != 0).collect();
    state
        .submit("write_bits", &req.device, count, |tx| Operation::WriteBits(values, tx))
        .await?;
    Ok(write_response())
}

pub async fn write_dwords(
    State(state): State<AppState>,
    Json(req): Json<WriteRequest<u32>>,
) -> Result<Json<WriteResponse>> {
    let count = req.values.len();
    check_items("values", count, MAX_DWORDS)?;
    state
        .submit("write_dword", &req.device, count, |tx| Operation::WriteDwords(req.values, tx))
        .await?;
    Ok(write_response())
}

pub async fn time_sync(State(state): State<AppState>) -> Result<Json<TimeSyncResponse>> {
    let config = state
        .time_sync
        .as_ref()
        .ok_or_else(|| Error::InvalidRequest("time_sync config not configured".to_string()))?;

    let fields = [
        ("year", &config.year),
        ("month", &config.month),
        ("day", &config.day),
        ("hour", &config.hour),
        ("minute", &config.minute),
        ("second", &config.second),
        ("millisecond", &config.millisecond),
    ];
    let request = fields.iter().map(|(_, f)| (f.device.clone(), usize::from(f.count))).collect();
    let parts = state
        .submit("time_sync_read", &config.year.device, fields.len(), |tx| Operation::ReadClock(request, tx))
        .await?;
    let parts: [u16; 7] = parts
        .try_into()
        .map_err(|_| Error::Internal("Unexpected number of clock values".to_string()))?;

    let offset_hours = time_sync::resolve_offset_hours(config);
    let timestamp = time_sync::components_to_datetime(parts, offset_hours)?;

    if cfg!(any(target_os = "linux", target_os = "windows")) {
        time_sync::set_system_time(&timestamp, state.windows_clock)?;
    }

    Ok(Json(TimeSyncResponse {
        success: true,
        timestamp,
        values: fields.iter().zip(parts).map(|((name, _), v)| (*name, vec![v])).collect(),
    }))
}
