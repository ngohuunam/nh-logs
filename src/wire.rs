//! Parse Wire 4 chặng (Zero-Content) từ response A5 — port logic hiển thị
//! của `_renderWireStageCard` + phần tổng Wire trong screen-logs.ts.
//!
//! `wire_shape` của sự kiện NH_WIRE_TRACE / NH_WIRE_ANOMALY có thể là object
//! JSON hoặc một JSON string — parse cả hai (SPEC §3.2 A5).
//! Chỉ siêu dữ liệu hình dạng wire được trích ra; không có trường nội dung
//! nào tồn tại trong các struct này (bất biến Zero-Content).

use serde::Deserialize;

use crate::models::{DiagnosticEventItem, LogDiagnosticsResponse};

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct WireAnomaly {
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub healed: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct TimelineEv {
    #[serde(default)]
    ev: String,
    #[serde(default)]
    count: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct StageRaw {
    #[serde(default)]
    protocol: Option<String>,
    #[serde(default)]
    skipped: Option<bool>,
    #[serde(default)]
    schema_ok: Option<bool>,
    #[serde(default)]
    top_keys: Option<Vec<String>>,
    #[serde(default)]
    message_count: Option<i64>,
    #[serde(default)]
    input_item_count: Option<i64>,
    #[serde(default)]
    content_count: Option<i64>,
    #[serde(default)]
    tool_count: Option<i64>,
    #[serde(default)]
    has_thinking_cfg: Option<bool>,
    #[serde(default)]
    frame_count: Option<i64>,
    #[serde(default)]
    timeline: Option<Vec<TimelineEv>>,
    #[serde(default)]
    terminal_seen: Option<bool>,
    #[serde(default)]
    status_code: Option<i64>,
    #[serde(default)]
    error_class: Option<String>,
    #[serde(default)]
    choice_count: Option<i64>,
    #[serde(default)]
    stop_reason: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    candidate_count: Option<i64>,
    #[serde(default)]
    anomalies: Option<Vec<WireAnomaly>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct StagesRaw {
    #[serde(default)]
    client_req: Option<StageRaw>,
    #[serde(default)]
    upstream_req: Option<StageRaw>,
    #[serde(default)]
    upstream_res: Option<StageRaw>,
    #[serde(default)]
    client_res: Option<StageRaw>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct ErrorStage {
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    label: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct ShapeRaw {
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    error_stage: Option<ErrorStage>,
    #[serde(default)]
    stages: Option<StagesRaw>,
    #[serde(default)]
    anomalies: Option<Vec<WireAnomaly>>,
    #[serde(default)]
    healed_frames: Option<i64>,
    #[serde(default)]
    ok: Option<bool>,
}

/// Trạng thái 1 chặng theo đúng badge của Web UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageState {
    Skipped,
    Ok,
    Warning,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StageView {
    pub title: String,
    pub protocol: String,
    pub state: StageState,
    /// Dòng meta ghép " · " theo đúng thứ tự metaParts của bản gốc.
    pub meta: String,
    /// Chip timeline "ev ×count" ghép sẵn.
    pub timeline: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WireView {
    /// "SSE Stream" | "JSON" | ""
    pub mode_label: String,
    /// Nhãn error_stage (chỉ Some khi code khác "ok"/rỗng).
    pub error_stage_label: Option<String>,
    pub ok: bool,
    pub healed_frames: i64,
    pub anomalies: Vec<WireAnomaly>,
    pub stages: Vec<StageView>,
}

impl WireView {
    /// Badge tổng §6.4: "Chuẩn Wire" khi ok != false, 0 anomaly, 0 healed.
    pub fn is_clean(&self) -> bool {
        self.ok && self.anomalies.is_empty() && self.healed_frames == 0
    }
    pub fn summary_label(&self) -> String {
        if self.is_clean() {
            return "Chuẩn Wire".to_string();
        }
        let mut s = format!("⚠ {} bất thường", self.anomalies.len());
        if self.healed_frames > 0 {
            s.push_str(&format!(" · Tự vá {} khung", self.healed_frames));
        }
        s
    }
}

fn stage_meta(st: &StageRaw) -> String {
    // Thứ tự sao nguyên văn metaParts của screen-logs.ts.
    let mut parts: Vec<String> = Vec::new();
    if let Some(v) = st.message_count {
        parts.push(format!("msgs={v}"));
    }
    if let Some(v) = st.input_item_count {
        parts.push(format!("inputs={v}"));
    }
    if let Some(v) = st.content_count {
        parts.push(format!("contents={v}"));
    }
    if let Some(v) = st.tool_count {
        if v > 0 {
            parts.push(format!("tools={v}"));
        }
    }
    if st.has_thinking_cfg == Some(true) {
        parts.push("thinking=on".to_string());
    }
    if let Some(v) = st.frame_count {
        parts.push(format!("frames={v}"));
    }
    if let Some(t) = st.terminal_seen {
        parts.push(if t { "terminal=OK".to_string() } else { "thiếu terminal".to_string() });
    }
    if let Some(v) = st.status_code {
        if v > 0 {
            parts.push(format!("HTTP {v}"));
        }
    }
    if let Some(e) = &st.error_class {
        if !e.is_empty() {
            parts.push(format!("err={e}"));
        }
    }
    if let Some(v) = st.choice_count {
        parts.push(format!("choices={v}"));
    }
    if let Some(v) = st.candidate_count {
        parts.push(format!("candidates={v}"));
    }
    if let Some(s) = &st.stop_reason {
        if !s.is_empty() {
            parts.push(format!("stop={s}"));
        }
    }
    if let Some(s) = &st.status {
        if !s.is_empty() {
            parts.push(format!("status={s}"));
        }
    }
    if let Some(keys) = &st.top_keys {
        if !keys.is_empty() {
            parts.push(format!("keys: {}", keys.iter().take(6).cloned().collect::<Vec<_>>().join(", ")));
        }
    }
    parts.join(" · ")
}

fn stage_view(title: &str, raw: &StageRaw) -> StageView {
    let state = if raw.skipped == Some(true) {
        StageState::Skipped
    } else if raw.schema_ok == Some(false) || raw.anomalies.as_ref().map(|a| !a.is_empty()).unwrap_or(false) {
        StageState::Warning
    } else {
        StageState::Ok
    };
    let timeline = raw
        .timeline
        .as_ref()
        .map(|tl| {
            tl.iter()
                .map(|e| format!("{} ×{}", e.ev, e.count))
                .collect::<Vec<_>>()
                .join(" · ")
        })
        .unwrap_or_default();
    StageView {
        title: title.to_string(),
        protocol: raw.protocol.clone().unwrap_or_default(),
        state,
        meta: stage_meta(raw),
        timeline,
    }
}

/// Parse 1 wire_shape Value (object hoặc JSON string) thành WireView.
pub fn parse_wire_shape(value: &serde_json::Value) -> Option<WireView> {
    let obj: serde_json::Value = match value {
        serde_json::Value::String(s) => serde_json::from_str(s).ok()?,
        serde_json::Value::Object(_) => value.clone(),
        _ => return None,
    };
    let raw: ShapeRaw = serde_json::from_value(obj).ok()?;
    let mode_label = match raw.mode.as_deref() {
        Some("stream_sse") => "SSE Stream".to_string(),
        Some("json") => "JSON".to_string(),
        Some(other) => other.to_string(),
        None => String::new(),
    };
    let error_stage_label = raw.error_stage.as_ref().and_then(|es| {
        let code = es.code.as_deref().unwrap_or("");
        if code.is_empty() || code == "ok" {
            None
        } else {
            Some(es.label.clone().filter(|l| !l.is_empty()).unwrap_or_else(|| code.to_string()))
        }
    });
    let mut stages = Vec::new();
    if let Some(s) = &raw.stages {
        if let Some(x) = &s.client_req {
            stages.push(stage_view("1. Client Req", x));
        }
        if let Some(x) = &s.upstream_req {
            stages.push(stage_view("2. Upstream Req", x));
        }
        if let Some(x) = &s.upstream_res {
            stages.push(stage_view("3. Upstream Res", x));
        }
        if let Some(x) = &s.client_res {
            stages.push(stage_view("4. Client Res", x));
        }
    }
    Some(WireView {
        mode_label,
        error_stage_label,
        ok: raw.ok.unwrap_or(true),
        healed_frames: raw.healed_frames.unwrap_or(0),
        anomalies: raw.anomalies.unwrap_or_default(),
        stages,
    })
}

/// Tìm WireView trong response A5: sự kiện NH_WIRE_TRACE / NH_WIRE_ANOMALY
/// đầu tiên có wire_shape parse được.
pub fn extract_wire(resp: &LogDiagnosticsResponse) -> Option<WireView> {
    for ev in &resp.diagnostics {
        if ev.event_code != "NH_WIRE_TRACE" && ev.event_code != "NH_WIRE_ANOMALY" {
            continue;
        }
        if let Some(shape) = &ev.wire_shape {
            if let Some(view) = parse_wire_shape(shape) {
                return Some(view);
            }
        }
    }
    None
}

/// Các sự kiện chẩn đoán KHÔNG phải wire (cho mục collapsible §6.4).
pub fn other_events(resp: &LogDiagnosticsResponse) -> Vec<&DiagnosticEventItem> {
    resp.diagnostics
        .iter()
        .filter(|ev| ev.event_code != "NH_WIRE_TRACE" && ev.event_code != "NH_WIRE_ANOMALY")
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape_obj() -> serde_json::Value {
        serde_json::json!({
            "mode": "stream_sse",
            "ok": false,
            "healed_frames": 2,
            "error_stage": {"code": "upstream_res", "label": "Upstream Res"},
            "stages": {
                "client_req": {"protocol": "anthropic", "message_count": 3, "tool_count": 2, "has_thinking_cfg": true, "top_keys": ["model","messages","tools","system","max_tokens","stream","extra"]},
                "upstream_req": {"protocol": "openai", "message_count": 3, "skipped": true},
                "upstream_res": {"protocol": "openai", "frame_count": 41, "terminal_seen": false, "status_code": 200, "anomalies": [{"stage":"upstream_res","code":"MISSING_TERMINAL","detail":"thiếu sự kiện terminal","healed":true}]},
                "client_res": {"protocol": "anthropic", "frame_count": 43, "terminal_seen": true, "choice_count": 1, "stop_reason": "end_turn"}
            },
            "anomalies": [{"stage":"upstream_res","code":"MISSING_TERMINAL","detail":"thiếu sự kiện terminal","healed":true}]
        })
    }

    #[test]
    fn parse_object_shape() {
        let v = parse_wire_shape(&shape_obj()).unwrap();
        assert_eq!(v.mode_label, "SSE Stream");
        assert_eq!(v.error_stage_label.as_deref(), Some("Upstream Res"));
        assert_eq!(v.stages.len(), 4);
        assert_eq!(v.stages[0].meta, "msgs=3 · tools=2 · thinking=on · keys: model, messages, tools, system, max_tokens, stream");
        assert_eq!(v.stages[1].state, StageState::Skipped);
        assert_eq!(v.stages[2].state, StageState::Warning);
        assert!(v.stages[2].meta.contains("thiếu terminal"));
        assert_eq!(v.stages[3].state, StageState::Ok);
        assert_eq!(v.anomalies.len(), 1);
        assert!(!v.is_clean());
        assert_eq!(v.summary_label(), "⚠ 1 bất thường · Tự vá 2 khung");
    }

    #[test]
    fn parse_string_shape() {
        let s = serde_json::Value::String(shape_obj().to_string());
        let v = parse_wire_shape(&s).unwrap();
        assert_eq!(v.stages.len(), 4);
        assert_eq!(v.healed_frames, 2);
    }

    #[test]
    fn parse_clean_shape() {
        let obj = serde_json::json!({"mode": "json", "ok": true, "stages": {"client_req": {"protocol": "openai", "message_count": 1}}});
        let v = parse_wire_shape(&obj).unwrap();
        assert!(v.is_clean());
        assert_eq!(v.summary_label(), "Chuẩn Wire");
        assert_eq!(v.mode_label, "JSON");
        assert!(v.error_stage_label.is_none());
    }

    #[test]
    fn parse_garbage_is_none() {
        assert!(parse_wire_shape(&serde_json::json!("not json {")).is_none());
        assert!(parse_wire_shape(&serde_json::json!(42)).is_none());
        assert!(parse_wire_shape(&serde_json::Value::Null).is_none());
    }

    #[test]
    fn extract_and_other_events() {
        let resp: LogDiagnosticsResponse = serde_json::from_value(serde_json::json!({
            "request_id": "r1",
            "trace_id": "tr-1",
            "diagnostics": [
                {"event_code": "NH_ROUTE_DECISION", "severity": "INFO", "message_redacted": "đã chọn leg A-1"},
                {"event_code": "NH_WIRE_TRACE", "wire_shape": shape_obj()},
                {"event_code": "NH_WIRE_ANOMALY", "wire_shape": null}
            ]
        }))
        .unwrap();
        let w = extract_wire(&resp).unwrap();
        assert_eq!(w.stages.len(), 4);
        let others = other_events(&resp);
        assert_eq!(others.len(), 1);
        assert_eq!(others[0].event_code, "NH_ROUTE_DECISION");
    }
}
