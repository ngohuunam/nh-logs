//! Mô hình dữ liệu — port từ `LogRequestItem` trong
//! `ui/src/screens/screen-logs.ts` (SPEC §4).
//! Mọi trường lạ từ API đều bị bỏ qua (serde mặc định), trường thiếu dùng default
//! để backend thêm/bớt trường không làm app chết.

use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TagItem {
    #[serde(default)]
    pub tag: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AttemptItem {
    #[serde(default)]
    pub attempt_no: i64,
    #[serde(default)]
    pub leg_id: String,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub dst_proto: Option<String>,
    #[serde(default)]
    pub key_masked: Option<String>,
    #[serde(default)]
    pub status_code: Option<i64>,
    #[serde(default)]
    pub attempt_kind: Option<String>,
    #[serde(default)]
    pub error_class: Option<String>,
    #[serde(default)]
    pub latency_ms: Option<f64>,
    #[serde(default)]
    pub script_action: Option<String>,
    #[serde(default)]
    pub gate_reason: Option<String>,
    #[serde(default)]
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LogRequestItem {
    #[serde(default)]
    pub request_id: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub turn_id: String,
    /// epoch giây (nếu > 1e12 thì là mili-giây — xem format::guard)
    #[serde(default)]
    pub timestamp: f64,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_label: String,
    #[serde(default)]
    pub request_type: String,
    #[serde(default)]
    pub model_id: String,
    #[serde(default)]
    pub src_proto: Option<String>,
    #[serde(default)]
    pub protocol: Option<String>,
    #[serde(default)]
    pub path_summary: String,
    #[serde(default)]
    pub outcome_category: String,
    #[serde(default)]
    pub status_code: i64,
    #[serde(default)]
    pub latency_ms: f64,
    #[serde(default)]
    pub input_tokens: i64,
    #[serde(default)]
    pub cached_tokens: i64,
    #[serde(default)]
    pub output_tokens: i64,
    #[serde(default)]
    pub total_tokens: i64,
    #[serde(default)]
    pub cost_vnd: f64,
    #[serde(default)]
    pub cache_pct: Option<f64>,
    #[serde(default)]
    pub final_error_class: Option<String>,
    #[serde(default)]
    pub final_error_message: String,
    #[serde(default)]
    pub warning_count: Option<i64>,
    #[serde(default)]
    pub drift_count: Option<i64>,
    #[serde(default)]
    pub route_reason: Option<String>,
    /// Chi tiết A4 có thể kèm trace_id; nếu không, lấy từ response A5.
    #[serde(default)]
    pub trace_id: Option<String>,
    #[serde(default)]
    pub tags: Vec<TagItem>,
    #[serde(default)]
    pub attempts: Vec<AttemptItem>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LogListResponse {
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub summary: BTreeMap<String, f64>,
    #[serde(default)]
    pub items: Vec<LogRequestItem>,
}

/// Một lượt (turn) — port `LogTurnItem` trong screen-logs.ts (SPEC §5.2).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LogTurnItem {
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub turn_id: String,
    /// epoch giây (guard mili-giây như format::format_time_parts)
    #[serde(default)]
    pub started_at: f64,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_label: String,
    #[serde(default)]
    pub request_count: i64,
    #[serde(default)]
    pub request_types: Vec<String>,
    #[serde(default)]
    pub src_proto: Option<String>,
    #[serde(default)]
    pub protocol: Option<String>,
    #[serde(default)]
    pub input_tokens: i64,
    #[serde(default)]
    pub cached_tokens: i64,
    #[serde(default)]
    pub output_tokens: i64,
    #[serde(default)]
    pub total_tokens: Option<i64>,
    #[serde(default)]
    pub latency_ms: Option<f64>,
    #[serde(default)]
    pub cost_vnd: f64,
    #[serde(default)]
    pub cache_pct: Option<f64>,
    /// "ok" | "error"
    #[serde(default)]
    pub turn_status: String,
    #[serde(default)]
    pub recovered_count: i64,
    #[serde(default)]
    pub warning_count: Option<i64>,
    #[serde(default)]
    pub drift_count: Option<i64>,
    #[serde(default)]
    pub error_classes: Vec<String>,
    #[serde(default)]
    pub gate_blocked_count: Option<i64>,
    #[serde(default)]
    pub client_4xx_count: Option<i64>,
    #[serde(default)]
    pub unassigned_count: Option<i64>,
    #[serde(default)]
    pub client_disabled_count: Option<i64>,
    #[serde(default)]
    pub disconnected_count: Option<i64>,
    #[serde(default)]
    pub tags: Vec<TagItem>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LogTurnListResponse {
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub summary: BTreeMap<String, f64>,
    #[serde(default)]
    pub items: Vec<LogTurnItem>,
}

/// Trả về của A6: request con của 1 lượt + tổng số thật trong turn_totals.cnt.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TurnRequestsResponse {
    #[serde(default)]
    pub items: Vec<LogRequestItem>,
    #[serde(default)]
    pub turn_totals: TurnTotals,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TurnTotals {
    #[serde(default)]
    pub cnt: Option<i64>,
}

/// Toán nạp đợt cho request con của lượt: mỗi đợt tối đa 10 (như Web UI).
/// Trả về số dòng còn được phép nạp thêm; 0 = đã đủ.
pub fn turn_next_batch(loaded: i64, total: i64) -> i64 {
    (total - loaded).clamp(0, 10)
}

/// Sự kiện chẩn đoán (A5) — port `DiagnosticEventItem`.
/// CHỈ các trường siêu dữ liệu an toàn được định nghĩa ở đây; mọi trường lạ
/// (kể cả nếu backend lỡ trả nội dung) bị serde bỏ qua và KHÔNG BAO GIỜ render
/// (bất biến Zero-Content, SPEC §6.4).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct DiagnosticEventItem {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub ts_utc: Option<String>,
    #[serde(default)]
    pub severity: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub event_code: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub field: Option<String>,
    #[serde(default)]
    pub spec_ref: Option<String>,
    #[serde(default)]
    pub message_redacted: Option<String>,
    /// object HOẶC JSON string — giữ nguyên Value, wire.rs chịu trách nhiệm parse.
    #[serde(default)]
    pub wire_shape: Option<serde_json::Value>,
}

/// Trả về của A5 — port `LogDiagnosticsResponse`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LogDiagnosticsResponse {
    #[serde(default)]
    pub request_id: String,
    #[serde(default)]
    pub trace_id: Option<String>,
    #[serde(default)]
    pub diagnostics: Vec<DiagnosticEventItem>,
    #[serde(default)]
    pub summary: BTreeMap<String, serde_json::Value>,
}

/// Payload của SSE `request_logged` — mọi trường đều optional (parse chịu thiếu).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct RequestLoggedEvent {
    #[serde(default)]
    pub request_id: String,
    #[serde(default)]
    pub outcome_category: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_label: String,
    #[serde(default)]
    pub model_id: String,
    #[serde(default)]
    pub timestamp: f64,
    #[serde(default)]
    pub status_code: i64,
    #[serde(default)]
    pub final_error_class: Option<String>,
    #[serde(default)]
    pub final_error_message: String,
    #[serde(default)]
    pub path_summary: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct HealthResponse {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub routing_version: serde_json::Value,
    #[serde(default)]
    pub catalog_revision: serde_json::Value,
    #[serde(default)]
    pub active_streams: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turn_batch_math() {
        assert_eq!(turn_next_batch(0, 25), 10);
        assert_eq!(turn_next_batch(10, 25), 10);
        assert_eq!(turn_next_batch(20, 25), 5);
        assert_eq!(turn_next_batch(25, 25), 0);
        assert_eq!(turn_next_batch(30, 25), 0); // nạp dư không âm
        assert_eq!(turn_next_batch(0, 0), 0);
        assert_eq!(turn_next_batch(0, 3), 3);
    }

    #[test]
    fn parse_turn_item() {
        let v = serde_json::json!({
            "session_id": "s1", "turn_id": "t1", "started_at": 1764900000.0,
            "request_count": 25, "turn_status": "error",
            "error_classes": ["timeout"], "gate_blocked_count": 2,
            "recovered_count": 1, "cache_pct": null, "new_field": 1
        });
        let t: LogTurnItem = serde_json::from_value(v).unwrap();
        assert_eq!(t.request_count, 25);
        assert_eq!(t.error_classes, vec!["timeout".to_string()]);
        assert_eq!(t.gate_blocked_count, Some(2));
    }

    #[test]
    fn parse_item_with_unknown_fields() {
        let v = serde_json::json!({
            "request_id": "r1", "timestamp": 1764900000.0, "status_code": 200,
            "brand_new_field": {"x": 1}
        });
        let item: LogRequestItem = serde_json::from_value(v).unwrap();
        assert_eq!(item.request_id, "r1");
        assert_eq!(item.status_code, 200);
    }
}
