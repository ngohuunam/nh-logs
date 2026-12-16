//! Mô hình dữ liệu — port từ `LogRequestItem` trong
//! `ui/src/screens/screen-logs.ts` (SPEC §4).
//! Mọi trường lạ từ API đều bị bỏ qua (serde mặc định), trường thiếu dùng default
//! để backend thêm/bớt trường không làm app chết.

use serde::Deserialize;
use std::borrow::Cow;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct TagItem {
    #[serde(default)]
    pub tag: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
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
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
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

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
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
    pub cache_write_tokens: i64,
    #[serde(default)]
    pub reasoning_tokens: i64,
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
pub struct LogPage<T> {
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub summary: BTreeMap<String, f64>,
    #[serde(default)]
    pub items: Vec<T>,
}

pub type LogListResponse = LogPage<LogRequestItem>;

/// Một lượt (turn) — port `LogTurnItem` trong screen-logs.ts (SPEC §5.2).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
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

pub type LogTurnListResponse = LogPage<LogTurnItem>;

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
/// sseins-a: daemon cũ chỉ gửi ~19 trường; daemon mới gửi thêm các trường
/// vẽ dòng (timestamp, tokens, path_summary, ... đúng shape item list).
/// Các token/timestamp để `Option` ĐỂ phân biệt "daemon không gửi" với
/// "gửi giá trị 0" — hàm `to_row` chỉ dựng dòng khi payload tới nơi đủ vẽ
/// (xem `is_full_row_payload`). Thiếu thì caller giữ đường throttle 2s cũ.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct RequestLoggedEvent {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub request_id: String,
    #[serde(default)]
    pub trace_id: Option<String>,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub turn_id: String,
    #[serde(default)]
    pub outcome_category: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_label: String,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub leg_id: String,
    #[serde(default)]
    pub model_id: String,
    #[serde(default)]
    pub request_type: String,
    #[serde(default)]
    pub src_proto: Option<String>,
    #[serde(default)]
    pub protocol: Option<String>,
    #[serde(default, deserialize_with = "de_opt_f64")]
    pub timestamp: Option<f64>,
    #[serde(default)]
    pub status_code: i64,
    #[serde(default)]
    pub final_error_class: Option<String>,
    #[serde(default)]
    pub final_error_message: String,
    #[serde(default)]
    pub path_summary: String,
    // --- token usage (daemon mới) — Option để biết có mặt hay không ---
    #[serde(default, deserialize_with = "de_opt_i64")]
    pub input_tokens: Option<i64>,
    #[serde(default, deserialize_with = "de_opt_i64")]
    pub output_tokens: Option<i64>,
    #[serde(default, deserialize_with = "de_opt_i64")]
    pub cached_tokens: Option<i64>,
    #[serde(default, deserialize_with = "de_opt_i64", alias = "cache_write_tokens")]
    pub cache_write: Option<i64>,
    #[serde(default, deserialize_with = "de_opt_i64")]
    pub reasoning_tokens: Option<i64>,
    #[serde(default, deserialize_with = "de_opt_i64")]
    pub total_tokens: Option<i64>,
    #[serde(default, deserialize_with = "de_opt_f64")]
    pub cost_vnd: Option<f64>,
    #[serde(default, deserialize_with = "de_opt_f64")]
    pub latency_ms: Option<f64>,
    #[serde(default, deserialize_with = "de_opt_i64")]
    pub warning_count: Option<i64>,
    #[serde(default, deserialize_with = "de_opt_i64")]
    pub drift_count: Option<i64>,
    #[serde(default)]
    pub config_version: Option<serde_json::Value>,
    #[serde(default, deserialize_with = "de_tags")]
    pub tags: Vec<TagItem>,
    #[serde(default)]
    pub limit_usage: Vec<LimitUsage>,
    #[serde(default)]
    pub schema_version: Option<serde_json::Value>,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub request: Option<LogRequestItem>,
    #[serde(default)]
    pub prompt: Option<LogTurnItem>,
    #[serde(default)]
    pub session: Option<SessionSummary>,
}

/// Dong phien toi thieu trong bundle SSE v0.8.25.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct SessionSummary {
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_label: String,
}

/// Số nguyên JSON (hoặc chuỗi số) -> Option; thiếu/null/hỏng -> None.
/// Dùng deserialize_with để field vắng mặt khác với giá trị 0 thật.
fn de_opt_i64<'de, D>(d: D) -> Result<Option<i64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(match v {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(serde_json::Value::String(s)) => s.trim().parse::<i64>().ok()
            .or_else(|| s.trim().parse::<f64>().ok().map(|f| f as i64)),
        Some(_) => None,
    })
}

/// Số thực JSON (hoặc chuỗi số) -> Option; thiếu/null/hỏng -> None.
fn de_opt_f64<'de, D>(d: D) -> Result<Option<f64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(match v {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::Number(n)) => n.as_f64(),
        Some(serde_json::Value::String(s)) => s.trim().parse::<f64>().ok(),
        Some(_) => None,
    })
}

/// Tags chịu cả 2 shape: `[{"tag":"x"}]` (như item list) và `["x", ...]`.
fn de_tags<'de, D>(d: D) -> Result<Vec<TagItem>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let vals = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(vals
        .into_iter()
        .map(|v| {
            if let Some(s) = v.as_str() {
                TagItem { tag: s.to_string() }
            } else {
                serde_json::from_value::<TagItem>(v).unwrap_or_default()
            }
        })
        .filter(|t| !t.tag.is_empty())
        .collect())
}

impl RequestLoggedEvent {
    /// Payload có đủ trường vẽ dòng không (đường chèn SSE của sseins-a):
    /// timestamp hữu hạn > 0 và ít nhất một trường token hiện diện —
    /// daemon cũ (19 trường đầu) không có cả hai nên rớt xuống fallback.
    /// `request_id` rỗng cũng không chèn được (chống trùng theo id).
    /// Payload mang bundle v0.8.25 (`request`/`prompt`/`session`) khong.
    pub fn has_bundle(&self) -> bool {
        self.request.is_some() || self.prompt.is_some() || self.session.is_some()
    }

    /// Outcome hieu luc: phang truoc, thieu thi suy tu bundle
    /// (prompt `error` -> `final_error`, `ok` -> `success`).
    /// Trả `Cow` mượn tham chiếu các chuỗi sẵn có thay vì cấp phát
    /// `String` mới ở mọi lần gọi (các nhánh giá trị hằng số cũng mượn
    /// chuỗi tĩnh) — giá trị giữ nguyên.
    pub fn effective_outcome(&self) -> Cow<'_, str> {
        if !self.outcome_category.is_empty() {
            return Cow::Borrowed(&self.outcome_category);
        }
        if let Some(pr) = &self.prompt {
            match pr.turn_status.as_str() {
                "error" => return Cow::Borrowed("final_error"),
                "ok" => return Cow::Borrowed("success"),
                "" => {}
                other => return Cow::Borrowed(other),
            }
        }
        if let Some(r) = &self.request {
            if !r.outcome_category.is_empty() {
                return Cow::Borrowed(&r.outcome_category);
            }
        }
        Cow::Borrowed("")
    }

    pub fn effective_client_id(&self) -> Cow<'_, str> {
        if !self.client_id.is_empty() {
            return Cow::Borrowed(&self.client_id);
        }
        if let Some(r) = &self.request {
            if !r.client_id.is_empty() {
                return Cow::Borrowed(&r.client_id);
            }
        }
        if let Some(pr) = &self.prompt {
            if !pr.client_id.is_empty() {
                return Cow::Borrowed(&pr.client_id);
            }
        }
        if let Some(sess) = &self.session {
            return Cow::Borrowed(&sess.client_id);
        }
        Cow::Borrowed("")
    }

    pub fn effective_leg_id(&self) -> Cow<'_, str> {
        if !self.leg_id.is_empty() {
            return Cow::Borrowed(&self.leg_id);
        }
        if let Some(r) = &self.request {
            return Cow::Borrowed(&r.leg_id);
        }
        Cow::Borrowed("")
    }

    /// Chuan hoa bundle v0.8.25 vao truong phang: chi dien truong phang
    /// DANG TRONG tu `request` roi `prompt` (roi `session` cho danh
    /// tinh) — phang daemon da gui luon thang, bundle thang phan con
    /// thieu. Moi quyet dinh downstream doc phang da chuan hoa nay.
    pub fn normalize_with_bundle(mut self) -> Self {
        // F3: mem::take tạm từng struct bundle ra, patch bằng tham
        // chiếu rồi đặt lại — bỏ deep-clone nguyên 3 struct; bundle
        // còn nguyên cho to_row()/to_turn_row() dùng sau.
        if let Some(req) = self.request.take() {
            self.patch_from_request(&req);
            self.request = Some(req);
        }
        if let Some(pr) = self.prompt.take() {
            self.patch_from_prompt(&pr);
            self.prompt = Some(pr);
        }
        if let Some(sess) = self.session.take() {
            if self.session_id.is_empty() { self.session_id = sess.session_id.clone(); }
            if self.client_id.is_empty() { self.client_id = sess.client_id.clone(); }
            if self.client_label.is_empty() { self.client_label = sess.client_label.clone(); }
            self.session = Some(sess);
        }
        self
    }

    fn patch_from_request(&mut self, r: &LogRequestItem) {
        if self.request_id.is_empty() { self.request_id = r.request_id.clone(); }
        if self.session_id.is_empty() { self.session_id = r.session_id.clone(); }
        if self.turn_id.is_empty() { self.turn_id = r.turn_id.clone(); }
        if self.client_id.is_empty() { self.client_id = r.client_id.clone(); }
        if self.client_label.is_empty() { self.client_label = r.client_label.clone(); }
        if self.model_id.is_empty() { self.model_id = r.model_id.clone(); }
        if self.request_type.is_empty() { self.request_type = r.request_type.clone(); }
        if self.leg_id.is_empty() { self.leg_id = r.leg_id.clone(); }
        if self.path_summary.is_empty() { self.path_summary = r.path_summary.clone(); }
        if self.outcome_category.is_empty() { self.outcome_category = r.outcome_category.clone(); }
        if self.final_error_message.is_empty() { self.final_error_message = r.final_error_message.clone(); }
        if self.trace_id.is_none() { self.trace_id = r.trace_id.clone(); }
        if self.final_error_class.is_none() { self.final_error_class = r.final_error_class.clone(); }
        if self.src_proto.is_none() { self.src_proto = r.src_proto.clone(); }
        if self.protocol.is_none() { self.protocol = r.protocol.clone(); }
        if self.timestamp.is_none() && r.timestamp > 0.0 { self.timestamp = Some(r.timestamp); }
        if self.status_code == 0 { self.status_code = r.status_code; }
        if self.input_tokens.is_none() { self.input_tokens = Some(r.input_tokens); }
        if self.output_tokens.is_none() { self.output_tokens = Some(r.output_tokens); }
        if self.cached_tokens.is_none() { self.cached_tokens = Some(r.cached_tokens); }
        if self.total_tokens.is_none() { self.total_tokens = Some(r.total_tokens); }
        if self.cache_write.is_none() && r.cache_write_tokens > 0 { self.cache_write = Some(r.cache_write_tokens); }
        if self.reasoning_tokens.is_none() && r.reasoning_tokens > 0 { self.reasoning_tokens = Some(r.reasoning_tokens); }
        if self.cost_vnd.is_none() { self.cost_vnd = Some(r.cost_vnd); }
        if self.latency_ms.is_none() { self.latency_ms = Some(r.latency_ms); }
        if self.warning_count.is_none() { self.warning_count = r.warning_count; }
        if self.drift_count.is_none() { self.drift_count = r.drift_count; }
        if self.tags.is_empty() { self.tags = r.tags.clone(); }
        if self.limit_usage.is_empty() { self.limit_usage = r.limit_usage.clone(); }
    }

    fn patch_from_prompt(&mut self, pr: &LogTurnItem) {
        if self.session_id.is_empty() { self.session_id = pr.session_id.clone(); }
        if self.turn_id.is_empty() { self.turn_id = pr.turn_id.clone(); }
        if self.client_id.is_empty() { self.client_id = pr.client_id.clone(); }
        if self.client_label.is_empty() { self.client_label = pr.client_label.clone(); }
        if self.src_proto.is_none() { self.src_proto = pr.src_proto.clone(); }
        if self.protocol.is_none() { self.protocol = pr.protocol.clone(); }
        if self.timestamp.is_none() && pr.started_at > 0.0 { self.timestamp = Some(pr.started_at); }
        if self.input_tokens.is_none() { self.input_tokens = Some(pr.input_tokens); }
        if self.output_tokens.is_none() { self.output_tokens = Some(pr.output_tokens); }
        if self.cached_tokens.is_none() { self.cached_tokens = Some(pr.cached_tokens); }
        if self.total_tokens.is_none() { self.total_tokens = pr.total_tokens; }
        if self.latency_ms.is_none() { self.latency_ms = pr.latency_ms; }
        if self.cost_vnd.is_none() { self.cost_vnd = Some(pr.cost_vnd); }
        if self.warning_count.is_none() { self.warning_count = pr.warning_count; }
        if self.drift_count.is_none() { self.drift_count = pr.drift_count; }
        if self.tags.is_empty() { self.tags = pr.tags.clone(); }
    }

    pub fn is_full_row_payload(&self) -> bool {
        let rid_ok = !self.request_id.is_empty()
            || self.request.as_ref().is_some_and(|r| !r.request_id.is_empty());
        if !rid_ok {
            return false;
        }
        if self.request.is_some() {
            // Bundle `request` la dong day du theo dinh nghia (shape item
            // list) - ke ca tokens/timestamp bang 0 that (gate-blocked).
            return true;
        }
        self.timestamp.is_some_and(|t| t.is_finite() && t > 0.0)
            && (self.input_tokens.is_some()
                || self.output_tokens.is_some()
                || self.cached_tokens.is_some()
                || self.cache_write.is_some()
                || self.reasoning_tokens.is_some()
                || self.total_tokens.is_some())
    }

    /// Payload dung duoc mot dong Luot khong: bundle `prompt` (day du
    /// theo dinh nghia) hoac phang du timestamp + tokens nhu Requests.
    pub fn is_full_turn_payload(&self) -> bool {
        let sid_ok = !self.session_id.is_empty()
            || self.prompt.as_ref().is_some_and(|pr| !pr.session_id.is_empty());
        let tid_ok = !self.turn_id.is_empty()
            || self.prompt.as_ref().is_some_and(|pr| !pr.turn_id.is_empty());
        if !(sid_ok && tid_ok) {
            return false;
        }
        if self.prompt.is_some() {
            return true;
        }
        self.timestamp.is_some_and(|t| t.is_finite() && t > 0.0)
            && (self.input_tokens.is_some()
                || self.output_tokens.is_some()
                || self.cached_tokens.is_some()
                || self.cache_write.is_some()
                || self.reasoning_tokens.is_some()
                || self.total_tokens.is_some())
    }

    /// Dựng `LogRequestItem` từ payload đầy đủ; thiếu trường vẽ dòng -> None.
    /// Hàm thuần — không I/O. `total_tokens` vắng thì suy từ các thành phần
    /// (input đã gồm cached theo chuẩn hoá của router, cộng output/reasoning
    /// nếu có số liệu reasoning riêng ngoài output).
    pub fn to_row(&self) -> Option<LogRequestItem> {
        if !self.is_full_row_payload() {
            return None;
        }
        if let Some(req) = &self.request {
            // Bundle v0.8.25: `request` la dong Requests day du - dung
            // thang, chi bo sung truong bundle trong/rong tu phang.
            let mut row = req.clone();
            if row.request_id.is_empty() { row.request_id = self.request_id.clone(); }
            if row.session_id.is_empty() { row.session_id = self.session_id.clone(); }
            if row.turn_id.is_empty() { row.turn_id = self.turn_id.clone(); }
            if row.client_id.is_empty() { row.client_id = self.client_id.clone(); }
            if row.client_label.is_empty() { row.client_label = self.client_label.clone(); }
            if row.model_id.is_empty() { row.model_id = self.model_id.clone(); }
            if row.request_type.is_empty() { row.request_type = self.request_type.clone(); }
            if row.leg_id.is_empty() { row.leg_id = self.leg_id.clone(); }
            if row.path_summary.is_empty() { row.path_summary = self.path_summary.clone(); }
            if row.outcome_category.is_empty() { row.outcome_category = self.outcome_category.clone(); }
            if row.final_error_message.is_empty() { row.final_error_message = self.final_error_message.clone(); }
            if row.src_proto.is_none() { row.src_proto = self.src_proto.clone(); }
            if row.protocol.is_none() { row.protocol = self.protocol.clone(); }
            if row.trace_id.is_none() { row.trace_id = self.trace_id.clone(); }
            if row.final_error_class.is_none() { row.final_error_class = self.final_error_class.clone(); }
            if row.timestamp <= 0.0 { if let Some(t) = self.timestamp { row.timestamp = t; } }
            if row.status_code == 0 && self.status_code != 0 { row.status_code = self.status_code; }
            if row.input_tokens == 0 { row.input_tokens = self.input_tokens.unwrap_or(0).max(0); }
            if row.cached_tokens == 0 { row.cached_tokens = self.cached_tokens.unwrap_or(0).max(0); }
            if row.output_tokens == 0 { row.output_tokens = self.output_tokens.unwrap_or(0).max(0); }
            if row.cache_write_tokens == 0 { row.cache_write_tokens = self.cache_write.unwrap_or(0).max(0); }
            if row.reasoning_tokens == 0 { row.reasoning_tokens = self.reasoning_tokens.unwrap_or(0).max(0); }
            if row.total_tokens == 0 {
                row.total_tokens = self.total_tokens.map(|t| t.max(0)).unwrap_or(row.input_tokens + row.output_tokens + row.reasoning_tokens);
            }
            if row.cost_vnd == 0.0 { row.cost_vnd = self.cost_vnd.unwrap_or(0.0); }
            if row.latency_ms == 0.0 { row.latency_ms = self.latency_ms.unwrap_or(0.0); }
            if row.warning_count.is_none() { row.warning_count = self.warning_count; }
            if row.drift_count.is_none() { row.drift_count = self.drift_count; }
            if row.tags.is_empty() && !self.tags.is_empty() { row.tags = self.tags.clone(); }
            if row.limit_usage.is_empty() && !self.limit_usage.is_empty() { row.limit_usage = self.limit_usage.clone(); }
            return Some(row);
        }
        let input = self.input_tokens.unwrap_or(0).max(0);
        let output = self.output_tokens.unwrap_or(0).max(0);
        let cached = self.cached_tokens.unwrap_or(0).max(0);
        let reasoning = self.reasoning_tokens.unwrap_or(0).max(0);
        let total = match self.total_tokens {
            Some(t) => t.max(0),
            None => input + output + reasoning,
        };
        Some(LogRequestItem {
            request_id: self.request_id.clone(),
            session_id: self.session_id.clone(),
            turn_id: self.turn_id.clone(),
            timestamp: self.timestamp.unwrap_or(0.0),
            client_id: self.client_id.clone(),
            client_label: self.client_label.clone(),
            request_type: self.request_type.clone(),
            model_id: self.model_id.clone(),
            src_proto: self.src_proto.clone(),
            protocol: self.protocol.clone(),
            leg_id: self.leg_id.clone(),
            path_summary: self.path_summary.clone(),
            outcome_category: self.outcome_category.clone(),
            status_code: self.status_code,
            latency_ms: self.latency_ms.unwrap_or(0.0),
            input_tokens: input,
            cached_tokens: cached,
            output_tokens: output,
            total_tokens: total,
            cost_vnd: self.cost_vnd.unwrap_or(0.0),
            cache_pct: None,
            final_error_class: self.final_error_class.clone(),
            final_error_message: self.final_error_message.clone(),
            warning_count: self.warning_count,
            drift_count: self.drift_count,
            cache_write_tokens: self.cache_write.unwrap_or(0).max(0),
            reasoning_tokens: self.reasoning_tokens.unwrap_or(0).max(0),
            route_reason: None,
            trace_id: self.trace_id.clone(),
            tags: if self.tags.is_empty() { Vec::new() } else { self.tags.clone() },
            attempts: Vec::new(),
            limit_usage: if self.limit_usage.is_empty() { Vec::new() } else { self.limit_usage.clone() },
        })
    }

    /// Dung `LogTurnItem` tu payload day du; thieu -> None. Bundle
    /// `prompt` dung thang (chi bo sung truong rong tu phang), payload
    /// phang day du (daemon truoc bundle) tong hop thanh luot 1 request.
    pub fn to_turn_row(&self) -> Option<LogTurnItem> {
        if !self.is_full_turn_payload() {
            return None;
        }
        if let Some(pr) = &self.prompt {
            let mut row = pr.clone();
            if row.session_id.is_empty() { row.session_id = self.session_id.clone(); }
            if row.turn_id.is_empty() { row.turn_id = self.turn_id.clone(); }
            if row.client_id.is_empty() { row.client_id = self.client_id.clone(); }
            if row.client_label.is_empty() { row.client_label = self.client_label.clone(); }
            if row.request_types.is_empty() && !self.request_type.is_empty() {
                row.request_types = vec![self.request_type.clone()];
            }
            if row.src_proto.is_none() { row.src_proto = self.src_proto.clone(); }
            if row.protocol.is_none() { row.protocol = self.protocol.clone(); }
            if row.started_at <= 0.0 { if let Some(t) = self.timestamp { row.started_at = t; } }
            if row.input_tokens == 0 { row.input_tokens = self.input_tokens.unwrap_or(0).max(0); }
            if row.cached_tokens == 0 { row.cached_tokens = self.cached_tokens.unwrap_or(0).max(0); }
            if row.output_tokens == 0 { row.output_tokens = self.output_tokens.unwrap_or(0).max(0); }
            if row.total_tokens.is_none() { row.total_tokens = self.total_tokens; }
            if row.latency_ms.is_none() { row.latency_ms = self.latency_ms; }
            if row.cost_vnd == 0.0 { row.cost_vnd = self.cost_vnd.unwrap_or(0.0); }
            if row.warning_count.is_none() { row.warning_count = self.warning_count; }
            if row.drift_count.is_none() { row.drift_count = self.drift_count; }
            if row.tags.is_empty() && !self.tags.is_empty() { row.tags = self.tags.clone(); }
            if row.turn_status.is_empty() {
                row.turn_status = match &*self.effective_outcome() {
                    "final_error" => "error".to_string(),
                    _ => "ok".to_string(),
                };
            }
            return Some(row);
        }
        let outcome = &*self.effective_outcome();
        Some(LogTurnItem {
            session_id: self.session_id.clone(),
            turn_id: self.turn_id.clone(),
            started_at: self.timestamp.unwrap_or(0.0),
            client_id: self.client_id.clone(),
            client_label: self.client_label.clone(),
            request_count: 1,
            request_types: if self.request_type.is_empty() { Vec::new() } else { vec![self.request_type.clone()] },
            src_proto: self.src_proto.clone(),
            protocol: self.protocol.clone(),
            input_tokens: self.input_tokens.unwrap_or(0).max(0),
            cached_tokens: self.cached_tokens.unwrap_or(0).max(0),
            output_tokens: self.output_tokens.unwrap_or(0).max(0),
            total_tokens: self.total_tokens,
            latency_ms: self.latency_ms,
            cost_vnd: self.cost_vnd.unwrap_or(0.0),
            cache_pct: None,
            turn_status: if outcome == "final_error" { "error".to_string() } else { "ok".to_string() },
            recovered_count: if outcome == "recovered" { 1 } else { 0 },
            warning_count: self.warning_count,
            drift_count: self.drift_count,
            error_classes: match &self.final_error_class { Some(c) if !c.is_empty() => vec![c.clone()], _ => Vec::new() },
            gate_blocked_count: if outcome == "gate_blocked_all" { Some(1) } else { None },
            client_4xx_count: if outcome == "client_4xx" { Some(1) } else { None },
            disconnected_count: if self.status_code == 499 { Some(1) } else { None },
            tags: if self.tags.is_empty() { Vec::new() } else { self.tags.clone() },
            ..Default::default()
        })
    }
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

    #[test]
    fn sse_event_full_payload_builds_row() {
        // Shape daemon mới: đủ trường vẽ dòng (tokens + timestamp + path).
        // Parse từ chuỗi thô (json!{} nhiều trường chạm recursion limit).
        let raw = r#"{
            "id": 42, "request_id": "req-full", "trace_id": "tr-1",
            "session_id": "sess-1", "turn_id": "turn-1",
            "client_id": "claude-code", "client_label": "Claude Code",
            "provider_id": "prov-a", "leg_id": "A-1", "model_id": "m1",
            "request_type": "TEXT_TOOL", "src_proto": "anthropic",
            "protocol": "openai", "timestamp": 1764900000.5,
            "outcome_category": "success", "status_code": 200,
            "final_error_class": null, "final_error_message": "",
            "path_summary": "A-1 -> B-1",
            "input_tokens": 48200, "output_tokens": 1200,
            "cached_tokens": 36200, "cache_write": 10,
            "reasoning_tokens": 5, "total_tokens": 49400,
            "cost_vnd": 12500.0, "latency_ms": 1234.0,
            "warning_count": 1, "drift_count": 0, "config_version": 7,
            "tags": [{"tag": "can-xem"}],
            "limit_usage": [{"level": "provider", "target_id": "p",
                             "target_label": "P", "allow": 104, "max": 105,
                             "scope": "session", "used": 63, "exceeded": false}]
        }"#;
        let ev: RequestLoggedEvent = serde_json::from_str(raw).unwrap();
        assert!(ev.is_full_row_payload());
        assert_eq!(ev.cache_write, Some(10));
        let row = ev.to_row().expect("payload đủ phải dựng được dòng");
        assert_eq!(row.request_id, "req-full");
        assert_eq!(row.session_id, "sess-1");
        assert_eq!(row.turn_id, "turn-1");
        assert_eq!(row.trace_id.as_deref(), Some("tr-1"));
        assert_eq!(row.input_tokens, 48200);
        assert_eq!(row.output_tokens, 1200);
        assert_eq!(row.cached_tokens, 36200);
        assert_eq!(row.total_tokens, 49400);
        assert_eq!(row.path_summary, "A-1 -> B-1");
        assert_eq!(row.leg_id, "A-1");
        assert_eq!(row.tags.len(), 1);
        assert_eq!(session_limit_chip(&row).as_deref(), Some("sess 63/104 (105)"));
    }

    #[test]
    fn sse_event_old_daemon_payload_is_not_full() {
        // Shape daemon cũ (19 trường): không timestamp/tokens -> None,
        // và Option phân biệt được vắng mặt với giá trị 0.
        let v = serde_json::json!({
            "id": 1, "request_id": "req-old", "trace_id": "tr",
            "session_id": "s", "turn_id": "t", "client_id": "c",
            "provider_id": "p", "leg_id": "A-1", "model_id": "m",
            "request_type": "TEXT_TOOL", "src_proto": "anthropic",
            "protocol": "openai", "outcome_category": "success",
            "status_code": 200, "final_error_class": null,
            "cost_vnd": 100.0, "latency_ms": 10.0,
            "warning_count": 0, "drift_count": 0, "config_version": 3
        });
        let ev: RequestLoggedEvent = serde_json::from_value(v).unwrap();
        assert_eq!(ev.timestamp, None);
        assert_eq!(ev.input_tokens, None);
        assert!(!ev.is_full_row_payload());
        assert!(ev.to_row().is_none());
        // Chỉ timestamp, thiếu tokens -> vẫn thiếu.
        let mut ev2 = ev.clone();
        ev2.timestamp = Some(1764900000.0);
        assert!(ev2.to_row().is_none());
        // Chỉ tokens, thiếu timestamp -> vẫn thiếu.
        let mut ev3 = ev.clone();
        ev3.input_tokens = Some(10);
        assert!(ev3.to_row().is_none());
        // Tokens = 0 THẬT (gate-blocked) vẫn là payload đủ.
        let mut ev4 = ev.clone();
        ev4.timestamp = Some(1764900000.0);
        ev4.input_tokens = Some(0);
        ev4.output_tokens = Some(0);
        assert!(ev4.is_full_row_payload());
        let row = ev4.to_row().unwrap();
        assert_eq!(row.total_tokens, 0);
    }

    #[test]
    fn sse_event_tag_alias_and_string_shapes() {
        let v = serde_json::json!({
            "request_id": "r", "timestamp": 1.0, "input_tokens": 3,
            "cache_write_tokens": 7, "tags": ["a", {"tag": "b"}]
        });
        let ev: RequestLoggedEvent = serde_json::from_value(v).unwrap();
        assert_eq!(ev.cache_write, Some(7), "alias cache_write_tokens");
        let tags: Vec<&str> = ev.tags.iter().map(|t| t.tag.as_str()).collect();
        assert_eq!(tags, vec!["a", "b"]);
        // total vắng -> suy input + output + reasoning
        let row = ev.to_row().unwrap();
        assert_eq!(row.total_tokens, 3);
    }

    #[test]
    fn sse_bundle_v0825_builds_request_and_turn_rows() {
        // Bundle daemon v0.8.25: phang + schema_version/published_at +
        // request (dong Requests) + prompt (dong Luot) + session.
        let raw = r#"{
            "id": 9, "request_id": "req-bundle-1", "trace_id": "tr-9",
            "session_id": "sess-9", "turn_id": "turn-9",
            "client_id": "claude-code", "provider_id": "prov-a", "leg_id": "A-1",
            "model_id": "m1", "request_type": "TEXT_TOOL",
            "src_proto": "anthropic", "protocol": "openai",
            "outcome_category": "success", "status_code": 200,
            "final_error_class": null, "cost_vnd": 1.0, "latency_ms": 1.0,
            "warning_count": 0, "drift_count": 0, "config_version": 7,
            "schema_version": 1, "published_at": "2026-12-15T15:00:00Z",
            "request": {
                "request_id": "req-bundle-1", "session_id": "sess-9",
                "turn_id": "turn-9", "timestamp": 1764900000.5,
                "client_id": "claude-code", "client_label": "Claude Code",
                "request_type": "TEXT_TOOL", "model_id": "m1",
                "src_proto": "anthropic", "protocol": "openai",
                "leg_id": "A-1", "path_summary": "A-1 -> B-1",
                "outcome_category": "success", "status_code": 200,
                "latency_ms": 1234.0, "input_tokens": 48200,
                "cached_tokens": 36200, "output_tokens": 1200,
                "total_tokens": 49400, "cost_vnd": 12500.0,
                "cache_pct": 75.0, "cache_write_tokens": 10,
                "reasoning_tokens": 5, "final_error_class": null,
                "final_error_message": "", "warning_count": 1,
                "drift_count": 0, "tags": [{"tag": "can-xem"}],
                "limit_usage": [{"level": "provider", "target_id": "p",
                    "target_label": "P", "allow": 104, "max": 105,
                    "scope": "session", "used": 63, "exceeded": false}]
            },
            "prompt": {
                "session_id": "sess-9", "turn_id": "turn-9",
                "started_at": 1764900000.0, "client_id": "claude-code",
                "client_label": "Claude Code", "request_count": 3,
                "request_types": ["TEXT_TOOL"], "src_proto": "anthropic",
                "protocol": "openai", "input_tokens": 90000,
                "cached_tokens": 50000, "output_tokens": 3000,
                "total_tokens": 93000, "latency_ms": 5200.0,
                "cost_vnd": 8400.0, "cache_pct": 55.0,
                "turn_status": "ok", "recovered_count": 0,
                "warning_count": 0, "drift_count": 0,
                "error_classes": [], "tags": [{"tag": "can-xem"}]
            },
            "session": {"session_id": "sess-9", "client_id": "claude-code",
                        "client_label": "Claude Code"}
        }"#;
        let ev: RequestLoggedEvent = serde_json::from_str(raw).unwrap();
        assert!(ev.has_bundle());
        assert_eq!(ev.effective_client_id(), "claude-code");
        assert_eq!(ev.effective_leg_id(), "A-1");
        assert!(ev.is_full_row_payload());
        assert!(ev.is_full_turn_payload());
        let row = ev.to_row().expect("bundle request du ve dong");
        assert_eq!(row.input_tokens, 48200);
        assert_eq!(row.cache_pct, Some(75.0));
        assert_eq!(row.cache_write_tokens, 10);
        assert_eq!(row.reasoning_tokens, 5);
        assert_eq!(row.path_summary, "A-1 -> B-1");
        assert_eq!(session_limit_chip(&row).as_deref(), Some("sess 63/104 (105)"));
        let trow = ev.to_turn_row().expect("bundle prompt du ve luot");
        assert_eq!(trow.request_count, 3);
        assert_eq!(trow.turn_status, "ok");
        assert_eq!(trow.total_tokens, Some(93000));
        let norm = ev.clone().normalize_with_bundle();
        assert_eq!(norm.client_label, "Claude Code");
        assert_eq!(norm.timestamp, Some(1764900000.5));
    }

    #[test]
    fn sse_missing_bundle_keeps_flat_fallback_semantics() {
        let raw = r#"{"request_id":"req-old","outcome_category":"success","client_id":"c"}"#;
        let ev: RequestLoggedEvent = serde_json::from_str(raw).unwrap();
        assert!(!ev.has_bundle());
        assert!(ev.to_row().is_none());
        assert!(ev.to_turn_row().is_none());
        let raw2 = r#"{"request_id":"req-p","prompt":{"session_id":"s","turn_id":"t","started_at":1764900000.0,"request_count":2,"turn_status":"error","input_tokens":10,"output_tokens":1,"cached_tokens":0}}"#;
        let ev2: RequestLoggedEvent = serde_json::from_str(raw2).unwrap();
        assert!(ev2.has_bundle());
        assert!(ev2.to_row().is_none(), "prompt khong phai dong Requests");
        let trow = ev2.to_turn_row().expect("prompt du ve luot");
        assert_eq!(trow.turn_status, "error");
        assert_eq!(ev2.effective_outcome(), "final_error");
    }

    #[test]
    fn f3_effective_accessors_keep_values_and_borrow_existing_strings() {
        // Gia tri giu nguyen qua Cow; nhanh co chuoi san phai vay
        // tham chieu (khong cap phat) — con tro chua bien sinh.
        let ev = RequestLoggedEvent {
            outcome_category: "recovered".into(),
            client_id: "claude-code".into(),
            leg_id: "A-1".into(),
            ..Default::default()
        };
        assert_eq!(&*ev.effective_outcome(), "recovered");
        assert_eq!(&*ev.effective_client_id(), "claude-code");
        assert_eq!(&*ev.effective_leg_id(), "A-1");
        assert!(std::ptr::eq(
            &*ev.effective_outcome() as *const str,
            ev.outcome_category.as_str()
        ));
        assert!(std::ptr::eq(
            &*ev.effective_client_id() as *const str,
            ev.client_id.as_str()
        ));
        // Nhanh suy dien tu bundle: gia tri cu giu nguyen.
        let ev2: RequestLoggedEvent = serde_json::from_str(
            r#"{"prompt":{"session_id":"s","turn_id":"t","turn_status":"error","client_id":"cc"}}"#,
        )
        .unwrap();
        assert_eq!(&*ev2.effective_outcome(), "final_error");
        assert_eq!(&*ev2.effective_client_id(), "cc");
        let ev3 = RequestLoggedEvent::default();
        assert_eq!(&*ev3.effective_outcome(), "");
        assert_eq!(&*ev3.effective_client_id(), "");
        assert_eq!(&*ev3.effective_leg_id(), "");
    }

    #[test]
    fn f3_normalize_keeps_bundle_intact_for_to_row() {
        // mem::take tam roi dat lai: bundle sau chuan hoa van nguyen
        // (to_row dung thang bundle, khong phai phang da va).
        let raw = r#"{"request_id":"req-n","request":{"request_id":"req-n","session_id":"sess-1","turn_id":"turn-1","timestamp":1764900000.5,"client_id":"claude-code","client_label":"Claude Code","request_type":"TEXT_TOOL","leg_id":"A-1","model_id":"m","path_summary":"A-1 -> B-1","outcome_category":"success","status_code":200,"input_tokens":48200,"output_tokens":1200,"cached_tokens":36200,"total_tokens":49400,"cache_pct":75.0,"cache_write_tokens":10,"reasoning_tokens":5,"warning_count":0,"drift_count":0,"tags":[],"limit_usage":[],"attempts":[]}}"#;
        let ev: RequestLoggedEvent = serde_json::from_str(raw).unwrap();
        let before = ev.request.clone();
        let norm = ev.normalize_with_bundle();
        assert_eq!(norm.request, before, "bundle con nguyen sau normalize");
        assert!(norm.has_bundle());
        let row = norm.to_row().expect("bundle van dung duoc dong");
        assert_eq!(row.input_tokens, 48200);
        assert_eq!(row.cache_pct, Some(75.0));
        assert_eq!(row.path_summary, "A-1 -> B-1");
    }
}
