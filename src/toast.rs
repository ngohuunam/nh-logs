//! Logic gộp toast chống spam (SPEC §9.1) — phần thuần, tách khỏi UI để test:
//! chỉ `final_error` mới bắn toast; nếu ≥ 5 final_error trong 30 giây thì
//! chỉ bắn 1 toast tổng "n request lỗi cuối trong 30 giây gần nhất" và nén
//! các toast đơn cho tới khi cửa sổ 30s trôi qua.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::models::RequestLoggedEvent;

pub const WINDOW: Duration = Duration::from_secs(30);
pub const THRESHOLD: usize = 5;

#[derive(Debug, Clone, PartialEq)]
pub enum ToastAction {
    /// Bắn 1 toast cho đúng request này.
    Single(RequestLoggedEvent),
    /// Bắn 1 toast tổng cho cả cụm.
    Summary(usize),
}

#[derive(Default)]
pub struct ToastGrouper {
    hits: VecDeque<Instant>,
    summary_sent: bool,
}

impl ToastGrouper {
    pub fn new() -> Self {
        Self::default()
    }

    fn prune(&mut self, now: Instant) {
        while let Some(front) = self.hits.front() {
            if now.duration_since(*front) > WINDOW {
                self.hits.pop_front();
            } else {
                break;
            }
        }
        if self.hits.is_empty() {
            self.summary_sent = false;
        }
    }

    /// Nạp 1 final_error tại thời điểm `now`; trả hành động toast (None = nén).
    pub fn feed(&mut self, item: RequestLoggedEvent, now: Instant) -> Option<ToastAction> {
        self.prune(now);
        self.hits.push_back(now);
        if self.hits.len() >= THRESHOLD {
            if self.summary_sent {
                return None; // đã có toast tổng cho cửa sổ này
            }
            self.summary_sent = true;
            return Some(ToastAction::Summary(self.hits.len()));
        }
        if self.summary_sent {
            return None;
        }
        Some(ToastAction::Single(item))
    }
}

/// Nội dung toast cho 1 final_error (SPEC §9.1):
/// `HH:MM:SS · <client> · <model> · <badge nguồn lỗi>` + dòng path rút gọn.
pub fn toast_title(item: &RequestLoggedEvent) -> String {
    let (time, _) = crate::format::format_time_parts(item.timestamp.unwrap_or(0.0));
    let client = if !item.client_label.is_empty() {
        item.client_label.as_str()
    } else if !item.client_id.is_empty() {
        item.client_id.as_str()
    } else {
        "—"
    };
    let model = if item.model_id.is_empty() { "—" } else { item.model_id.as_str() };
    let badge = crate::badge::error_stage_badge(
        &item.outcome_category,
        item.status_code,
        item.final_error_class.as_deref(),
        &item.final_error_message,
    )
    .map(|b| b.label)
    .unwrap_or_else(|| "Lỗi cuối".to_string());
    format!("{time} · {client} · {model} · {badge}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(id: &str) -> RequestLoggedEvent {
        RequestLoggedEvent {
            request_id: id.to_string(),
            outcome_category: "final_error".to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn singles_below_threshold() {
        let mut g = ToastGrouper::new();
        let t0 = Instant::now();
        for i in 0..4 {
            let a = g.feed(ev("r"), t0 + Duration::from_secs(i));
            assert!(matches!(a, Some(ToastAction::Single(_))), "lần {i} phải là Single");
        }
    }

    #[test]
    fn fifth_becomes_summary_and_rest_suppressed() {
        let mut g = ToastGrouper::new();
        let t0 = Instant::now();
        for i in 0..4 {
            g.feed(ev("r"), t0 + Duration::from_secs(i));
        }
        let a = g.feed(ev("r"), t0 + Duration::from_secs(4));
        assert_eq!(a, Some(ToastAction::Summary(5)));
        // các lỗi tiếp theo trong cùng cửa sổ bị nén
        assert_eq!(g.feed(ev("r"), t0 + Duration::from_secs(5)), None);
        assert_eq!(g.feed(ev("r"), t0 + Duration::from_secs(6)), None);
    }

    #[test]
    fn window_expiry_resets_to_single() {
        let mut g = ToastGrouper::new();
        let t0 = Instant::now();
        for i in 0..5 {
            g.feed(ev("r"), t0 + Duration::from_secs(i));
        }
        // sau 31s kể từ lỗi đầu, cửa sổ trôi — lỗi mới lại là toast đơn
        let a = g.feed(ev("r"), t0 + Duration::from_secs(36));
        assert!(matches!(a, Some(ToastAction::Single(_))));
    }

    #[test]
    fn title_format() {
        let mut it = ev("r1");
        it.timestamp = Some(1_735_689_600.0); // 07:00:00 +07
        it.client_label = "Claude Code".into();
        it.model_id = "claude-sonnet-4-5".into();
        it.status_code = 502;
        it.final_error_class = Some("5xx".into());
        assert_eq!(toast_title(&it), "07:00:00 · Claude Code · claude-sonnet-4-5 · Upstream 502");
    }
}
