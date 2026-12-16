//! SSE client (SPEC §3.4) — sao đúng hành vi `client.ts` của Web UI:
//! xin ticket mới cho MỖI lần nối, backoff `min(10s, 1s × 2^min(n−1, 3))`,
//! quá 15 giây không có BYTE nào từ stream → trạng thái Mất kết nối.
//!
//! Chạy trên thread nền riêng. Mỗi lần nối có thêm 1 thread đọc dòng
//! (line-reader) vì reqwest blocking không có read_timeout: vòng chính
//! chỉ chờ dòng qua mpsc với recv_timeout, nên stream im lặng/half-open
//! bị watchdog STREAM_SILENCE_LIMIT (20s) tuyên chết và reconnect bằng
//! ticket mới — read_line chặn vô hạn từng là nguyên nhân SSE v0.1.2
//! chết hẳn không tự hồi. Sự kiện được đẩy về UI qua mpsc; thread tự
//! request_repaint khi có sự kiện, UI không polling.
//!
//! Liveness tính theo BYTE (mọi dữ liệu nhận được — kể cả dòng comment
//! `: keepalive` và dòng trống — đều là bằng chứng stream còn sống), không
//! tính theo event đã parse: stream khỏe nhưng yên tĩnh (chỉ keepalive)
//! không bị tuyên oan là Mất kết nối. Byte activity được báo về UI qua
//! `SseMsg::Activity` (gộp tối đa 1 lần/giây).

use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Watchdog im lặng của stream: quá 20s không nhận được DÒNG nào (kể cả
/// keepalive) → coi stream đã chết (half-open/daemon treo), bỏ lần nối này
/// và reconnect bằng ticket mới. Lớn hơn cửa sổ Lost 15s của UI một chút
/// để UI kịp hiện "Mất kết nối" trước khi lần nối mới bắt đầu.
pub const STREAM_SILENCE_LIMIT: Duration = Duration::from_secs(20);

use crate::api::ApiClient;
use crate::models::RequestLoggedEvent;

/// 4 event duy nhất backend phát (SPEC §3.4).
pub const KNOWN_EVENTS: [&str; 4] = ["connected", "snapshot_reloaded", "routing_committed", "request_logged"];

#[derive(Debug, Clone, PartialEq)]
pub enum SseEvent {
    Connected,
    SnapshotReloaded,
    RoutingCommitted { routing_version: serde_json::Value },
    RequestLogged(RequestLoggedEvent),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnState {
    Connected,
    Reconnecting,
    Lost,
}

/// Backoff giây cho lần đứt liên tiếp thứ n (n ≥ 1): 1, 2, 4, 8, 8, …
/// = min(10, 2^min(n−1, 3)) — nguyên văn công thức client.ts.
pub fn backoff_secs(consecutive_failures: u32) -> u64 {
    let exp = consecutive_failures.saturating_sub(1).min(3);
    (1u64 << exp).min(10)
}

/// Một block SSE đã parse: tên event + data (đã nối các dòng `data:` bằng \n).
#[derive(Debug, Clone, PartialEq)]
pub struct RawSseBlock {
    pub event: String,
    pub data: String,
}

/// Parser giao thức SSE theo từng dòng: `event:`, `data:`, dòng `:` là
/// comment/keepalive (bỏ qua), dòng trống = kết thúc block.
#[derive(Default)]
pub struct SseParser {
    event: String,
    data_lines: Vec<String>,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Nạp 1 dòng (không kèm \n). Trả Some(block) khi gặp dòng trống kết thúc.
    pub fn feed_line(&mut self, line: &str) -> Option<RawSseBlock> {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() {
            if self.event.is_empty() && self.data_lines.is_empty() {
                return None;
            }
            let block = RawSseBlock {
                event: if self.event.is_empty() { "message".to_string() } else { std::mem::take(&mut self.event) },
                data: std::mem::take(&mut self.data_lines).join("\n"),
            };
            return Some(block);
        }
        if line.starts_with(':') {
            return None; // keepalive/comment
        }
        if let Some(v) = line.strip_prefix("event:") {
            self.event = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("data:") {
            self.data_lines.push(v.strip_prefix(' ').unwrap_or(v).to_string());
        }
        // id:, retry: — bỏ qua
        None
    }
}

/// Chuyển block thô thành SseEvent; event lạ / data hỏng → None (bỏ qua, như
/// client.ts: parse lỗi thì coi như payload rỗng).
pub fn decode_event(block: &RawSseBlock) -> Option<SseEvent> {
    match block.event.as_str() {
        "connected" => Some(SseEvent::Connected),
        "snapshot_reloaded" => Some(SseEvent::SnapshotReloaded),
        "routing_committed" => {
            let v: serde_json::Value = serde_json::from_str(&block.data).unwrap_or(serde_json::Value::Null);
            let rv = v
                .get("routing_version")
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            Some(SseEvent::RoutingCommitted { routing_version: rv })
        }
        "request_logged" => {
            let item: RequestLoggedEvent =
                serde_json::from_str(&block.data).unwrap_or_default();
            Some(SseEvent::RequestLogged(item))
        }
        _ => None,
    }
}

pub enum SseMsg {
    Event(SseEvent),
    State(ConnState),
    /// Có byte mới từ stream (bất kỳ nội dung gì, kể cả keepalive) — UI cập
    /// nhật mốc liveness và coi stream là Connected.
    Activity,
}

/// Vòng đời SSE: chạy tới khi `stop` được bật. `on_msg` nhận event + trạng
/// thái; hàm này tự ngủ backoff giữa các lần nối lại.
pub fn run_sse_loop(
    base_url: String,
    stop: Arc<AtomicBool>,
    tx: Sender<SseMsg>,
    ctx_handle: Arc<Mutex<Option<eframe::egui::Context>>>,
) {
    let wake = |tx: &Sender<SseMsg>, ctx_handle: &Arc<Mutex<Option<eframe::egui::Context>>>| {
        let _ = tx;
        if let Ok(slot) = ctx_handle.lock() {
            if let Some(ctx) = slot.as_ref() {
                ctx.request_repaint();
            }
        }
    };
    let mut failures: u32 = 0;
    while !stop.load(Ordering::Relaxed) {
        let progress = connect_and_read(&base_url, &stop, &tx, &ctx_handle);
        if stop.load(Ordering::Relaxed) {
            break;
        }
        // Một lần nối ĐÃ chảy byte (stream từng sống) chứng minh daemon tới
        // được → reset bộ đếm TRƯỚC khi tính failure cho lần đứt này, để
        // trạng thái không bị nhiễm số đếm cũ. Vòng lặp KHÔNG bao giờ bỏ
        // cuộc: backoff chạm trần 8s rồi thử lại mãi tới khi stop.
        if progress {
            failures = 0;
        }
        failures += 1;
        let state = if failures >= 3 { ConnState::Lost } else { ConnState::Reconnecting };
        let _ = tx.send(SseMsg::State(state));
        wake(&tx, &ctx_handle);
        // ngủ backoff nhưng tỉnh ngay khi stop — và mốc 15s "mất kết nối"
        // được UI suy từ mốc byte cuối (SPEC §3.4), ở đây chỉ backoff.
        let deadline = Instant::now() + Duration::from_secs(backoff_secs(failures));
        while Instant::now() < deadline && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Một lần nối: xin ticket MỚI (qua cùng helper header như mọi lần — xem
/// api::sse_ticket_headers) → mở stream → đọc tới khi đứt/lỗi.
/// Trả true nếu đã nhận ít nhất 1 byte (stream từng sống — để reset bộ đếm
/// backoff). Mọi byte nhận được đều nuôi liveness qua SseMsg::Activity
/// (gộp tối đa 1 lần/giây để không ngập kênh khi stream dày).
fn connect_and_read(
    base_url: &str,
    stop: &Arc<AtomicBool>,
    tx: &Sender<SseMsg>,
    ctx_handle: &Arc<Mutex<Option<eframe::egui::Context>>>,
) -> bool {
    let client = match ApiClient::new_sse(base_url) {
        Ok(c) => c,
        Err(_) => return false,
    };
    let ticket = match client.sse_ticket() {
        Ok(t) => t,
        Err(_) => return false,
    };
    let resp = match client.open_events(&ticket) {
        Ok(r) => r,
        Err(_) => return false,
    };
    // Thread đọc dòng riêng: read_line của reqwest blocking không có
    // timeout nên KHÔNG được chặn trực tiếp ở vòng này. Thread đọc chỉ
    // việc đẩy từng dòng qua kênh; vòng chính chờ bằng recv_timeout nên
    // luôn tỉnh để kiểm tra stop + watchdog im lặng. Khi vòng chính bỏ
    // lần nối (im lặng quá hạn), kênh bị drop — thread đọc thoát ở lần
    // gửi dòng kế tiếp; riêng trường hợp socket chết im lặng tuyệt đối,
    // thread đọc kẹt trong read_line tới khi socket lỗi/tiến trình thoát
    // (mỗi sự cố rò tối đa 1 thread đọc — ghi nhận, chấp nhận được).
    let lines = spawn_line_reader(resp);
    let mut parser = SseParser::new();
    let mut got_bytes = false;
    let mut last_line_at = Instant::now();
    let mut last_activity_sent: Option<Instant> = None;
    loop {
        if stop.load(Ordering::Relaxed) {
            return got_bytes;
        }
        match lines.recv_timeout(Duration::from_millis(250)) {
            Ok(LineMsg::Line(line)) => {
                got_bytes = true;
                last_line_at = Instant::now();
                let due = last_activity_sent
                    .map(|t| t.elapsed() >= Duration::from_secs(1))
                    .unwrap_or(true);
                if due {
                    last_activity_sent = Some(Instant::now());
                    let _ = tx.send(SseMsg::Activity);
                    if let Ok(slot) = ctx_handle.lock() {
                        if let Some(ctx) = slot.as_ref() {
                            ctx.request_repaint();
                        }
                    }
                }
                if let Some(block) = parser.feed_line(line.trim_end_matches('\n')) {
                    if let Some(ev) = decode_event(&block) {
                        let _ = tx.send(SseMsg::Event(ev));
                        if let Ok(slot) = ctx_handle.lock() {
                            if let Some(ctx) = slot.as_ref() {
                                ctx.request_repaint();
                            }
                        }
                    }
                }
            }
            // Server đóng stream (EOF) hoặc lỗi đọc → reconnect ở vòng ngoài.
            Ok(LineMsg::Eof) | Ok(LineMsg::Err) => return got_bytes,
            Err(RecvTimeoutError::Timeout) => {
                if last_line_at.elapsed() > STREAM_SILENCE_LIMIT {
                    return got_bytes; // stream chết im lặng → bỏ, reconnect
                }
            }
            Err(RecvTimeoutError::Disconnected) => return got_bytes,
        }
    }
}

/// Thông điệp từ thread đọc dòng của 1 lần nối SSE.
enum LineMsg {
    Line(String),
    Eof,
    Err,
}

/// Dựng thread đọc dòng cho 1 stream: đẩy từng dòng (nguyên văn, còn \n)
/// qua kênh; EOF/lỗi đọc thành thông điệp cuối rồi thread kết thúc.
/// F8 (perffix-g): `mem::take` thay `clone` mỗi dòng — byte đã đọc không
/// còn cần giữ lại (lần read kế dựng `String` mới, rỗng).
fn spawn_line_reader(resp: reqwest::blocking::Response) -> Receiver<LineMsg> {
    let (tx, rx) = channel::<LineMsg>();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(resp);
        let mut line = String::new();
        loop {
            match reader.read_line(&mut line) {
                Ok(0) => {
                    let _ = tx.send(LineMsg::Eof);
                    break;
                }
                Ok(_) => {
                    if tx.send(LineMsg::Line(std::mem::take(&mut line))).is_err() {
                        break; // vòng chính đã bỏ lần nối này
                    }
                }
                Err(_) => {
                    let _ = tx.send(LineMsg::Err);
                    break;
                }
            }
        }
    });
    rx
}

/// Chu kỳ poll dự phòng khi SSE hỏng.
pub const FALLBACK_POLL_INTERVAL: Duration = Duration::from_secs(10);

/// Điều kiện poll dự phòng (hàm thuần để test): LIVE bật + không tạm dừng +
/// SSE KHÔNG ở trạng thái Connected + đang ở trang 1 + không mở panel chi
/// tiết + không có chữ tìm kiếm (đúng các luật làm mới LIVE hiện hành) +
/// đã qua chu kỳ 10s kể từ lần poll trước. SSE nối lại được là poll tự tắt
/// (điều kiện `connected` sai ngay).
#[derive(Debug, Clone, Copy)]
pub struct PollGate {
    pub live_on: bool,
    pub paused: bool,
    pub connected: bool,
    pub page: i64,
    pub panel_open: bool,
    pub has_search: bool,
    pub since_last_poll: Duration,
}

pub fn should_fallback_poll(g: &PollGate) -> bool {
    g.live_on
        && !g.paused
        && !g.connected
        && g.page == 1
        && !g.panel_open
        && !g.has_search
        && g.since_last_poll >= FALLBACK_POLL_INTERVAL
}

/// Cửa sổ im lặng byte cho phép trước khi tuyên Mất kết nối (SPEC §3.4).
pub const SILENCE_LIMIT: Duration = Duration::from_secs(15);

/// Trạng thái kết nối suy từ mốc BYTE cuối nhận được (SPEC §3.4): > 15s
/// không có byte nào (event, keepalive, dòng trống — mọi thứ) trong lúc
/// đáng lẽ đang nối → Lost. `last_activity_at` được UI cập nhật bởi cả
/// SseMsg::Event lẫn SseMsg::Activity nên stream chỉ có keepalive vẫn
/// được coi là sống.
pub fn derive_state(last_activity_at: Option<Instant>, now: Instant, reported: ConnState) -> ConnState {
    if reported == ConnState::Connected {
        if let Some(t) = last_activity_at {
            if now.duration_since(t) > SILENCE_LIMIT {
                return ConnState::Lost;
            }
        }
    }
    reported
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_sequence_matches_client_ts() {
        let seq: Vec<u64> = (1..=7).map(backoff_secs).collect();
        assert_eq!(seq, vec![1, 2, 4, 8, 8, 8, 8]);
        assert_eq!(backoff_secs(0), 1);
    }

    #[test]
    fn parse_request_logged_block() {
        let mut p = SseParser::new();
        assert!(p.feed_line(": keepalive").is_none());
        assert!(p.feed_line("event: request_logged").is_none());
        assert!(p.feed_line("data: {\"request_id\":\"r1\",\"outcome_category\":\"final_error\"}").is_none());
        let block = p.feed_line("").unwrap();
        assert_eq!(block.event, "request_logged");
        match decode_event(&block) {
            Some(SseEvent::RequestLogged(it)) => {
                assert_eq!(it.request_id, "r1");
                assert_eq!(it.outcome_category, "final_error");
            }
            other => panic!("sai event: {other:?}"),
        }
    }

    #[test]
    fn parse_request_logged_bundle_block() {
        let mut p = SseParser::new();
        p.feed_line("event: request_logged");
        p.feed_line("data: {\"schema_version\":1,\"published_at\":\"2026-12-15T15:00:00Z\",\"request_id\":\"r9\",\"outcome_category\":\"success\",\"request\":{\"request_id\":\"r9\",\"session_id\":\"s9\",\"turn_id\":\"t9\",\"timestamp\":1735689600.0,\"client_id\":\"claude-code\",\"outcome_category\":\"success\",\"status_code\":200,\"input_tokens\":48200,\"output_tokens\":1200,\"cached_tokens\":36200,\"total_tokens\":49400,\"cache_pct\":75.0,\"path_summary\":\"A-1 -> B-1\",\"leg_id\":\"A-1\"},\"prompt\":{\"session_id\":\"s9\",\"turn_id\":\"t9\",\"started_at\":1735689600.0,\"client_id\":\"claude-code\",\"request_count\":3,\"turn_status\":\"ok\",\"input_tokens\":90000,\"output_tokens\":3000,\"cached_tokens\":50000}}");
        let block = p.feed_line("").unwrap();
        match decode_event(&block) {
            Some(SseEvent::RequestLogged(it)) => {
                assert!(it.has_bundle());
                let row = it.to_row().expect("bundle request dung duoc dong");
                assert_eq!(row.input_tokens, 48200);
                assert_eq!(row.cache_pct, Some(75.0));
                let trow = it.to_turn_row().expect("bundle prompt dung duoc luot");
                assert_eq!(trow.request_count, 3);
            }
            other => panic!("sai event: {other:?}"),
        }
    }

    #[test]
    fn parse_connected_and_multiline_data() {
        let mut p = SseParser::new();
        p.feed_line("event: connected");
        p.feed_line("data: {\"ok\":");
        p.feed_line("data: true}");
        let block = p.feed_line("").unwrap();
        assert_eq!(decode_event(&block), Some(SseEvent::Connected));
        // block routing với data 2 dòng vẫn parse được routing_version
        let mut p2 = SseParser::new();
        p2.feed_line("event: routing_committed");
        p2.feed_line("data: {\"routing_version\":");
        p2.feed_line("data: 43}");
        let b2 = p2.feed_line("").unwrap();
        match decode_event(&b2) {
            Some(SseEvent::RoutingCommitted { routing_version }) => {
                assert_eq!(routing_version, serde_json::json!(43));
            }
            other => panic!("sai event: {other:?}"),
        }
    }

    #[test]
    fn unknown_event_ignored() {
        let block = RawSseBlock { event: "ping".into(), data: "{}".into() };
        assert!(decode_event(&block).is_none());
    }

    #[test]
    fn fallback_poll_gate() {
        let ok = PollGate {
            live_on: true,
            paused: false,
            connected: false,
            page: 1,
            panel_open: false,
            has_search: false,
            since_last_poll: Duration::from_secs(10),
        };
        assert!(should_fallback_poll(&ok));
        // từng điều kiện lật một đều tắt poll
        assert!(!should_fallback_poll(&PollGate { live_on: false, ..ok }));
        assert!(!should_fallback_poll(&PollGate { paused: true, ..ok }));
        assert!(!should_fallback_poll(&PollGate { connected: true, ..ok }));
        assert!(!should_fallback_poll(&PollGate { page: 2, ..ok }));
        assert!(!should_fallback_poll(&PollGate { panel_open: true, ..ok }));
        assert!(!should_fallback_poll(&PollGate { has_search: true, ..ok }));
        assert!(!should_fallback_poll(&PollGate { since_last_poll: Duration::from_secs(9), ..ok }));
        assert!(should_fallback_poll(&PollGate { since_last_poll: Duration::from_secs(11), ..ok }));
    }

    #[test]
    fn derive_state_lost_after_15s() {
        let now = Instant::now();
        let old = now - Duration::from_secs(16);
        assert_eq!(derive_state(Some(old), now, ConnState::Connected), ConnState::Lost);
        let fresh = now - Duration::from_secs(3);
        assert_eq!(derive_state(Some(fresh), now, ConnState::Connected), ConnState::Connected);
        assert_eq!(derive_state(None, now, ConnState::Reconnecting), ConnState::Reconnecting);
    }

    #[test]
    fn liveness_from_byte_activity_keepalive_only() {
        // Stream chỉ có keepalive (không event nào parse được): mốc byte
        // được làm mới mỗi 10s → không bao giờ chạm cửa sổ im lặng 15s.
        let t0 = Instant::now();
        let mut last = t0;
        for step in 1..=6u64 {
            let now = t0 + Duration::from_secs(step * 10);
            // trước khi byte keepalive của bước này tới: 10s im lặng — sống
            assert_eq!(derive_state(Some(last), now, ConnState::Connected), ConnState::Connected);
            last = now; // byte keepalive tới → mốc liveness nhảy
        }
        // ngừng keepalive hẳn: sau 15s im lặng byte → Lost
        let after = last + Duration::from_secs(16);
        assert_eq!(derive_state(Some(last), after, ConnState::Connected), ConnState::Lost);
        // đúng biên 15s chưa Lost (điều kiện > 15s)
        let edge = last + SILENCE_LIMIT;
        assert_eq!(derive_state(Some(last), edge, ConnState::Connected), ConnState::Connected);
    }
}
