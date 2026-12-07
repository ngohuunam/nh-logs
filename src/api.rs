//! HTTP client (reqwest blocking) tới control-plane của NH Router.
//!
//! BẤT BIẾN AUTH (SPEC §3.1): client này KHÔNG BAO GIỜ gửi các header
//! `Authorization`, `x-api-key`, `x-goog-api-key`, `x-agent-id`, `x-agent-token`
//! — backend chủ động từ chối chúng khi NH_ADMIN_TOKEN chưa đặt.
//! Chỉ dùng GET an toàn + loopback.

use crate::models::{
    HealthResponse, LogDiagnosticsResponse, LogListResponse, LogRequestItem, LogTurnListResponse,
    TurnRequestsResponse,
};

#[derive(Debug, Clone, Default)]
pub struct LogQuery {
    pub page: i64,
    pub page_size: i64,
    pub q: String,
    pub outcome: String,
    pub leg_id: String,
    pub cache_status: String,
    pub request_type: String,
    // Bộ lọc nâng cao mà API có sẵn (SPEC §3.3) — Web UI chưa dùng hết.
    pub client_id: String,
    pub tag: String,
    pub error_class: String,
    pub warning_code: String,
    pub trace_id: String,
    /// Mốc thời gian dưới (epoch giây) từ preset khoảng; None = tất cả.
    pub since_ts: Option<f64>,
}

impl LogQuery {
    /// Cặp param query dùng chung cho A2/A3/A10 — chỉ gửi param có giá trị.
    fn params(&self, with_paging: bool) -> Vec<(String, String)> {
        let mut params: Vec<(String, String)> = Vec::new();
        if with_paging {
            params.push(("page".into(), self.page.to_string()));
            params.push(("page_size".into(), self.page_size.to_string()));
        }
        if !self.q.trim().is_empty() {
            params.push(("q".into(), self.q.trim().to_string()));
        }
        if !self.outcome.is_empty() {
            params.push(("outcome".into(), self.outcome.clone()));
        }
        if !self.leg_id.trim().is_empty() {
            params.push(("leg_id".into(), self.leg_id.trim().to_string()));
        }
        if !self.cache_status.is_empty() {
            params.push(("cache_status".into(), self.cache_status.clone()));
        }
        if !self.request_type.is_empty() {
            params.push(("request_type".into(), self.request_type.clone()));
        }
        if !self.client_id.trim().is_empty() {
            params.push(("client_id".into(), self.client_id.trim().to_string()));
        }
        if !self.tag.trim().is_empty() {
            params.push(("tag".into(), self.tag.trim().to_string()));
        }
        if !self.error_class.is_empty() {
            params.push(("error_class".into(), self.error_class.clone()));
        }
        if !self.warning_code.trim().is_empty() {
            params.push(("warning_code".into(), self.warning_code.trim().to_string()));
        }
        if !self.trace_id.trim().is_empty() {
            params.push(("trace_id".into(), self.trace_id.trim().to_string()));
        }
        if let Some(ts) = self.since_ts {
            params.push(("since_ts".into(), format!("{ts:.0}")));
        }
        params
    }

    fn query_string(&self, with_paging: bool) -> String {
        self.params(with_paging)
            .iter()
            .map(|(k, v)| format!("{}={}", k, urlencode(v)))
            .collect::<Vec<_>>()
            .join("&")
    }
}

/// Validate tag phía client (SPEC §3.2 A8): ≤ 64 ký tự, ký tự in được,
/// không rỗng sau khi trim. Backend vẫn là nơi quyết cuối — lỗi backend
/// được hiện nguyên văn, app không thử lách.
pub fn validate_tag(raw: &str) -> Result<String, String> {
    let tag = raw.trim();
    if tag.is_empty() {
        return Err("Tag không được rỗng".to_string());
    }
    if tag.chars().count() > 64 {
        return Err("Tag tối đa 64 ký tự".to_string());
    }
    if tag.chars().any(|c| c.is_control()) {
        return Err("Tag chứa ký tự điều khiển".to_string());
    }
    Ok(tag.to_string())
}

pub struct ApiClient {
    base_url: String,
    http: reqwest::blocking::Client,
}

impl ApiClient {
    pub fn new(base_url: &str) -> Result<Self, String> {
        let http = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .map_err(|e| format!("Không tạo được HTTP client: {e}"))?;
        Ok(Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            http,
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Trích message lỗi từ body FastAPI `{detail: string | {errors[], message}}`
    /// giống parseErrorResponse của Web UI.
    fn error_from_body(status: reqwest::StatusCode, body: &str) -> String {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            if let Some(detail) = v.get("detail") {
                if let Some(s) = detail.as_str() {
                    return s.to_string();
                }
                if let Some(arr) = detail.get("errors").and_then(|e| e.as_array()) {
                    let msgs: Vec<String> = arr
                        .iter()
                        .map(|x| x.as_str().map(|s| s.to_string()).unwrap_or_else(|| x.to_string()))
                        .collect();
                    if !msgs.is_empty() {
                        return msgs.join("; ");
                    }
                }
                if let Some(m) = detail.get("message").and_then(|m| m.as_str()) {
                    return m.to_string();
                }
            }
        }
        if body.trim().is_empty() {
            format!("HTTP {status}")
        } else {
            body.trim().to_string()
        }
    }

    fn get_text(&self, url: &str) -> Result<String, String> {
        let resp = self
            .http
            .get(url)
            .send()
            .map_err(|e| format!("Không kết nối được {}: {e}", self.base_url))?;
        let status = resp.status();
        let text = resp.text().map_err(|e| format!("Không đọc được phản hồi: {e}"))?;
        if !status.is_success() {
            return Err(Self::error_from_body(status, &text));
        }
        Ok(text)
    }

    fn get_json<T: serde::de::DeserializeOwned>(&self, url: &str) -> Result<T, String> {
        let text = self.get_text(url)?;
        serde_json::from_str(&text).map_err(|e| format!("JSON không hợp lệ từ {url}: {e}"))
    }

    /// A4 kèm raw body — để nút "Sao chép JSON chi tiết" (§6.6) chép đúng
    /// nguyên payload backend trả (siêu dữ liệu; backend không trả nội dung).
    pub fn request_detail_raw(&self, id: &str) -> Result<(LogRequestItem, String), String> {
        let url = format!("{}/api/logs/requests/{}", self.base_url, urlencode(id));
        let text = self.get_text(&url)?;
        let item: LogRequestItem = serde_json::from_str(&text)
            .map_err(|e| format!("JSON chi tiết không hợp lệ: {e}"))?;
        Ok((item, text))
    }

    pub fn health(&self) -> Result<HealthResponse, String> {
        self.get_json(&format!("{}/health", self.base_url))
    }

    pub fn log_requests(&self, q: &LogQuery) -> Result<LogListResponse, String> {
        self.get_json(&format!(
            "{}/api/logs/requests?{}",
            self.base_url,
            q.query_string(true)
        ))
    }

    /// A3 — danh sách Lượt, cùng bộ tham số như A2.
    pub fn log_turns(&self, q: &LogQuery) -> Result<LogTurnListResponse, String> {
        self.get_json(&format!(
            "{}/api/logs/turns?{}",
            self.base_url,
            q.query_string(true)
        ))
    }

    /// A4 — chi tiết 1 request (kèm attempts).
    pub fn request_detail(&self, id: &str) -> Result<LogRequestItem, String> {
        self.get_json(&format!(
            "{}/api/logs/requests/{}",
            self.base_url,
            urlencode(id)
        ))
    }

    /// A5 — chẩn đoán + Wire 4 chặng của 1 request.
    pub fn request_diagnostics(&self, id: &str) -> Result<LogDiagnosticsResponse, String> {
        self.get_json(&format!(
            "{}/api/logs/requests/{}/diagnostics",
            self.base_url,
            urlencode(id)
        ))
    }

    /// A6 — request con của 1 lượt, nạp từng đợt (Web UI dùng limit=10).
    pub fn turn_requests(
        &self,
        session_id: &str,
        turn_id: &str,
        offset: i64,
        limit: i64,
    ) -> Result<TurnRequestsResponse, String> {
        self.get_json(&format!(
            "{}/api/logs/turns/{}/{}/requests?offset={}&limit={}",
            self.base_url,
            urlencode(session_id),
            urlencode(turn_id),
            offset,
            limit
        ))
    }

    /// A7 — danh sách tag sẵn có: `{tags: [{tag}]}`.
    pub fn tags_list(&self) -> Result<Vec<String>, String> {
        #[derive(serde::Deserialize)]
        struct TagsResp {
            #[serde(default)]
            tags: Vec<crate::models::TagItem>,
        }
        let r: TagsResp = self.get_json(&format!("{}/api/logs/tags", self.base_url))?;
        Ok(r.tags.into_iter().map(|t| t.tag).filter(|t| !t.is_empty()).collect())
    }

    /// A8 — gắn tag. GHI DUY NHẤT của app. Gửi "trần" như Web UI: body JSON
    /// `{tag}`, KHÔNG header auth, KHÔNG Origin (reqwest mặc định không gửi
    /// Origin). Lỗi backend (kể cả CSRF) được trả nguyên văn {detail} —
    /// app không thử cách vòng (SPEC §13.1 / quyết định D6).
    pub fn add_tag(&self, request_id: &str, tag: &str) -> Result<(), String> {
        let url = format!(
            "{}/api/logs/requests/{}/tags",
            self.base_url,
            urlencode(request_id)
        );
        let resp = self
            .http
            .post(&url)
            .json(&serde_json::json!({ "tag": tag }))
            .send()
            .map_err(|e| format!("Không kết nối được {}: {e}", self.base_url))?;
        let status = resp.status();
        let text = resp.text().map_err(|e| format!("Không đọc được phản hồi: {e}"))?;
        if !status.is_success() {
            return Err(Self::error_from_body(status, &text));
        }
        Ok(())
    }

    /// A9 — gỡ tag.
    pub fn remove_tag(&self, request_id: &str, tag: &str) -> Result<(), String> {
        let url = format!(
            "{}/api/logs/requests/{}/tags/{}",
            self.base_url,
            urlencode(request_id),
            urlencode(tag)
        );
        let resp = self
            .http
            .delete(&url)
            .send()
            .map_err(|e| format!("Không kết nối được {}: {e}", self.base_url))?;
        let status = resp.status();
        let text = resp.text().map_err(|e| format!("Không đọc được phản hồi: {e}"))?;
        if !status.is_success() {
            return Err(Self::error_from_body(status, &text));
        }
        Ok(())
    }

    /// A10 — xuất file theo view + bộ lọc hiện tại; trả bytes thô.
    pub fn export(&self, format: &str, view: &str, q: &LogQuery) -> Result<Vec<u8>, String> {
        let mut qs = format!("format={}&view={}", urlencode(format), urlencode(view));
        let filters = q.query_string(false);
        if !filters.is_empty() {
            qs.push('&');
            qs.push_str(&filters);
        }
        let url = format!("{}/api/logs/export?{}", self.base_url, qs);
        let resp = self
            .http
            .get(&url)
            .send()
            .map_err(|e| format!("Không kết nối được {}: {e}", self.base_url))?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().unwrap_or_default();
            return Err(Self::error_from_body(status, &text));
        }
        resp.bytes()
            .map(|b| b.to_vec())
            .map_err(|e| format!("Không đọc được dữ liệu xuất: {e}"))
    }
}

/// Client riêng cho SSE: KHÔNG timeout toàn cục (stream vô hạn — SPEC §13.4),
/// chỉ connect_timeout ngắn để phát hiện daemon chết nhanh.
pub struct SseClient {
    base_url: String,
    http: reqwest::blocking::Client,
}

impl ApiClient {
    pub fn new_sse(base_url: &str) -> Result<SseClient, String> {
        let http = reqwest::blocking::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(5))
            .build()
            .map_err(|e| format!("Không tạo được HTTP client SSE: {e}"))?;
        Ok(SseClient {
            base_url: base_url.trim_end_matches('/').to_string(),
            http,
        })
    }
}

impl SseClient {
    /// A11 bước 1: xin ticket dùng 1 lần. POST {} như Web UI, không header auth.
    pub fn sse_ticket(&self) -> Result<String, String> {
        let resp = self
            .http
            .post(format!("{}/api/sse/ticket", self.base_url))
            .json(&serde_json::json!({}))
            .send()
            .map_err(|e| format!("Không xin được SSE ticket: {e}"))?;
        let status = resp.status();
        let text = resp.text().map_err(|e| format!("Không đọc được phản hồi: {e}"))?;
        if !status.is_success() {
            return Err(ApiClient::error_from_body(status, &text));
        }
        let v: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("Ticket không hợp lệ: {e}"))?;
        v.get("ticket")
            .and_then(|t| t.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| "Phản hồi ticket thiếu trường ticket".to_string())
    }

    /// A11 bước 2: mở stream sự kiện (trả Response để đọc dòng ở sse.rs).
    pub fn open_events(&self, ticket: &str) -> Result<reqwest::blocking::Response, String> {
        let resp = self
            .http
            .get(format!("{}/api/events?ticket={}", self.base_url, urlencode(ticket)))
            .header("Accept", "text/event-stream")
            .send()
            .map_err(|e| format!("Không mở được stream SSE: {e}"))?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().unwrap_or_default();
            return Err(ApiClient::error_from_body(status, &text));
        }
        Ok(resp)
    }
}

/// Percent-encode tối giản cho query value (đủ cho id/leg/chữ tìm kiếm).
fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_string_body() {
        let e = ApiClient::error_from_body(
            reqwest::StatusCode::FORBIDDEN,
            r#"{"detail":"UI admin requires loopback client"}"#,
        );
        assert_eq!(e, "UI admin requires loopback client");
    }
    #[test]
    fn detail_errors_array() {
        let e = ApiClient::error_from_body(
            reqwest::StatusCode::BAD_REQUEST,
            r#"{"detail":{"errors":["a sai","b sai"],"message":"x"}}"#,
        );
        assert_eq!(e, "a sai; b sai");
    }
    #[test]
    fn tag_validation() {
        assert_eq!(validate_tag("  can-xem  ").unwrap(), "can-xem");
        assert_eq!(validate_tag("lỗi 502").unwrap(), "lỗi 502");
        assert!(validate_tag("").is_err());
        assert!(validate_tag("   ").is_err());
        assert!(validate_tag(&"x".repeat(64)).is_ok());
        assert!(validate_tag(&"x".repeat(65)).is_err());
        assert!(validate_tag("a\u{7}b").is_err()); // ký tự điều khiển
        assert!(validate_tag("a\nb").is_err());
    }
    #[test]
    fn urlencode_basic() {
        assert_eq!(urlencode("A-1_x.y"), "A-1_x.y");
        assert_eq!(urlencode("a b&c"), "a%20b%26c");
    }
}
