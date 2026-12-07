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

/// Một dòng `limit_usage` backend trả kèm item (đo thật trên daemon v0.7.13,
/// probe 2026-12-07): mức dùng giới hạn theo provider/session — Web UI dùng
/// dòng scope="session" để vẽ chip "sess {used}/{allow} ({max})" ở ô Đường đi.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LimitUsage {
    #[serde(default)]
    pub level: String,
    #[serde(default)]
    pub target_id: String,
    #[serde(default)]
    pub target_label: String,
    #[serde(default)]
    pub allow: i64,
    #[serde(default)]
    pub max: i64,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub used: i64,
    #[serde(default)]
    pub exceeded: bool,
}

/// Chip giới hạn session cho ô Đường đi, đúng dạng Web UI: "sess 63/104 (105)".
/// Lấy dòng limit_usage scope="session" (không có thì dòng đầu tiên);
/// hậu tố "({max})" chỉ hiện khi max > 0 và khác allow. Không có dữ liệu -> None.
pub fn session_limit_chip(item: &LogRequestItem) -> Option<String> {
    let u = item
        .limit_usage
        .iter()
        .find(|x| x.scope == "session")
        .or_else(|| item.limit_usage.first())?;
    if u.allow <= 0 {
        return None;
    }
    let mut s = format!("sess {}/{}", u.used, u.allow);
    if u.max > 0 && u.max != u.allow {
        s.push_str(&format!(" ({})", u.max));
    }
    Some(s)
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
    /// Leg chính của request (daemon v0.7.x trả thẳng trên item).
    #[serde(default)]
    pub leg_id: String,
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
    #[serde(default)]
    pub limit_usage: Vec<LimitUsage>,
}

/// Một mục facet `{value, count}` của GET /api/logs/facets.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct FacetValue {
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub count: i64,
}

/// Bộ đếm cờ triage trong facets (khóa đúng tên backend v0.7.13).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct FacetCounters {
    #[serde(default)]
    pub has_failover: i64,
    #[serde(default)]
    pub has_drift: i64,
    #[serde(default)]
    pub has_warnings: i64,
    #[serde(default)]
    pub has_turn_limit: i64,
    #[serde(default)]
    pub has_rc11_recovery: i64,
    #[serde(default)]
    pub protocol_bridged: i64,
    #[serde(default)]
    pub disconnected: i64,
}

/// Trả về của GET /api/logs/facets — chỉ giữ phần app dùng cho số đếm chip
/// (outcomes + counters + total); các facet danh sách khác bị bỏ qua.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LogFacets {
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub outcomes: Vec<FacetValue>,
    #[serde(default)]
    pub counters: FacetCounters,
}

impl LogFacets {
    /// Số đếm 1 outcome_category trong facet (thiếu = 0).
    pub fn outcome_count(&self, value: &str) -> i64 {
        self.outcomes.iter().find(|o| o.value == value).map(|o| o.count).unwrap_or(0)
    }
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
    fn parse_real_daemon_item_shape() {
        // Shape thật rút gọn từ probe daemon v0.7.13 (2026-12-07).
        let v = serde_json::json!({
            "request_id": "req-x", "timestamp": 1796650831.77,
            "session_id": "4e36-43f7", "turn_id": "turn_3_0f9a1bf3",
            "client_label": "zcode", "request_type": "TEXT_TOOL",
            "leg_id": "XING-2", "model_id": "gpt-6.1-sol",
            "protocol": "openai_responses", "path_summary": "XING-2",
            "outcome_category": "success", "status_code": 200,
            "latency_ms": 9788.96, "warning_count": 1, "drift_count": 0,
            "limit_usage": [{
                "level": "provider", "target_id": "prov-xingchi-api",
                "target_label": "Xingchi Api", "allow": 104, "max": 105,
                "scope": "session", "used": 63, "exceeded": false
            }]
        });
        let item: LogRequestItem = serde_json::from_value(v).unwrap();
        assert_eq!(item.leg_id, "XING-2");
        assert_eq!(session_limit_chip(&item).as_deref(), Some("sess 63/104 (105)"));
    }

    #[test]
    fn session_chip_edges() {
        // không có limit_usage -> None
        let empty = LogRequestItem::default();
        assert_eq!(session_limit_chip(&empty), None);
        // max == allow -> không hậu tố
        let mut it = LogRequestItem::default();
        it.limit_usage = vec![LimitUsage { scope: "session".into(), used: 3, allow: 10, max: 10, ..Default::default() }];
        assert_eq!(session_limit_chip(&it).as_deref(), Some("sess 3/10"));
        // ưu tiên scope=session hơn dòng đầu
        it.limit_usage = vec![
            LimitUsage { scope: "provider".into(), used: 1, allow: 5, max: 5, ..Default::default() },
            LimitUsage { scope: "session".into(), used: 7, allow: 9, max: 9, ..Default::default() },
        ];
        assert_eq!(session_limit_chip(&it).as_deref(), Some("sess 7/9"));
    }

    #[test]
    fn parse_facets_shape() {
        // Shape thật từ probe facets (since 1h) daemon v0.7.13.
        let v = serde_json::json!({
            "total": 119,
            "outcomes": [
                {"value": "success", "count": 107},
                {"value": "recovered", "count": 7},
                {"value": "final_error", "count": 5}
            ],
            "counters": {"has_failover": 7, "has_drift": 5, "has_warnings": 67,
                         "has_turn_limit": 0, "has_rc11_recovery": 0,
                         "protocol_bridged": 0, "disconnected": 0},
            "legs": [{"value": "XING-2", "count": 76}]
        });
        let f: LogFacets = serde_json::from_value(v).unwrap();
        assert_eq!(f.total, 119);
        assert_eq!(f.outcome_count("success"), 107);
        assert_eq!(f.outcome_count("gate_blocked_all"), 0);
        assert_eq!(f.counters.has_warnings, 67);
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
