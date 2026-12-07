//! SSE client (SPEC §3.4) — sao đúng hành vi `client.ts` của Web UI:
//! xin ticket mới cho MỖI lần nối, backoff `min(10s, 1s × 2^min(n−1, 3))`,
//! quá 15 giây không có sự kiện/kết nối → trạng thái Mất kết nối.
//!
//! Chạy trên 1 thread nền riêng, đọc stream bằng reqwest blocking (client
//! KHÔNG đặt timeout toàn cục — SPEC §13.4). Sự kiện được đẩy về UI qua mpsc;
//! thread tự request_repaint khi có sự kiện, UI không polling.

use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
        let attempt = connect_and_read(&base_url, &stop, &tx, &ctx_handle);
        if stop.load(Ordering::Relaxed) {
            break;
        }
        failures += 1;
        let state = if failures >= 3 { ConnState::Lost } else { ConnState::Reconnecting };
        let _ = tx.send(SseMsg::State(state));
        wake(&tx, &ctx_handle);
        // ngủ backoff nhưng tỉnh ngay khi stop — và mốc 15s "mất kết nối"
        // được UI suy từ last_event_at (SPEC §3.4), ở đây chỉ backoff.
        let deadline = Instant::now() + Duration::from_secs(backoff_secs(failures));
        while Instant::now() < deadline && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
        if attempt {
            failures = 0;
        }
    }
}

/// Một lần nối: xin ticket → mở stream → đọc tới khi đứt/lỗi.
/// Trả true nếu đã từng nhận ít nhất 1 event (để reset bộ đếm backoff).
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
    let mut reader = BufReader::new(resp);
    let mut parser = SseParser::new();
    let mut got_any = false;
    let mut line = String::new();
    loop {
        if stop.load(Ordering::Relaxed) {
            return got_any;
        }
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => return got_any, // server đóng stream
            Ok(_) => {
                if let Some(block) = parser.feed_line(line.trim_end_matches('\n')) {
                    if let Some(ev) = decode_event(&block) {
                        got_any = true;
                        let _ = tx.send(SseMsg::Event(ev));
                        if let Ok(slot) = ctx_handle.lock() {
                            if let Some(ctx) = slot.as_ref() {
                                ctx.request_repaint();
                            }
                        }
                    }
                }
            }
            Err(_) => return got_any,
        }
    }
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

/// Trạng thái kết nối suy từ mốc sự kiện cuối (SPEC §3.4): > 15s không có
/// event nào (kể cả keepalive nối được) trong lúc đáng lẽ đang nối → Lost.
pub fn derive_state(last_event_at: Option<Instant>, now: Instant, reported: ConnState) -> ConnState {
    if reported == ConnState::Connected {
        if let Some(t) = last_event_at {
            if now.duration_since(t) > Duration::from_secs(15) {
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
}
