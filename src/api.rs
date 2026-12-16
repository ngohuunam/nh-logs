//! HTTP client (reqwest blocking) tới control-plane của NH Router.
//!
//! BẤT BIẾN AUTH (SPEC §3.1): client này KHÔNG BAO GIỜ gửi các header
//! `Authorization`, `x-api-key`, `x-goog-api-key`, `x-agent-id`, `x-agent-token`
//! — backend chủ động từ chối chúng khi NH_ADMIN_TOKEN chưa đặt.
//! Chỉ dùng GET an toàn + loopback.
//!
//! HỢP ĐỒNG SAME-ORIGIN (xác minh trên daemon thật v0.7.13, probe 2026-12-07;
//! nguồn: atom `L0_foundation/principal_auth::verify_same_origin_csrf`):
//! mọi method KHÔNG an toàn (POST/DELETE) bắt buộc khai báo same-origin —
//! ít nhất một trong Origin (netloc == Host), Referer, hoặc
//! `Sec-Fetch-Site: same-origin`. Trình duyệt tự gửi các header này nên Web UI
//! qua; client trần (không header) bị 403 "Same-origin CSRF failed" — đây là
//! nguyên nhân SSE chết trên bản v0.1.1. App tự khai `Origin: <base_url>` +
//! `Sec-Fetch-Site: same-origin` cho POST/DELETE: khai báo ĐÚNG sự thật (app
//! là client first-party của chính daemon tại origin đó, netloc == Host) —
//! đúng cơ chế backend thiết kế cho client cùng origin, không phải lách luật.

mod multi;

use crate::models::{
    HealthResponse, LogDiagnosticsResponse, LogFacets, LogListResponse, LogRequestItem,
    LogTurnListResponse, TurnRequestsResponse,
};

/// Origin (scheme://authority) của base_url — dùng cho header Origin.
/// "http://127.0.0.1:8000/" -> "http://127.0.0.1:8000"; base có path phụ
/// thì cắt tại '/' đầu tiên sau authority.
pub fn origin_of(base_url: &str) -> String {
    let b = base_url.trim().trim_end_matches('/');
    match b.find("://") {
        Some(i) => {
            let rest = &b[i + 3..];
            match rest.find('/') {
                Some(j) => b[..i + 3 + j].to_string(),
                None => b.to_string(),
            }
        }
        None => b.to_string(),
    }
}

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
    // Cờ triage miền — tên param đúng backend v0.7.13
    // (atom http_logs_filter_params::parse_request_log_filters, xác minh
    // bằng probe thật 2026-12-07). True -> gửi "<param>=1".
    pub has_failover: bool,
    pub has_drift: bool,
    pub has_warnings: bool,
    pub has_turn_limit: bool,
    pub has_rc11_recovery: bool,
    pub protocol_bridged: bool,
    pub exclude_disconnected: bool,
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
        for (on, name) in [
            (self.has_failover, "has_failover"),
            (self.has_drift, "has_drift"),
            (self.has_warnings, "has_warnings"),
            (self.has_turn_limit, "has_turn_limit"),
            (self.has_rc11_recovery, "has_rc11_recovery"),
            (self.protocol_bridged, "protocol_bridged"),
            (self.exclude_disconnected, "exclude_disconnected"),
        ] {
            if on {
                params.push((name.into(), "1".into()));
            }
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

    /// Bản sao cho GET /api/logs/facets: giữ các lọc "nền" (q, khoảng, leg,
    /// tag, lớp lỗi...) nhưng BỎ client, outcome + cờ triage — để số đếm trên
    /// chip phản ánh các lọc còn lại và người dùng thấy được số của mọi lựa
    /// chọn chưa bật (kiểu faceted search chuẩn).
    pub fn facets_variant(&self) -> LogQuery {
        let mut q = self.clone();
        q.client_id.clear();
        q.outcome = String::new();
        q.has_failover = false;
        q.has_drift = false;
        q.has_warnings = false;
        q.has_turn_limit = false;
        q.has_rc11_recovery = false;
        q.protocol_bridged = false;
        q.exclude_disconnected = false;
        q
    }

    /// Chữ ký cache facets (perffix-e F4): đúng tập param mà GET facets
    /// gửi đi — `params(false)` của `facets_variant()` (không phân trang;
    /// đã bỏ client/outcome/cờ triage) — trừ `since_ts` được thay bằng
    /// `since_key` ổn định do caller cấp: `since_ts` là mốc tuyệt đối
    /// trôi theo từng giây (`now - preset`) nên hai lần tải liên tiếp
    /// cùng preset không bao giờ trùng nếu đưa thẳng vào chữ ký, trong
    /// khi preset ("1h"/"24h"/...) là thứ thật sự quyết định cửa sổ.
    pub fn facets_signature(&self, since_key: &str) -> String {
        let mut variant = self.facets_variant();
        variant.since_ts = None;
        let mut sig = variant.query_string(false);
        sig.push_str("|since=");
        sig.push_str(since_key);
        sig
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

    /// Facets cho số đếm chip (chỉ dùng bản facets_variant của query).
    pub fn facets(&self, q: &LogQuery) -> Result<LogFacets, String> {
        self.get_json(&format!(
            "{}/api/logs/facets?{}",
            self.base_url,
            q.query_string(false)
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

    /// A8 — gắn tag. GHI DUY NHẤT của app: body JSON `{tag}`, KHÔNG header
    /// auth, KÈM khai báo same-origin (Origin + Sec-Fetch-Site) theo hợp
    /// đồng CSRF của backend — thiếu là 403 trên daemon thật (xem đầu file).
    /// Lỗi backend còn lại được trả nguyên văn {detail}.
    pub fn add_tag(&self, request_id: &str, tag: &str) -> Result<(), String> {
        let url = format!(
            "{}/api/logs/requests/{}/tags",
            self.base_url,
            urlencode(request_id)
        );
        let resp = self
            .http
            .post(&url)
            .header("Origin", origin_of(&self.base_url))
            .header("Sec-Fetch-Site", "same-origin")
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
            .header("Origin", origin_of(&self.base_url))
            .header("Sec-Fetch-Site", "same-origin")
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

/// Các header khai báo same-origin cho POST xin ticket SSE — hàm DÙNG CHUNG
/// duy nhất cho mọi lần nối (lần đầu + mọi lần reconnect): Origin đúng origin
/// của base_url + `Sec-Fetch-Site: same-origin`. Thiếu chúng daemon thật trả
/// 403 "Same-origin CSRF failed" (xem đầu file). Tách thành hàm thuần để
/// unit test khoá việc mọi attempt đều mang đúng cùng bộ header này.
pub fn sse_ticket_headers(base_url: &str) -> Vec<(&'static str, String)> {
    vec![
        ("Origin", origin_of(base_url)),
        ("Sec-Fetch-Site", "same-origin".to_string()),
    ]
}

/// Client riêng cho SSE: KHÔNG timeout toàn cục (stream vô hạn — SPEC §13.4),
/// chỉ connect_timeout ngắn để phát hiện daemon chết nhanh. LƯU Ý: reqwest
/// bản blocking KHÔNG có read_timeout (chỉ bản async mới có — đã kiểm
/// chứng trong source reqwest 0.12.28), nên việc chống stream im lặng/
/// half-open do phía sse.rs đảm nhiệm bằng thread đọc riêng + watchdog
/// im lặng 20s (xem sse::STREAM_SILENCE_LIMIT). Thiếu cơ chế đó, read_line
/// chặn vô hạn và SSE chết hẳn không bao giờ tự hồi (lỗi v0.1.2).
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
    /// A11 bước 1: xin ticket dùng 1 lần (hạn 30s, dùng 1 lần — SseTicketStore).
    /// POST {} như Web UI, không header auth, KÈM khai báo same-origin —
    /// thiếu header này daemon thật trả 403 "Same-origin CSRF failed"
    /// (nguyên nhân SSE chết ở v0.1.1; probe 2026-12-07 xác minh có header
    /// thì 200 + stream `connected` chảy bình thường).
    pub fn sse_ticket(&self) -> Result<String, String> {
        let mut req = self.http.post(format!("{}/api/sse/ticket", self.base_url));
        for (name, value) in sse_ticket_headers(&self.base_url) {
            req = req.header(name, value);
        }
        let resp = req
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
    fn origin_extraction() {
        assert_eq!(origin_of("http://127.0.0.1:8000"), "http://127.0.0.1:8000");
        assert_eq!(origin_of("http://127.0.0.1:8000/"), "http://127.0.0.1:8000");
        assert_eq!(origin_of("http://localhost:9000/sub/path"), "http://localhost:9000");
        assert_eq!(origin_of("https://example.com"), "https://example.com");
    }
    #[test]
    fn triage_params_in_query() {
        let mut q = LogQuery { page: 1, page_size: 50, ..Default::default() };
        let plain = q.query_string(true);
        assert!(!plain.contains("has_failover"), "mặc định không gửi cờ: {plain}");
        q.has_failover = true;
        q.protocol_bridged = true;
        q.exclude_disconnected = true;
        let s = q.query_string(true);
        assert!(s.contains("has_failover=1"), "{s}");
        assert!(s.contains("protocol_bridged=1"), "{s}");
        assert!(s.contains("exclude_disconnected=1"), "{s}");
        assert!(!s.contains("has_drift"), "{s}");
        // facets_variant bỏ outcome + cờ triage, giữ q/khoảng
        q.outcome = "final_error".into();
        let f = q.facets_variant();
        assert!(f.outcome.is_empty() && !f.has_failover && !f.protocol_bridged);
        let fs = f.query_string(false);
        assert!(!fs.contains("outcome=") && !fs.contains("has_failover"), "{fs}");
    }
    #[test]
    fn facets_signature_ignores_excluded_fields_paging_and_since_drift() {
        // F4: chữ ký = đúng param GET facets gửi (facets_variant +
        // params(false)); outcome/client/triage/trang/page_size đổi
        // không đổi chữ ký; since_ts trôi theo thời gian nhưng cùng
        // preset (since_key) thì chữ ký giữ nguyên; preset/q đổi thì đổi.
        let mut q = LogQuery {
            page: 1,
            page_size: 50,
            q: "abc".into(),
            leg_id: "leg1".into(),
            cache_status: "hit".into(),
            request_type: "chat".into(),
            tag: "t1".into(),
            error_class: "5xx".into(),
            since_ts: Some(1000.0),
            ..Default::default()
        };
        let base = q.facets_signature("1h");
        q.page = 7;
        q.page_size = 10;
        q.outcome = "final_error".into();
        q.client_id = "c9".into();
        q.has_failover = true;
        q.has_drift = true;
        q.protocol_bridged = true;
        q.exclude_disconnected = true;
        assert_eq!(q.facets_signature("1h"), base);
        q.since_ts = Some(999_999.0);
        assert_eq!(q.facets_signature("1h"), base);
        assert_ne!(q.facets_signature("24h"), base);
        q.q = "khac".into();
        assert_ne!(q.facets_signature("1h"), base);
    }
    #[test]
    fn sse_ticket_headers_stable_for_every_attempt() {
        // Mọi lần nối (lần đầu + reconnect lần N) đều dựng header qua cùng
        // một helper → bộ header phải y hệt nhau giữa các lần gọi, đúng
        // origin của base_url, và không lẫn header auth bị cấm.
        let first = sse_ticket_headers("http://127.0.0.1:8000");
        for _ in 0..5 {
            assert_eq!(sse_ticket_headers("http://127.0.0.1:8000"), first);
        }
        assert_eq!(
            first,
            vec![
                ("Origin", "http://127.0.0.1:8000".to_string()),
                ("Sec-Fetch-Site", "same-origin".to_string()),
            ]
        );
        assert!(first.iter().all(|(n, _)| !n.eq_ignore_ascii_case("authorization")));
        // base_url có path phụ / dấu / cuối vẫn cho origin sạch
        assert_eq!(sse_ticket_headers("http://localhost:9000/sub/")[0].1, "http://localhost:9000");
    }
    #[test]
    fn urlencode_basic() {
        assert_eq!(urlencode("A-1_x.y"), "A-1_x.y");
        assert_eq!(urlencode("a b&c"), "a%20b%26c");
    }
}
